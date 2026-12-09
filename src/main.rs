#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use eframe::egui::{self, Color32, RichText};
use rand::{rngs::OsRng, RngCore};
use std::{io::Read, net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream}, path::PathBuf, process::{Child, Command, Stdio}, sync::mpsc, time::{Duration, Instant}};

const PUBLIC: &[&str] = &["tcp://public.easytier.top:11010","udp://public.easytier.top:11010","tcp://public.easytier.cn:11010","udp://public.easytier.cn:11010"];
fn private_hint(ip:&str)->Option<Ipv4Addr>{
    ip.parse::<Ipv4Addr>().ok().filter(|a|a.is_private() && !a.is_loopback() && !a.is_unspecified() && a.octets()[..3]!=[10,77,77] && a.octets()[..3]!=[10,126,126])
}
fn peer_candidates(public:bool,manual:&str,hint:Option<Ipv4Addr>)->Vec<String>{
    if !public{return if manual.is_empty(){vec![]}else{vec![manual.to_owned()]};}
    let mut peers=Vec::new();
    if let Some(ip)=hint{peers.push(format!("tcp://{ip}:11077"));}
    peers.extend(PUBLIC.iter().map(|p|p.to_string()));peers
}
const RPC: &str = "127.0.0.1:15991";
const OWNER_IP: &str = "10.77.77.7/24";
const LEGACY_OWNER_IP: &str = "10.126.126.1/24";
const PIRATE_NAMES:&[(&str,&str)]=&[
    ("bp-treasure-island","Остров сокровищ"),
    ("bp-freedom-island","Остров свободы"),
    ("bp-jacks-tavern","Трактир Джека"),
    ("bp-rum-hold","Трюм с ромом"),
    ("bp-pirate-drakkar","Пиратский драккар"),
    ("bp-skull-bay","Бухта черепов"),
    ("bp-black-sails","Чёрные паруса"),
    ("bp-tortuga","Тортуга"),
    ("bp-dead-mans-chest","Сундук мертвеца"),
    ("bp-captains-cabin","Каюта капитана"),
    ("bp-golden-anchor","Золотой якорь"),
    ("bp-smugglers-cove","Бухта контрабандистов"),
    ("bp-sea-wolf","Морской волк"),
    ("bp-ghost-ship","Корабль-призрак"),
    ("bp-seven-seas","Семь морей"),
    ("bp-davy-jones-locker","Рундук Дейви Джонса"),
    ("bp-krakens-lair","Логово кракена"),
    ("bp-free-corsairs","Вольные корсары"),
    ("bp-cursed-galleon","Проклятый галеон"),
    ("bp-rum-barrel","Бочка рома"),
    ("bp-jolly-roger","Весёлый Роджер"),
    ("bp-captains-treasure","Сокровища капитана"),
    ("bp-forgotten-port","Забытый порт"),
    ("bp-storm-island","Остров штормов"),
];
fn pirate_room_parts(room:&str)->Option<(&'static str,&str)>{
    let (prefix,suffix)=room.rsplit_once('-')?;
    if suffix.len()!=12 || !suffix.bytes().all(|b|b.is_ascii_hexdigit()){return None;}
    PIRATE_NAMES.iter().find(|(slug,_)|*slug==prefix).map(|(_,title)|(*title,suffix))
}
fn room_title(room:&str)->String{
    match pirate_room_parts(room){Some((title,suffix))=>format!("{title} · {}",&suffix[..4].to_ascii_uppercase()),None=>room.to_owned()}
}
fn new_room()->String{
    use rand::Rng;
    let (slug,_)=PIRATE_NAMES[OsRng.gen_range(0..PIRATE_NAMES.len())];
    format!("{slug}-{}",&token()[..12])
}
fn address_args(owner:bool,room:&str)->Vec<&'static str>{
    if owner{vec!["--ipv4",if pirate_room_parts(room).is_some(){OWNER_IP}else{LEGACY_OWNER_IP}]}else{vec!["--dhcp"]}
}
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
fn invite(room:&str,secret:&str,hint:Option<Ipv4Addr>)->String{
    match hint{Some(ip)=>format!("BP2:{room}:{secret}:{ip}:11077"),None=>format!("BP1:{room}:{secret}")}
}
fn parse_invite(s:&str)->Option<(String,String,Option<Ipv4Addr>)>{
    let mut parts=s.trim().split(':');
    let version=parts.next()?;
    let (r,k)=(parts.next()?,parts.next()?);
    if !valid_room(r)||!valid_secret(k){return None;}
    let hint=match version{"BP1"=>None,"BP2"=>{let ip=private_hint(parts.next()?)?;if parts.next()? != "11077"{return None;}Some(ip)},_=>return None};
    if parts.next().is_some(){return None;}Some((r.to_owned(),k.to_owned(),hint))
}
fn cli(args: &[&str]) -> Result<String,String> {
    let mut c = Command::new(engine("easytier-cli"));
    hidden(&mut c);
    let mut child=c.args(["-p",RPC,"-o","json"]).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?;
    let stdout=child.stdout.take().ok_or("Нет stdout")?;
    let reader=std::thread::spawn(move||{let mut b=Vec::new();stdout.take(2*1024*1024).read_to_end(&mut b).map(|_|b)});
    let started=Instant::now();
    loop {
        match child.try_wait(){
            Ok(Some(status))=>{
                let bytes=reader.join().map_err(|_|"Ошибка чтения")?.map_err(|e|e.to_string())?;
                if !status.success(){return Err("Ядро пока не отвечает".into());}
                return Ok(String::from_utf8_lossy(&bytes).into_owned());
            }
            Ok(None) if started.elapsed()<Duration::from_secs(3)=>std::thread::sleep(Duration::from_millis(30)),
            _=>{let _=child.kill();let _=child.wait();return Err("Истекло время запроса к ядру".into());}
        }
    }
}
fn ip_from_node(s: &str) -> Option<String> {
    if let Ok(v)=serde_json::from_str::<serde_json::Value>(s) {
        for key in ["virtual_ipv4","virtual_ip","ipv4","ipv4_addr","Virtual IP","Virtual IPv4"] {
            if let Some(ip)=v.get(key).and_then(|v|v.as_str()).and_then(|s|s.split('/').next()).and_then(|s|s.parse::<Ipv4Addr>().ok()).filter(|ip|!ip.is_unspecified()) {return Some(ip.to_string());}
        }
    }
    for line in s.lines() {
        if line.to_ascii_lowercase().contains("virtual ip") || line.to_ascii_lowercase().contains("ipv4") {
            for word in line.split(|c: char| c.is_whitespace() || c == '│' || c == '|') {
                let ip = word.split('/').next().unwrap_or("");
                if ip.parse::<Ipv4Addr>().is_ok_and(|a|!a.is_unspecified()) {return Some(ip.to_string());}
            }
        }
    }
    None
}
#[derive(Default)]
struct Peer { ip: String, name: String, route: String, ping: String, loss:String, transport:String }
fn route_label(cost:&str)->String{
    match cost.to_ascii_lowercase().as_str() {"p2p"|"1"=>"Прямой".into(),"relay"=>"Через узел".into(),"local"=>"Локальный".into(),_=>match cost.parse::<u32>(){Ok(n) if n>1=>format!("Через узел ({n})"),_=>"Неизвестно".into()}}
}
fn tcp_probe(ip:Ipv4Addr,port:u16)->Result<u128,String>{
    if port==0{return Err("Некорректный порт".into());}
    let start=Instant::now();
    TcpStream::connect_timeout(&SocketAddr::from((ip,port)),Duration::from_secs(3)).map(|_|start.elapsed().as_millis()).map_err(|e|e.to_string())
}
fn json_peers(s:&str)->Result<(Option<String>,Vec<Peer>),String>{
    let value:serde_json::Value=serde_json::from_str(s).map_err(|e|e.to_string())?;
    let rows=value.as_array().or_else(||value.get("peers").and_then(|v|v.as_array())).ok_or("Неизвестный формат списка участников")?;
    let mut own=None;let mut peers=Vec::new();
    for row in rows {
        let field=|key:&str|row.get(key).map(|v|match v {serde_json::Value::String(s)=>s.clone(),serde_json::Value::Number(n)=>n.to_string(),_=>"—".into()}).unwrap_or("—".into());
        let addr=field("ipv4");
        let Some(ip)=addr.split('/').next().and_then(|s|s.parse::<Ipv4Addr>().ok()).filter(|a|!a.is_unspecified()) else{continue};
        let cost=field("cost");
        if cost.eq_ignore_ascii_case("local"){own=Some(ip.to_string());continue;}
        peers.push(Peer{ip:ip.to_string(),name:field("hostname"),route:route_label(&cost),ping:field("lat_ms"),loss:field("loss_rate"),transport:field("tunnel_proto")});
    }
    Ok((own,peers))
}
#[cfg(test)]
fn peers_from_table(s: &str) -> Vec<Peer> {
    s.lines().filter_map(|line| {
        let fields: Vec<_> = line.trim().trim_matches(|c| c == '│' || c == '|').split(|c| c == '│' || c == '|').map(str::trim).collect();
        if fields.len() < 4 {return None;}
        let ip = fields[0].split('/').next()?;
        ip.parse::<std::net::Ipv4Addr>().ok()?;
        if ip=="0.0.0.0"{return None;}
        Some(Peer{ip:ip.into(),name:fields[1].into(),route:route_label(fields[2]),ping:fields[3].into(),loss:fields.get(4).copied().unwrap_or("—").into(),transport:fields.get(7).copied().unwrap_or("—").into()})
    }).collect()
}
struct Snapshot { ip: Option<String>, peers: Vec<Peer>, ok: bool }
#[derive(Clone,Copy,PartialEq,Eq,Default,serde::Serialize,serde::Deserialize)]
enum Mode{Speed,#[default] Latency,Stable}
impl Mode {
    fn title(self)->&'static str{match self{Self::Speed=>"Максимальная скорость",Self::Latency=>"Минимальная задержка",Self::Stable=>"Стабильный"}}
    fn detail(self)->&'static str{match self{Self::Speed=>"Кратчайший маршрут, без сжатия",Self::Latency=>"Маршрут с минимальной задержкой",Self::Stable=>"Консервативный MTU 1280"}}
}
fn restart_delay(n:u8)->Duration{Duration::from_secs(match n{0=>2,1=>5,_=>10})}
mod speed;
mod profiles;
mod core_log;
const DIRECT_PORT:u16=11077;
struct App {
    settings:profiles::Settings, profile_name:String, selected:Option<usize>, storage_error:Option<String>, storage_status:String, page:u8,
    room: String, secret: String, input: String, nick: String, bootstrap: String, owner:bool, hint:Option<Ipv4Addr>,
    core_log:core_log::CoreLog, last_core_error:String, direct_port:Option<u16>,
    mode:Mode, autorecover:bool, retry_at:Option<Instant>, retries:u8, speed_rx:Option<mpsc::Receiver<String>>, speed_cancel:Option<std::sync::Arc<std::sync::atomic::AtomicBool>>, speed_result:String, preview:Option<String>, preview_frame:u8, probe_ip:String, probe_port:String, probe_result:String, probe_rx:Option<mpsc::Receiver<String>>, started:Option<Instant>, last_good:Option<Instant>,
    public: bool, broadcast: bool, child: Option<Child>, rx: Option<mpsc::Receiver<Snapshot>>,
    last: Instant, ip: Option<String>, peers: Vec<Peer>, status: String, online: bool, show_key: bool,
}
impl Default for App {
    fn default() -> Self {
        Self {settings:profiles::Settings::default(),profile_name:String::new(),selected:None,storage_error:None,storage_status:String::new(),page:0,owner:false,hint:None,core_log:core_log::CoreLog::default(),last_core_error:String::new(),direct_port:None,room: String::new(),secret:String::new(),input:String::new(),
            nick:std::env::var("COMPUTERNAME").or_else(|_|std::env::var("HOSTNAME")).unwrap_or_else(|_|"Player".into()),
            mode:Mode::Latency,autorecover:true,retry_at:None,retries:0,speed_rx:None,speed_cancel:None,speed_result:String::new(),preview:None,preview_frame:0,probe_ip:String::new(),probe_port:String::new(),probe_result:String::new(),probe_rx:None,started:None,last_good:None,
            bootstrap:String::new(),public:true,broadcast:false,child:None,rx:None,last:Instant::now(),
            ip:None,peers:vec![],status:"Создайте сеть или примите приглашение".into(),online:false,show_key:false}
    }
}
impl App {
    fn idle(&self)->bool{self.child.is_none() && self.retry_at.is_none()}
    fn persist(&mut self){
        if self.preview.is_some(){return;}
        if self.storage_error.is_some(){self.storage_status="Сохранение заблокировано: не удалось прочитать прежние настройки.".into();return;}
        match profiles::save(&self.settings){
            Ok(())=>self.storage_status="Сохранено на этом компьютере".into(),
            Err(e)=>self.storage_status=format!("Не удалось сохранить: {e}"),
        }
    }
    fn choose_profile(&mut self,i:usize){
        if !self.idle(){return;}
        if let Some(p)=self.settings.networks.get(i).cloned(){
            self.room=p.room;self.secret=p.secret;self.nick=p.nick;self.bootstrap=p.bootstrap;self.owner=p.owner;self.hint=p.hint.as_deref().and_then(private_hint);
            self.public=p.public;self.broadcast=p.broadcast;self.mode=p.mode;self.autorecover=p.autorecover;
            self.profile_name=p.name;self.selected=Some(i);self.input.clear();self.show_key=false;
            self.status="Сохранённая сеть выбрана".into();
        }
    }
    fn save_profile(&mut self){
        if !self.idle() || self.storage_error.is_some(){return;}
        let name=self.profile_name.trim();
        if name.is_empty() || name.chars().count()>64 || !valid_room(&self.room) || !valid_secret(&self.secret) || self.nick.trim().is_empty(){
            self.storage_status="Укажите название, имя устройства и создайте или импортируйте сеть.".into();return;
        }
        let profile=profiles::Network{name:name.into(),room:self.room.clone(),secret:self.secret.clone(),nick:self.nick.trim().into(),bootstrap:self.bootstrap.trim().into(),public:self.public,broadcast:self.broadcast,mode:self.mode,autorecover:self.autorecover,owner:self.owner,hint:if self.owner{None}else{self.hint.map(|a|a.to_string())}};
        if let Some(i)=self.settings.networks.iter().position(|p|p.room==profile.room && p.secret==profile.secret){
            self.settings.networks[i]=profile;self.selected=Some(i);
        }else if self.settings.networks.len()<64 {
            self.settings.networks.push(profile);self.selected=Some(self.settings.networks.len()-1);
        }else{self.storage_status="Лимит: 64 сохранённые сети".into();return;}
        self.persist();
    }
    fn forget_profile(&mut self,i:usize){
        if !self.idle() || self.storage_error.is_some() || i>=self.settings.networks.len(){return;}
        self.settings.networks.remove(i);
        self.settings.auto=self.settings.auto.and_then(|a|if a==i{None}else if a>i{Some(a-1)}else{Some(a)});
        if self.selected==Some(i){
            self.selected=None;self.room.clear();self.secret.clear();self.owner=false;self.hint=None;self.profile_name.clear();self.show_key=false;
            self.status="Сеть удалена с этого компьютера".into();
        }else if self.selected.is_some_and(|a|a>i){self.selected=self.selected.map(|a|a-1);}
        self.persist();
    }
    fn profiles_ui(&mut self,ui:&mut egui::Ui){
        ui.heading("Сохранённые сети");
        ui.label(RichText::new("Выберите сеть, чтобы подключиться без нового приглашения.").weak());
        if let Some(e)=&self.storage_error{ui.label(RichText::new(format!("Хранилище недоступно: {e}")).color(Color32::RED));}
        let mut choose=None;let mut remove=None;
        for (i,p) in self.settings.networks.iter().enumerate(){
            ui.separator();
            ui.horizontal(|ui|{
                ui.vertical(|ui|{
                    ui.label(RichText::new(&p.name).strong());
                    ui.label(RichText::new(if self.settings.auto==Some(i){"Автоподключение при запуске".to_owned()}else{room_title(&p.room)}).small().weak());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if ui.add_enabled(self.idle(),egui::Button::new("Выбрать")).clicked(){choose=Some(i);}
                    ui.add_enabled_ui(self.idle() && self.storage_error.is_none(),|ui|{
                        ui.menu_button("⋯",|ui|{
                            ui.label("Удалить сохранённое приглашение?");
                            if ui.button("Удалить").clicked(){remove=Some(i);ui.close_menu();}
                        });
                    });
                });
            });
        }
        if let Some(i)=choose{self.choose_profile(i);self.page=0;}
        if let Some(i)=remove{self.forget_profile(i);}
        if self.settings.networks.is_empty(){ui.label("Сохранённых сетей пока нет.");}
        ui.add_space(8.);
        let enabled=self.idle() && self.storage_error.is_none() && cfg!(windows);
        ui.add_enabled_ui(enabled,|ui|{
            ui.label("Название текущей сети");
            ui.add(egui::TextEdit::singleline(&mut self.profile_name).hint_text("Например, Друзья").desired_width(f32::INFINITY));
            if button(ui,"Сохранить текущую сеть").clicked(){self.save_profile();}
            if let Some(i)=self.selected{
                let mut auto=self.settings.auto==Some(i);
                if ui.checkbox(&mut auto,"Подключаться к выбранной сохранённой сети при запуске").changed(){
                    self.settings.auto=if auto{Some(i)}else{None};self.persist();
                }
            }
        });
        if !self.storage_status.is_empty(){ui.label(&self.storage_status);}
        ui.label(RichText::new("Хранение защищено DPAPI Windows. Удаление профиля не исключает других участников из сети.").small().weak());
    }
    fn stop(&mut self) {
        self.retry_at=None;self.cancel_speed();
        if let Some(mut c)=self.child.take() {let _=c.kill();let _=c.wait();}
        self.direct_port=None;self.rx=None; self.ip=None; self.peers.clear();self.online=false;self.started=None;self.last_good=None;self.probe_rx=None;self.probe_ip.clear();self.probe_result.clear();
    }
    fn cancel_speed(&mut self){
        if let Some(c)=self.speed_cancel.take(){c.store(true,std::sync::atomic::Ordering::Relaxed);}
        self.speed_rx=None;
    }
    fn speed(&mut self, receive:bool){
        if !self.online || self.speed_rx.is_some(){return;}
        let Some(local)=self.ip.as_deref().and_then(|s|s.parse::<Ipv4Addr>().ok()) else{return;};
        let Ok(peer)=self.probe_ip.parse::<Ipv4Addr>() else{self.speed_result="Выберите участника в списке".into();return;};
        if peer==local || !self.peers.iter().any(|p|p.ip==self.probe_ip){return;}
        let (tx,rx)=mpsc::channel();
        let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.speed_cancel=Some(cancel.clone());self.speed_rx=Some(rx);
        self.speed_result=if receive{"Ожидание теста от выбранного участника (20 с)"}else{"Измерение исходящей скорости (8 МиБ)…"}.into();
        std::thread::spawn(move||{
            let result=if receive{speed::receive(local,peer,&cancel)}else{speed::send(local,peer,&cancel)};
            let _=tx.send(result.unwrap_or_else(|e|format!("Тест не завершён: {e}")));
        });
    }
    fn invitation_code(&self)->String{
        let hint=if self.owner{
            if self.online && self.direct_port==Some(DIRECT_PORT){core_log::local_ipv4().and_then(|ip|private_hint(&ip.to_string()))}else{None}
        }else{self.hint};
        invite(&self.room,&self.secret,hint)
    }
    fn start(&mut self) {
        if !valid_room(&self.room) || !valid_secret(&self.secret) || self.nick.trim().is_empty() {
            self.status="Введите имя устройства и создайте или импортируйте сеть".into();return;
        }
        if !core_log::is_elevated(){
            self.status="Для виртуального адаптера нужны права администратора. Закройте приложение и запустите Start.cmd.".into();return;
        }
        let peer=self.bootstrap.trim();
        if !self.public && !peer.is_empty() && !(peer.starts_with("udp://") || peer.starts_with("tcp://")) {
            self.status="Адрес узла должен начинаться с udp:// или tcp://".into();return;
        }
        if TcpListener::bind(RPC).is_err(){self.status="Локальный RPC-порт занят. Закройте другой экземпляр.".into();return;}
        let bin=engine("easytier-core");
        if !bin.is_file() || !engine("easytier-cli").is_file() {
            self.status="Нет сетевого ядра. Распакуйте весь архив приложения.".into();return;
        }
        let mut c=Command::new(&bin);
        hidden(&mut c);
        let port=if self.owner && TcpListener::bind(("0.0.0.0",DIRECT_PORT)).is_ok(){DIRECT_PORT}else{0};
        let tcp=format!("tcp://0.0.0.0:{port}");
        c.current_dir(bin.parent().unwrap()).args(address_args(self.owner,&self.room)).args(["--hostname",self.nick.trim(),"--rpc-portal",RPC,"--instance-name","black-pearl","--default-protocol","udp","--bind-device","false","--console-log-level","warn","--listeners",&tcp,"udp://0.0.0.0:0"])
            .env("ET_NETWORK_NAME",&self.room).env("ET_NETWORK_SECRET",&self.secret)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let peers=peer_candidates(self.public,peer,if self.owner{None}else{self.hint});
        for peer in peers{c.args(["--peers",peer.as_str()]);}
        match self.mode {
            Mode::Latency=>{c.arg("--latency-first");}
            Mode::Speed=>{c.args(["--compression","none"]);}
            Mode::Stable=>{c.args(["--mtu","1280"]);}
        }
        if self.broadcast && cfg!(windows){c.arg("--enable-udp-broadcast-relay");}
        match c.spawn() {
            Ok(mut child)=>{
                self.core_log=core_log::CoreLog::capture(&mut child,self.secret.clone());
                if self.retries==0{self.last_core_error.clear();}
                self.direct_port=if port==0{None}else{Some(port)};
                self.child=Some(child);self.started=Some(Instant::now());self.status="Запуск виртуальной сети…".into();self.last=Instant::now()-Duration::from_secs(10);
            }
            Err(e)=>self.status=format!("Ошибка запуска: {e}"),
        }
    }
    fn probe(&mut self){
        let Ok(ip)=self.probe_ip.parse::<Ipv4Addr>() else {self.probe_result="Выберите участника".into();return;};
        let Ok(port)=self.probe_port.trim().parse::<u16>() else {self.probe_result="Введите порт от 1 до 65535".into();return;};
        if port==0 || !self.online || !self.peers.iter().any(|p|p.ip==self.probe_ip) || self.ip.as_deref()==Some(self.probe_ip.as_str()){
            self.probe_result="Выберите доступного участника и корректный порт".into();return;
        }
        let (tx,rx)=mpsc::channel();self.probe_rx=Some(rx);self.probe_result=format!("Проверка {ip}:{port}…");
        std::thread::spawn(move||{let result=match tcp_probe(ip,port){Ok(ms)=>format!("{ip}:{port} · TCP доступен ({ms} мс)"),Err(e)=>format!("{ip}:{port} · TCP недоступен: {e}")};let _=tx.send(result);});
    }
    fn tick(&mut self) {
        if self.preview.is_some(){return;}
        if let Some(rx)=&self.speed_rx{
            match rx.try_recv(){
                Ok(s)=>{self.speed_result=s;self.speed_rx=None;self.speed_cancel=None;}
                Err(mpsc::TryRecvError::Disconnected)=>{self.speed_rx=None;self.speed_cancel=None;self.speed_result="Тест прерван".into();}
                _=>{}
            }
        }
        if self.retry_at.is_some_and(|t|Instant::now()>=t){
            self.retry_at=None;self.start();
            if self.child.is_none(){self.status.push_str(" · автоматическое восстановление остановлено");}
        }
        if let Some(rx)=&self.probe_rx{
            match rx.try_recv(){
                Ok(s)=>{self.probe_result=s;self.probe_rx=None;}
                Err(mpsc::TryRecvError::Disconnected)=>{self.probe_rx=None;self.probe_result="Проверка прервана".into();}
                _=>{}
            }
        }
        if let Some(c)=self.child.as_mut() {
            match c.try_wait() {
                Ok(Some(s))=>{self.last_core_error=format!("Код завершения: {s}\n{}",self.core_log.tail());self.stop();if self.autorecover && self.retries<3 {let delay=restart_delay(self.retries);self.retries+=1;self.retry_at=Some(Instant::now()+delay);self.status=format!("Ядро завершилось ({s}) · повтор {}/3 через {} с",self.retries,delay.as_secs());}else{self.status=format!("Ядро завершилось ({s}). Откройте Диагностику и скопируйте ошибку.");}return;}
                Err(e)=>{self.stop();self.status=format!("Ошибка ядра: {e}");return;}
                _=>{}
            }
        }
        if let Some(rx)=&self.rx {
            match rx.try_recv(){
                Ok(s)=>{self.rx=None;self.online=s.ok && s.ip.is_some();self.ip=s.ip;self.peers=s.peers;
                    if self.online {self.last_good=Some(Instant::now());if self.started.is_some_and(|t|t.elapsed()>Duration::from_secs(60)){self.retries=0;}}
                    self.status=if self.online {
                        if self.peers.iter().any(|p|Some(p.ip.as_str())!=self.ip.as_deref()){"Виртуальная сеть активна"}else{"Сеть создана · ожидаем участников"}
                    } else if self.started.is_some_and(|t|t.elapsed()>Duration::from_secs(25)) {"Нет ответа сети. Проверьте права, адаптер и узлы; можно переподключиться."}
                    else {if self.owner{"Запускаем локальный сетевой интерфейс…"}else{"Ожидаем создателя сети и виртуальный IPv4…"}}.into();}
                Err(mpsc::TryRecvError::Disconnected)=>{self.rx=None;self.online=false;self.ip=None;self.peers.clear();self.status="Не удалось обновить состояние".into();}
                _=>{}
            }
        }
        if self.child.is_some() && self.rx.is_none() && self.last.elapsed()>=Duration::from_secs(3) {
            self.last=Instant::now();let (tx,rx)=mpsc::channel();self.rx=Some(rx);
            std::thread::spawn(move || {
                let peers=cli(&["peer"]).and_then(|s|json_peers(&s));
                let snap=match peers{Ok((own,peers))=>{let ip=own.or_else(||cli(&["node"]).ok().and_then(|s|ip_from_node(&s)));Snapshot{ip,peers,ok:true}},Err(_)=>Snapshot{ip:None,peers:vec![],ok:false}};
                let _=tx.send(snap);
            });
        }
    }
}
impl Drop for App { fn drop(&mut self){self.stop();} }
fn button(ui:&mut egui::Ui,label:&str)->egui::Response {
    ui.add_sized([ui.available_width(),40.],egui::Button::new(RichText::new(label).size(16.)))
}
fn card(ui:&mut egui::Ui, f:impl FnOnce(&mut egui::Ui)) {
    let fill=if ui.visuals().dark_mode{Color32::from_rgb(28,32,40)}else{Color32::WHITE};
    egui::Frame::new().fill(fill).corner_radius(12).inner_margin(16).show(ui,f);
}
fn apply_theme(ctx:&egui::Context,light:bool){
    let mut visuals=if light{egui::Visuals::light()}else{egui::Visuals::dark()};
    visuals.panel_fill=if light{Color32::from_rgb(238,242,245)}else{Color32::from_rgb(17,20,26)};
    visuals.selection.bg_fill=if light{Color32::from_rgb(178,224,215)}else{Color32::from_rgb(37,111,103)};
    ctx.set_visuals(visuals);
    ctx.style_mut(|s|{s.spacing.item_spacing=egui::vec2(8.,8.);s.spacing.button_padding=egui::vec2(12.,7.);s.text_styles.insert(egui::TextStyle::Body,egui::FontId::proportional(15.));});
}
impl eframe::App for App {
    fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame) {
        self.tick();ctx.request_repaint_after(Duration::from_millis(if self.child.is_some() || self.retry_at.is_some(){500}else{1000}));
        if let Some(path)=self.preview.clone(){
            for event in ctx.input(|i|i.events.clone()){
                if let egui::Event::Screenshot{image,..}=event{
                    let bytes:Vec<u8>=image.pixels.iter().flat_map(|p|p.to_array()).collect();
                    let _=image::save_buffer(&path,&bytes,image.size[0] as u32,image.size[1] as u32,image::ColorType::Rgba8);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            self.preview_frame=self.preview_frame.saturating_add(1);
            if self.preview_frame==3{ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));}
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        egui::CentralPanel::default().show(ctx,|ui|{
            ui.add_space(12.);
            ui.horizontal(|ui|{
                ui.label(RichText::new("●").size(30.).color(Color32::from_rgb(137,216,198)));
                ui.vertical(|ui|{ui.heading("Чёрная жемчужина");ui.label(RichText::new("PRIVATE MESH  /  0.6.0 alpha").weak().size(11.));});
            });
            if self.preview.is_some(){ui.label(RichText::new("ДЕМОНСТРАЦИЯ · тестовые данные").color(Color32::YELLOW));}
            ui.add_space(16.);
            ui.horizontal_wrapped(|ui|{
                for (i,label) in [(0,"Сеть"),(1,"Сохранённые"),(2,"Диагностика"),(3,"Настройки")]{
                    ui.selectable_value(&mut self.page,i,label);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt(self.page).show(ui,|ui|{
                if self.page==1{card(ui,|ui|self.profiles_ui(ui));return;}
                if self.page==0 {
                card(ui,|ui|{
                    ui.horizontal(|ui|{
                        ui.label(RichText::new(if self.online {"● В сети"} else {"● Не подключено"}).color(if self.online {Color32::LIGHT_GREEN} else {Color32::GRAY}).size(18.));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.label(RichText::new(room_title(&self.room)).weak());});
                    });
                    ui.label(&self.status);
                    if !self.last_core_error.is_empty() && ui.small_button("Ошибка ядра · открыть диагностику").clicked(){self.page=2;}
                    ui.add_space(8.);
                    ui.horizontal(|ui|{
                        ui.label("Ваш IPv4");
                        ui.label(RichText::new(self.ip.as_deref().unwrap_or("—")).monospace().size(22.));
                        if let Some(ip)=&self.ip {if ui.small_button("Копировать").clicked(){ctx.copy_text(ip.clone());}}
                    });
                    ui.add_space(8.);
                    if self.child.is_some() || self.retry_at.is_some() || self.preview.is_some() && self.online{
                        ui.horizontal(|ui|{
                            if ui.button("Отключиться").clicked(){self.stop();self.retries=0;self.status="Отключено".into();}
                            if ui.button("Переподключиться").clicked(){self.stop();self.retries=0;self.start();}
                        });
                        if let Some(t)=self.last_good {ui.label(RichText::new(format!("Последний ответ ядра: {} с назад",t.elapsed().as_secs())).weak());}
                    if self.online && self.owner {
                        if let Some(port)=self.direct_port {
                            if let Some(addr)=core_log::local_ipv4(){
                                let endpoint=format!("tcp://{addr}:{port}");
                                ui.horizontal_wrapped(|ui|{
                                    ui.label(RichText::new(format!("Начальный узел в LAN: {endpoint}")).small());
                                    if ui.small_button("Копировать узел").clicked(){ctx.copy_text(endpoint);}
                                });
                                ui.label(RichText::new("Укажите этот адрес в настройках другого устройства. Проверьте разрешение входящего TCP в брандмауэре для ядра (частная сеть).").small().weak());
                            }else{ui.label(format!("TCP-порт начального узла: {port} (адрес ПК можно посмотреть через ipconfig)"));}
                        }else{ui.label("Порт 11077 занят: ядро использует динамический порт.");}
                    }
                    }
                    else if button(ui,"Подключиться").clicked(){self.retries=0;self.start();}
                });
                ui.add_space(12.);
                card(ui,|ui|{
                    ui.heading("Производительность");
                    ui.add_enabled_ui(self.child.is_none() && self.retry_at.is_none(),|ui|{
                        egui::ComboBox::from_id_salt("performance").selected_text(self.mode.title()).show_ui(ui,|ui|{
                            for mode in [Mode::Speed,Mode::Latency,Mode::Stable]{ui.selectable_value(&mut self.mode,mode,mode.title());}
                        });
                        ui.label(RichText::new(self.mode.detail()).weak());
                        ui.checkbox(&mut self.autorecover,"Восстанавливать подключение автоматически");
                    });
                });
                ui.add_space(12.);
                card(ui,|ui|{
                    ui.heading("Сеть");
                    ui.add_enabled_ui(self.child.is_none() && self.retry_at.is_none(),|ui|{
                        ui.label("Имя устройства");ui.add(egui::TextEdit::singleline(&mut self.nick).desired_width(f32::INFINITY));
                        ui.add_space(6.);
                        if button(ui,"Создать новую сеть").clicked(){
                            self.secret=token();self.room=new_room();self.owner=true;self.hint=None;self.selected=None;self.profile_name=room_title(&self.room);self.show_key=false;self.status="Сеть создана. Нажмите Подключиться.".into();
                        }
                        ui.label("Приглашение от друга");
                        ui.add(egui::TextEdit::singleline(&mut self.input).password(true).hint_text("BP1:…").desired_width(f32::INFINITY));
                        if button(ui,"Принять приглашение").clicked(){
                            if let Some((r,k,hint))=parse_invite(&self.input){let same=self.room==r && self.secret==k; if !same{self.owner=self.settings.networks.iter().any(|p|p.owner && p.room==r && p.secret==k);self.selected=None;self.profile_name=room_title(&r);} self.room=r;self.secret=k;self.hint=if self.owner{None}else{hint};self.show_key=false;self.input.clear();self.status="Приглашение принято".into();}
                            else {self.status="Некорректное приглашение".into();}
                        }
                    });
                    if valid_secret(&self.secret) {
                        ui.label(RichText::new(if self.owner{"Вы создатель сети · постоянный IPv4"}else{"Вы участник · автоматический IPv4"}).weak());
                        if self.owner && !self.online {ui.label(RichText::new("Скопируйте приглашение после подключения хоста: в него добавится локальный адрес, если он доступен.").small().weak());}
                        if !self.owner && self.hint.is_some(){ui.label(RichText::new("Приглашение содержит прямой адрес хоста. Автоматический режим проверит его и общие узлы.").small().weak());}
                        ui.add_space(5.);
                        if button(ui,"Скопировать приглашение").clicked(){ctx.copy_text(self.invitation_code());self.status="Приглашение скопировано. Передайте только друзьям.".into();}
                        if button(ui,"Сохранённые сети / сохранить эту сеть").clicked(){self.page=1;}
                        ui.checkbox(&mut self.show_key,"Показать приглашение");
                        if self.show_key {ui.label(RichText::new(self.invitation_code()).monospace().small());}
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
                            ui.vertical(|ui|{
                                ui.label(RichText::new(&p.name).strong());
                                ui.label(RichText::new(format!("{} · {} · {} мс",p.ip,p.route,p.ping)).weak());
                                ui.label(RichText::new(format!("Транспорт: {} · Потери (ядро): {}",p.transport,p.loss)).small().weak());
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                if ui.small_button("IP").clicked(){ctx.copy_text(p.ip.clone());}
                                if ui.small_button("TCP").clicked() && self.probe_rx.is_none(){self.probe_ip=p.ip.clone();self.probe_result.clear();self.page=2;}
                            });
                        });
                    }
                    if count==0 {ui.label("Другие участники пока не обнаружены.");}
                    ui.add_space(4.);ui.label(RichText::new("Используйте виртуальные IP участников в любых TCP/UDP-приложениях.").weak());
                });
                ui.add_space(12.);
                }
                if self.page==2 {
                card(ui,|ui|{
                    ui.heading("Диагностика подключения");
                    let log=self.core_log.tail();
                    if !self.last_core_error.is_empty() || !log.is_empty(){
                        ui.label("Журнал ядра (последние сообщения)");
                        let report=format!("{}\n{}",self.last_core_error,log);
                        if ui.button("Копировать диагностику").clicked(){ctx.copy_text(report.clone());}
                        egui::ScrollArea::vertical().id_salt("core-log").max_height(190.).show(ui,|ui|{
                            ui.label(RichText::new(report).monospace().small());
                        });
                        ui.separator();
                    }
                    ui.label("Выберите участника");
                    egui::ComboBox::from_id_salt("diagnostic_peer").selected_text(if self.probe_ip.is_empty(){"—"}else{self.probe_ip.as_str()}).show_ui(ui,|ui|{
                        for p in &self.peers{if Some(p.ip.as_str())!=self.ip.as_deref(){ui.selectable_value(&mut self.probe_ip,p.ip.clone(),format!("{} · {}",p.name,p.ip));}}
                    });
                    ui.label("Проверить TCP-порт выбранного участника");
                    ui.horizontal(|ui|{
                        ui.label(if self.probe_ip.is_empty(){"Выберите TCP рядом с участником"}else{self.probe_ip.as_str()});
                        ui.add(egui::TextEdit::singleline(&mut self.probe_port).hint_text("Порт").desired_width(80.));
                    });
                    if ui.add_enabled(self.online && self.probe_rx.is_none() && !self.probe_ip.is_empty(),egui::Button::new("Проверить доступность")).clicked(){self.probe();}
                    if !self.probe_result.is_empty(){ui.label(&self.probe_result);}
                    ui.separator();
                    ui.heading("Тест скорости");
                    ui.label("На одном ПК — принять тест, на другом — отправить. Выберите друг друга.");
                    ui.horizontal_wrapped(|ui|{
                        let enabled=self.online && self.speed_rx.is_none() && !self.probe_ip.is_empty();
                        if ui.add_enabled(enabled,egui::Button::new("Принять тест")).clicked(){self.speed(true);}
                        if ui.add_enabled(enabled,egui::Button::new("Отправить 8 МиБ")).clicked(){self.speed(false);}
                        if ui.add_enabled(self.speed_rx.is_some(),egui::Button::new("Отмена")).clicked(){self.cancel_speed();self.speed_result="Отменено".into();}
                    });
                    if !self.speed_result.is_empty(){ui.label(&self.speed_result);}
                    ui.label(RichText::new("Тест TCP, только с выбранным участником. Порт 45991; разрешите его только на виртуальном адаптере.").small().weak());
                    ui.label(RichText::new("Недоступный порт не обязательно означает сбой VPN: проверьте сервер и брандмауэр.").small().weak());
                });
                ui.add_space(12.);
                }
                if self.page==3 {
                card(ui,|ui|{
                    ui.heading("Оформление");
                    ui.horizontal(|ui|{
                        let mut light=self.settings.light;
                        ui.selectable_value(&mut light,false,"Тёмная");
                        ui.selectable_value(&mut light,true,"Светлая");
                        if light!=self.settings.light{self.settings.light=light;apply_theme(ctx,light);self.persist();}
                    });
                    ui.add_space(8.);
                    ui.heading("Работа приложения");
                    if ui.button("Свернуть в панель задач").clicked(){ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));}
                    ui.label(RichText::new("При сворачивании VPN продолжает работать. При закрытии окна VPN отключается.").weak());
                    if !self.storage_status.is_empty(){ui.label(&self.storage_status);}
                });
                ui.add_space(12.);
                card(ui,|ui|{
                    ui.heading("Сетевые настройки");
                    {
                        ui.add_enabled_ui(self.idle(),|ui|{
                            ui.checkbox(&mut self.public,"Автоматически: прямой адрес из приглашения и общие узлы");
                            if !self.public {ui.label("Свой узел (пусто — ожидать входящее соединение)");ui.text_edit_singleline(&mut self.bootstrap);}
                            ui.label("Режим производительности выбирается на главном экране.");
                            ui.checkbox(&mut self.broadcast,"Пересылать UDP broadcast с физических интерфейсов (Windows, эксперимент)");
                            ui.label(RichText::new("Broadcast включайте только в доверенной локальной сети. Не все протоколы обнаружения поддерживаются.").small().weak());
                        });
                        ui.label(RichText::new("Трафик обычного интернета не перенаправляется. Публичный узел может ретранслировать трафик.").weak());
                    }
                });
                }
            });
        });
    }
}
fn main()->eframe::Result<()> {
    eframe::run_native("Чёрная жемчужина",eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size(if std::env::var_os("BP_SCREENSHOT").is_some(){[640.,1100.]}else{[570.,760.]}).with_min_inner_size([440.,480.]),..Default::default()},Box::new(|cc|{
        let mut app=App::default();
        if let Ok(path)=std::env::var("BP_SCREENSHOT"){
            app.preview=Some(path);app.nick="Pearl-PC".into();app.room="pearl-demo".into();
            if std::env::var("BP_SCREEN_STATE").as_deref()==Ok("online"){
                app.online=true;app.ip=Some("10.42.0.1".into());app.status="Виртуальная сеть активна · демонстрация".into();
                app.peers=vec![Peer{ip:"10.42.0.2".into(),name:"Alex".into(),route:"Прямой".into(),ping:"18".into(),loss:"0.0%".into(),transport:"udp".into()},Peer{ip:"10.42.0.3".into(),name:"Dmitry".into(),route:"Через узел".into(),ping:"43".into(),loss:"0.2%".into(),transport:"tcp".into()}];
                app.probe_ip="10.42.0.2".into();app.probe_port="8080".into();app.speed_result="Пример: 86.4 Мбит/с · 8 МиБ".into();
            }
        }
        if app.preview.is_none() && cfg!(windows){
            match profiles::load(){
                Ok(settings)=>{app.settings=settings;if let Some(i)=app.settings.auto{app.choose_profile(i);app.start();}},
                Err(e)=>app.storage_error=Some(e),
            }
        }
        apply_theme(&cc.egui_ctx,app.settings.light);
        Ok(Box::new(app))
    }))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn owner_address_args(){
        assert_eq!(address_args(true,"bp-treasure-island-0123456789ab"),vec!["--ipv4","10.77.77.7/24"]);
        assert_eq!(address_args(true,"pearl-0123456789ab"),vec!["--ipv4","10.126.126.1/24"]);
        assert_eq!(address_args(false,"bp-treasure-island-0123456789ab"),vec!["--dhcp"]);
    }
    #[test] fn pirate_rooms(){
        for (slug,title) in PIRATE_NAMES{
            let room=format!("{slug}-0123456789ab");
            assert!(valid_room(&room));
            assert_eq!(room_title(&room),format!("{title} · 0123"));
            let secret=token();
            assert_eq!(parse_invite(&invite(&room,&secret,None)),Some((room,secret,None)));
        }
        let room=new_room();assert!(valid_room(&room));assert!(pirate_room_parts(&room).is_some());
        assert_eq!(room_title("pearl-legacy"),"pearl-legacy");
    }
    #[test] fn invite_roundtrip(){let s=token();assert_eq!(parse_invite(&invite("pearl-test",&s,None)),Some(("pearl-test".into(),s.clone(),None)));assert!(parse_invite("BP1:bad room:abc").is_none());
        let ip="192.168.1.10".parse::<Ipv4Addr>().unwrap();
        let code=invite("pearl-test",&s,Some(ip));
        assert_eq!(parse_invite(&code),Some(("pearl-test".into(),s.clone(),Some(ip))));
        for bad in ["127.0.0.1","8.8.8.8","10.77.77.7","10.126.126.1"]{assert!(parse_invite(&format!("BP2:pearl-test:{s}:{bad}:11077")).is_none());}
        assert!(parse_invite(&format!("BP2:pearl-test:{s}:192.168.1.10:80")).is_none());
        let peers=peer_candidates(true,"",Some(ip));assert_eq!(peers.len(),5);assert_eq!(peers[0],"tcp://192.168.1.10:11077");assert_eq!(peer_candidates(false,"tcp://192.168.1.10:11077",Some(ip)),vec!["tcp://192.168.1.10:11077"]);assert!(peer_candidates(false,"",None).is_empty());
    }
    #[test] fn peer_parse(){let p=peers_from_table("│ 10.0.0.2 │ Friend │ 1 │ 12.5 │ 0 │ 100 │ 200 │ udp │");assert_eq!(p.len(),1);assert_eq!(p[0].ip,"10.0.0.2");assert_eq!(p[0].route,"Прямой");assert_eq!(p[0].transport,"udp");assert_eq!(p[0].loss,"0");}
    #[test] fn relay_parse(){assert_eq!(route_label("2"),"Через узел (2)");assert_eq!(route_label("-"),"Неизвестно");assert!(peers_from_table("│ 0.0.0.0 │ public │ 1 │ 1 │").is_empty());}
    #[test] fn tcp_probe_local(){let l=TcpListener::bind("127.0.0.1:0").unwrap();assert!(tcp_probe(Ipv4Addr::LOCALHOST,l.local_addr().unwrap().port()).is_ok());assert!(tcp_probe(Ipv4Addr::LOCALHOST,0).is_err());}
    #[test] fn json_peer_parse(){let (own,peers)=json_peers(r#"[{"ipv4":"10.0.0.1","cost":"Local"},{"ipv4":"10.0.0.2","hostname":"Friend","cost":"p2p","lat_ms":"12.5","loss_rate":"0.0%","tunnel_proto":"udp"},{"ipv4":"","hostname":"public"}]"#).unwrap();assert_eq!(own.as_deref(),Some("10.0.0.1"));assert_eq!(peers.len(),1);assert_eq!(peers[0].route,"Прямой");assert!(json_peers("bad").is_err());}
    #[test] fn retry_bounds(){assert_eq!(restart_delay(0).as_secs(),2);assert_eq!(restart_delay(2).as_secs(),10);}
    #[test] fn node_parse(){assert_eq!(ip_from_node("│ Virtual IP │ 10.0.0.1/24 │"),Some("10.0.0.1".into()));}
}
