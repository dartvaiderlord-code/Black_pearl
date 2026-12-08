#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use eframe::egui::{self, Color32, RichText};
use rand::{rngs::OsRng, RngCore};
use std::{path::PathBuf, process::{Child, Command, Stdio}, sync::mpsc, time::{Duration, Instant}};

const PUBLIC: &str = "tcp://public.easytier.top:11010";
const RPC: &str = "127.0.0.1:15991";
fn engine(name: &str) -> PathBuf {
    let base = std::env::current_exe().unwrap_or_default();
    base.parent().unwrap_or(std::path::Path::new(".")).join("engine").join(if cfg!(windows) {format!("{name}.exe")} else {name.to_string()})
}
fn hidden(c: &mut Command) {
    #[cfg(windows)] {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    #[cfg(not(windows))] let _ = c;
}
fn token() -> String {
    let mut b = [0u8; 24];
    OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join("")
}
fn valid_secret(s: &str) -> bool { s.len() == 48 && s.bytes().all(|b| b.is_ascii_hexdigit()) }
fn valid_room(s: &str) -> bool { !s.is_empty() && s.len() <= 48 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') }
fn invite(room: &str, secret: &str) -> String { format!("BP1:{room}:{secret}") }
fn parse_invite(s: &str) -> Option<(String, String)> {
    let mut parts = s.trim().split(':');
    if parts.next()? != "BP1" {return None;}
    let (r,k) = (parts.next()?,parts.next()?);
    if parts.next().is_some() || !valid_room(r) || !valid_secret(k) {return None;}
    Some((r.to_owned(),k.to_owned()))
}
fn cli(args: &[&str]) -> Result<String,String> {
    let mut c = Command::new(engine("easytier-cli"));
    hidden(&mut c);
    let output = c.args(["-r",RPC]).args(args).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if !output.status.success() { return Err("Ядро пока не отвечает".into()); }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
fn ip_from_node(s: &str) -> Option<String> {
    for line in s.lines() {
        if line.to_ascii_lowercase().contains("virtual ip") {
            for word in line.split(|c: char| c.is_whitespace() || c == '│' || c == '|') {
                let ip = word.split('/').next().unwrap_or("");
                if ip.parse::<std::net::Ipv4Addr>().is_ok() {return Some(ip.to_string());}
            }
        }
    }
    None
}
#[derive(Default)]
struct Peer { ip: String, name: String, route: String, ping: String }
fn peers_from_table(s: &str) -> Vec<Peer> {
    s.lines().filter_map(|line| {
        let fields: Vec<_> = line.trim().trim_matches(|c| c == '│' || c == '|').split(|c| c == '│' || c == '|').map(str::trim).collect();
        if fields.len() < 4 {return None;}
        let ip = fields[0].split('/').next()?;
        ip.parse::<std::net::Ipv4Addr>().ok()?;
        Some(Peer{ip:ip.into(), name:fields[1].into(),route:fields[2].into(),ping:fields[3].into()})
    }).collect()
}
struct Snapshot { ip: Option<String>, peers: Vec<Peer>, ok: bool }
struct App {
    room: String, secret: String, input: String, nick: String, bootstrap: String,
    public: bool, broadcast: bool, child: Option<Child>, rx: Option<mpsc::Receiver<Snapshot>>,
    last: Instant, ip: Option<String>, peers: Vec<Peer>, status: String, online: bool, show_key: bool,
}
impl Default for App {
    fn default() -> Self {
        Self {room: String::new(),secret:String::new(),input:String::new(),
            nick:std::env::var("COMPUTERNAME").or_else(|_|std::env::var("HOSTNAME")).unwrap_or_else(|_|"Player".into()),
            bootstrap:String::new(),public:true,broadcast:false,child:None,rx:None,last:Instant::now(),
            ip:None,peers:vec![],status:"Создайте сеть или примите приглашение".into(),online:false,show_key:false}
    }
}
impl App {
    fn stop(&mut self) {
        if let Some(mut c)=self.child.take() {let _=c.kill();let _=c.wait();}
        self.rx=None; self.ip=None; self.peers.clear();self.online=false;
    }
    fn start(&mut self) {
        if !valid_room(&self.room) || !valid_secret(&self.secret) || self.nick.trim().is_empty() {
            self.status="Введите имя устройства и создайте или импортируйте сеть".into();return;
        }
        let peer=if self.public {PUBLIC} else {self.bootstrap.trim()};
        if !peer.is_empty() && !(peer.starts_with("udp://") || peer.starts_with("tcp://")) {
            self.status="Адрес узла должен начинаться с udp:// или tcp://".into();return;
        }
        let bin=engine("easytier-core");
        if !bin.is_file() || !engine("easytier-cli").is_file() {
            self.status="Нет сетевого ядра. Распакуйте весь архив приложения.".into();return;
        }
        let mut c=Command::new(&bin);
        hidden(&mut c);
        c.current_dir(bin.parent().unwrap()).args(["--dhcp","--hostname",self.nick.trim(),"--rpc-portal",RPC,"--instance-name","black-pearl","--default-protocol","udp","--console-log-level","error"])
            .env("ET_NETWORK_NAME",&self.room).env("ET_NETWORK_SECRET",&self.secret)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if !peer.is_empty(){c.args(["--peers",peer]);}
        if self.broadcast && cfg!(windows){c.arg("--enable-udp-broadcast-relay");}
        match c.spawn() {
            Ok(child)=>{self.child=Some(child);self.status="Запуск виртуальной сети…".into();self.last=Instant::now()-Duration::from_secs(10);}
            Err(e)=>self.status=format!("Ошибка запуска: {e}"),
        }
    }
    fn tick(&mut self) {
        if let Some(c)=self.child.as_mut() {
            match c.try_wait() {
                Ok(Some(s))=>{self.stop();self.status=format!("Ядро завершилось ({s}). Запустите от администратора.");return;}
                Err(e)=>{self.stop();self.status=format!("Ошибка ядра: {e}");return;}
                _=>{}
            }
        }
        if let Some(rx)=&self.rx {
            match rx.try_recv(){
                Ok(s)=>{self.rx=None;self.online=s.ok && s.ip.is_some();self.ip=s.ip;self.peers=s.peers;
                    self.status=if self.online {"Виртуальная сеть активна"} else {"Ожидаем виртуальный IPv4…"}.into();}
                Err(mpsc::TryRecvError::Disconnected)=>{self.rx=None;self.online=false;}
                _=>{}
            }
        }
        if self.child.is_some() && self.rx.is_none() && self.last.elapsed()>=Duration::from_secs(3) {
            self.last=Instant::now();let (tx,rx)=mpsc::channel();self.rx=Some(rx);
            std::thread::spawn(move || {
                let node=cli(&["node"]);let peers=cli(&["peer"]);
                let _=tx.send(Snapshot{ip:node.as_ref().ok().and_then(|s|ip_from_node(s)),peers:peers.as_ref().map(|s|peers_from_table(s)).unwrap_or_default(),ok:node.is_ok() && peers.is_ok()});
            });
        }
    }
}
impl Drop for App { fn drop(&mut self){self.stop();} }
fn button(ui:&mut egui::Ui,label:&str)->egui::Response {
    ui.add_sized([ui.available_width(),40.],egui::Button::new(RichText::new(label).size(16.)))
}
fn card(ui:&mut egui::Ui, f:impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(Color32::from_rgb(28,32,40)).corner_radius(12).inner_margin(16).show(ui,f);
}
impl eframe::App for App {
    fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame) {
        self.tick();ctx.request_repaint_after(Duration::from_millis(500));
        egui::CentralPanel::default().show(ctx,|ui|{
            ui.add_space(12.);
            ui.horizontal(|ui|{
                ui.label(RichText::new("●").size(30.).color(Color32::from_rgb(137,216,198)));
                ui.vertical(|ui|{ui.heading("Чёрная жемчужина");ui.label(RichText::new("PRIVATE MESH  /  0.1.0 alpha").weak().size(11.));});
            });
            ui.add_space(16.);
            egui::ScrollArea::vertical().show(ui,|ui|{
                card(ui,|ui|{
                    ui.horizontal(|ui|{
                        ui.label(RichText::new(if self.online {"● В сети"} else {"● Не подключено"}).color(if self.online {Color32::LIGHT_GREEN} else {Color32::GRAY}).size(18.));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.label(RichText::new(&self.room).weak());});
                    });
                    ui.label(&self.status);
                    ui.add_space(8.);
                    ui.horizontal(|ui|{
                        ui.label("Ваш IPv4");
                        ui.label(RichText::new(self.ip.as_deref().unwrap_or("—")).monospace().size(22.));
                        if let Some(ip)=&self.ip {if ui.small_button("Копировать").clicked(){ctx.copy_text(ip.clone());}}
                    });
                    ui.add_space(8.);
                    if self.child.is_some(){if button(ui,"Отключиться").clicked(){self.stop();self.status="Отключено".into();}}
                    else if button(ui,"Подключиться").clicked(){self.start();}
                });
                ui.add_space(12.);
                card(ui,|ui|{
                    ui.heading("Сеть");
                    ui.add_enabled_ui(self.child.is_none(),|ui|{
                        ui.label("Имя устройства");ui.add(egui::TextEdit::singleline(&mut self.nick).desired_width(f32::INFINITY));
                        ui.add_space(6.);
                        if button(ui,"Создать новую сеть").clicked(){
                            self.secret=token();self.room=format!("pearl-{}",&self.secret[..12]);self.status="Сеть создана. Нажмите Подключиться.".into();
                        }
                        ui.label("Приглашение от друга");
                        ui.add(egui::TextEdit::singleline(&mut self.input).password(true).hint_text("BP1:…").desired_width(f32::INFINITY));
                        if button(ui,"Принять приглашение").clicked(){
                            if let Some((r,k))=parse_invite(&self.input){self.room=r;self.secret=k;self.input.clear();self.status="Приглашение принято".into();}
                            else {self.status="Некорректное приглашение".into();}
                        }
                    });
                    if valid_secret(&self.secret) {
                        ui.add_space(5.);
                        if button(ui,"Скопировать приглашение").clicked(){ctx.copy_text(invite(&self.room,&self.secret));self.status="Приглашение скопировано. Передайте только друзьям.".into();}
                        ui.checkbox(&mut self.show_key,"Показать приглашение");
                        if self.show_key {ui.label(RichText::new(invite(&self.room,&self.secret)).monospace().small());}
                    }
                });
                ui.add_space(12.);
                card(ui,|ui|{
                    ui.heading(format!("Участники · {}",self.peers.iter().filter(|p|Some(p.ip.as_str())!=self.ip.as_deref()).count()));
                    let mut count=0;
                    for p in &self.peers {
                        if Some(p.ip.as_str())==self.ip.as_deref(){continue;}
                        count+=1;
                        ui.separator();ui.horizontal(|ui|{
                            ui.vertical(|ui|{ui.label(RichText::new(&p.name).strong());ui.label(RichText::new(format!("{}  ·  {}  ·  {} ms",p.ip,p.route,p.ping)).weak());});
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{if ui.small_button("IP").clicked(){ctx.copy_text(p.ip.clone());}});
                        });
                    }
                    if count==0 {ui.label("Другие участники пока не обнаружены.");}
                    ui.add_space(4.);ui.label(RichText::new("Minecraft Java: откройте мир для сети и сообщите друзьям виртуальный IP и порт.").weak());
                });
                ui.add_space(12.);
                card(ui,|ui|{
                    ui.collapsing("Сетевые настройки",|ui|{
                        ui.add_enabled_ui(self.child.is_none(),|ui|{
                            ui.checkbox(&mut self.public,"Публичный узел EasyTier (поиск и резервный маршрут)");
                            if !self.public {ui.label("Свой узел (пусто — ожидать входящее соединение)");ui.text_edit_singleline(&mut self.bootstrap);}
                            ui.checkbox(&mut self.broadcast,"Пересылать UDP broadcast (Windows, эксперимент)");
                        });
                        ui.label(RichText::new("Трафик обычного интернета не перенаправляется. Публичный узел может ретранслировать трафик.").weak());
                    });
                });
            });
        });
    }
}
fn main()->eframe::Result<()> {
    eframe::run_native("Чёрная жемчужина",eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([570.,760.]).with_min_inner_size([440.,480.]),..Default::default()},Box::new(|cc|{
        let mut visuals=egui::Visuals::dark();visuals.panel_fill=Color32::from_rgb(17,20,26);visuals.selection.bg_fill=Color32::from_rgb(37,111,103);
        cc.egui_ctx.set_visuals(visuals);Ok(Box::new(App::default()))
    }))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn invite_roundtrip(){let s=token();assert_eq!(parse_invite(&invite("pearl-test",&s)),Some(("pearl-test".into(),s)));assert!(parse_invite("BP1:bad room:abc").is_none());}
    #[test] fn peer_parse(){let p=peers_from_table("│ 10.0.0.2 │ Friend │ p2p │ 12.5 │");assert_eq!(p.len(),1);assert_eq!(p[0].ip,"10.0.0.2");}
    #[test] fn node_parse(){assert_eq!(ip_from_node("│ Virtual IP │ 10.0.0.1/24 │"),Some("10.0.0.1".into()));}
}
