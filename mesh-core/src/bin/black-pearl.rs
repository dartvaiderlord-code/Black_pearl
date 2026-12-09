#![cfg_attr(all(windows,not(debug_assertions)),windows_subsystem="windows")]
#[cfg(not(windows))]
fn main(){eprintln!("Windows GUI is built only for Windows.");}
#[cfg(windows)]
mod win {
    use anyhow::{anyhow,Result};
    use black_pearl_mesh::{Mesh,Invitation,create_session,MTU};
    use eframe::egui::{self,RichText};
    use std::{sync::{Arc,mpsc},time::Duration,net::{IpAddr,Ipv4Addr}};
    fn elevated()->bool{#[link(name="shell32")]extern "system"{fn IsUserAnAdmin()->i32;}unsafe{IsUserAnAdmin()!=0}}
    // Use the numeric interface index, not a quoted alias containing spaces.
    // Keep the session active while Windows configures the interface.
    fn netsh(args:&[&str])->Result<()>{
        use std::os::windows::process::CommandExt;
        let out=std::process::Command::new("netsh.exe").args(args).creation_flags(0x08000000).output()?;
        if !out.status.success(){return Err(anyhow!("netsh {:?}: {}\n{}\n{}",args,out.status,String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr)));}
        Ok(())
    }
    fn retry<T>(stage:&str,mut f:impl FnMut()->Result<T>)->Result<T>{
        let mut last=None;
        for _ in 0..20{
            match f(){Ok(v)=>return Ok(v),Err(e)=>last=Some(e)}
            std::thread::sleep(Duration::from_millis(500));
        }
        Err(anyhow!("{stage}: {}",last.map(|e|format!("{e:#}")).unwrap_or_default()))
    }
    // WinTun's link MTU is not the IPv4 network-layer MTU.
    // Query and configure the actual AF_INET row for this interface.
    fn ipv4_interface(index:u32)->Result<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IPINTERFACE_ROW>{
        use windows_sys::Win32::{NetworkManagement::IpHelper::{GetIpInterfaceEntry,InitializeIpInterfaceEntry,MIB_IPINTERFACE_ROW},Networking::WinSock::AF_INET};
        let mut row:MIB_IPINTERFACE_ROW=unsafe{std::mem::zeroed()};
        unsafe{InitializeIpInterfaceEntry(&mut row);}
        row.Family=AF_INET;
        row.InterfaceIndex=index;
        let code=unsafe{GetIpInterfaceEntry(&mut row)};
        if code!=0{return Err(anyhow!("GetIpInterfaceEntry(AF_INET, {index}): {}",std::io::Error::from_raw_os_error(code as i32)));}
        Ok(row)
    }
    fn configure_ipv4_mtu(index:u32)->Result<()>{
        use windows_sys::Win32::NetworkManagement::IpHelper::SetIpInterfaceEntry;
        let mut row=ipv4_interface(index)?;
        if row.NlMtu!=MTU as u32{
            // Microsoft requires SitePrefixLength == 0 for AF_INET writes.
            // GetIpInterfaceEntry may return a nonzero/invalid value for this field.
            // https://learn.microsoft.com/windows/win32/api/netioapi/nf-netioapi-setipinterfaceentry
            let old_prefix=row.SitePrefixLength;
            row.SitePrefixLength=0;
            row.NlMtu=MTU as u32;
            let code=unsafe{SetIpInterfaceEntry(&mut row)};
            if code!=0{
                let native_error=std::io::Error::from_raw_os_error(code as i32);
                // Alternative system configuration path, never accept success without AF_INET readback.
                let interface=format!("interface={index}");
                let mtu=format!("mtu={MTU}");
                let fallback=netsh(&["interface","ipv4","set","subinterface",&interface,&mtu,"store=active"]);
                let actual=ipv4_interface(index)?.NlMtu;
                if actual!=MTU as u32{return Err(anyhow!("SetIpInterfaceEntry(AF_INET, {index}): {native_error}; original SitePrefixLength={old_prefix}; netsh={fallback:?}; actual IPv4 MTU={actual}"));}
            }
        }
        let actual=ipv4_interface(index)?.NlMtu;
        if actual!=MTU as u32{return Err(anyhow!("IPv4 MTU not applied: expected {MTU}, got {actual}"));}
        Ok(())
    }
    fn adapter(ip:Ipv4Addr)->Result<Arc<wintun::Session>>{
        if !elevated(){return Err(anyhow!("Запустите Black Pearl от администратора (Start.cmd)"));}
        let dll=std::env::current_exe()?.parent().ok_or_else(||anyhow!("Нет каталога программы"))?.join("wintun.dll");
        let w=unsafe{wintun::load_from_path(dll)}.map_err(|e|anyhow!("WinTun: {e}"))?;
        let a=wintun::Adapter::create(&w,"Black Pearl Direct","BlackPearl",None).map_err(|e|anyhow!("Адаптер: {e}"))?;
        let session=Arc::new(a.start_session(4*1024*1024).map_err(|e|anyhow!("TUN session: {e}"))?);
        let index=a.get_adapter_index().map_err(|e|anyhow!("Interface index: {e}"))?;
        let name=format!("name={index}");
        let address=format!("address={ip}");
        retry("IPv4 assignment",||netsh(&["interface","ipv4","set","address",&name,"source=static",&address,"mask=255.255.255.0","gateway=none","store=active"]))?;
        retry("IPv4 MTU",||configure_ipv4_mtu(index))?;
        retry("IPv4 verification",||{
            let ips=a.get_addresses().map_err(|e|anyhow!("{e}"))?;
            if !ips.contains(&IpAddr::V4(ip)){return Err(anyhow!("Interface {index}: expected {ip}, actual {ips:?}"));}
            let mask=a.get_netmask_of_address(&IpAddr::V4(ip)).map_err(|e|anyhow!("{e}"))?;
            if mask!=IpAddr::V4(Ipv4Addr::new(255,255,255,0)){return Err(anyhow!("Unexpected subnet mask: {mask}"));}
            let mtu=ipv4_interface(index)?.NlMtu;
            if mtu!=MTU as u32{return Err(anyhow!("Unexpected IPv4 MTU: {mtu}"));}
            let gateways=a.get_gateways().map_err(|e|anyhow!("Read gateways: {e}"))?;
            if gateways.iter().any(|g|g.is_ipv4()&&!g.is_unspecified()){return Err(anyhow!("Unexpected IPv4 gateways: {gateways:?}"));}
            Ok(())
        })?;
        Ok(session)
    }
    fn pump(mesh:&mut Mesh,tun:&Option<Arc<wintun::Session>>)->Result<()>{
        for d in mesh.poll()?{
            if let Some(t)=tun{if mesh.incoming_ip(&d){
                if let Ok(mut p)=t.allocate_send_packet(d.payload.len() as u16){p.bytes_mut().copy_from_slice(&d.payload);t.send_packet(p);}
            }}
        }
        if let Some(t)=tun{for _ in 0..128{
            let p=match t.try_receive().map_err(|e|anyhow!("Чтение TUN: {e}"))?{Some(p)=>p,None=>break};
            let _=mesh.send_ip(p.bytes());
        }}
        Ok(())
    }
    enum Cmd{Accept(String),Stop}
    enum Event{Ready(String,String,String),Status(String,String),Accepted(u8),Rejected(String),Error(String)}
    fn worker(code:String,stun:String,rx:mpsc::Receiver<Cmd>,tx:mpsc::Sender<Event>)->Result<()>{
        let (mut mesh,note)=create_session(&code,&stun)?;
        let _=tx.send(Event::Ready(mesh.invitation().encode()?,mesh.invitation().title(),note));
        let mut tun=None;
        let mut last=std::time::Instant::now()-Duration::from_secs(2);
        loop{
            for _ in 0..16{match rx.try_recv(){
                Ok(Cmd::Stop)|Err(mpsc::TryRecvError::Disconnected)=>return Ok(()),
                Ok(Cmd::Accept(code))=>{match Invitation::parse(&code).and_then(|i|mesh.accept(&i)){Ok(ip)=>{let _=tx.send(Event::Accepted(ip));},Err(e)=>{let _=tx.send(Event::Rejected(e.to_string()));}}},
                Err(mpsc::TryRecvError::Empty)=>break,
            }}
            if tun.is_none(){if let Some(ip)=mesh.ip(){tun=Some(adapter(ip)?);}}
            pump(&mut mesh,&tun)?;
            if last.elapsed()>=Duration::from_millis(400){
                last=std::time::Instant::now();
                let ip=mesh.ip().map(|i|i.to_string()).unwrap_or_else(||"Ожидаем хоста".into());
                let peers=mesh.peers().iter().map(|p|format!("10.77.77.{} · {}",p.ip,if p.direct{"Прямой UDP"}else{"Пробивание NAT…"})).collect::<Vec<_>>().join("\n");
                if tx.send(Event::Status(ip,peers)).is_err(){return Ok(());}
            }
            std::thread::sleep(Duration::from_millis(if tun.is_some(){2}else{20}));
        }
    }
    const ACCENT:egui::Color32=egui::Color32::from_rgb(137,216,198);
    const DARK:egui::Color32=egui::Color32::from_rgb(18,23,30);
    fn accent(ui:&egui::Ui)->egui::Color32{if ui.visuals().dark_mode{ACCENT}else{egui::Color32::from_rgb(14,113,95)}}
    fn panel(ui:&mut egui::Ui,content:impl FnOnce(&mut egui::Ui)){
        let fill=if ui.visuals().dark_mode{egui::Color32::from_rgb(28,35,44)}else{egui::Color32::WHITE};
        egui::Frame::new().fill(fill).corner_radius(14).inner_margin(egui::Margin::same(16)).show(ui,|ui|{
            ui.set_width(ui.available_width());content(ui);
        });
    }
    fn action(ui:&mut egui::Ui,label:&str,primary:bool,enabled:bool)->bool{
        let b=if primary{egui::Button::new(RichText::new(label).strong().color(DARK)).fill(ACCENT)}else{egui::Button::new(label)};
        let width=ui.available_width().max(1.);
        ui.add_enabled(enabled,b.min_size(egui::vec2(width,38.))).clicked()
    }
    fn caption(ui:&mut egui::Ui,s:&str){ui.label(RichText::new(s).small().weak());}
    fn heading(ui:&mut egui::Ui,s:&str){ui.label(RichText::new(s).size(19.).strong());}
    fn set_theme(ctx:&egui::Context,light:bool){
        let mut v=if light{egui::Visuals::light()}else{egui::Visuals::dark()};
        v.panel_fill=if light{egui::Color32::from_rgb(238,242,242)}else{DARK};
        v.selection.bg_fill=egui::Color32::from_rgb(38,111,100);
        if !light{v.widgets.inactive.bg_fill=egui::Color32::from_rgb(43,53,64);v.widgets.hovered.bg_fill=egui::Color32::from_rgb(56,69,81);}
        ctx.set_visuals(v);
        ctx.style_mut(|s|{s.spacing.item_spacing=egui::vec2(9.,9.);s.spacing.button_padding=egui::vec2(12.,7.);});
    }
    #[derive(Default)]
    struct App{
        input:String,invite:String,stun:String,title:String,status:String,ip:String,peers:String,
        host:bool,join:bool,settings:bool,light:bool,stun_on:bool,feedback:String,feedback_error:bool,accepting:bool,
        copied:bool,tx:Option<mpsc::Sender<Cmd>>,rx:Option<mpsc::Receiver<Event>>,worker:Option<std::thread::JoinHandle<()>>
    }
    impl App{
        fn start(&mut self,host:bool){
            self.feedback.clear();self.feedback_error=false;
            if !elevated(){self.feedback="Запустите Start.cmd от администратора".into();self.feedback_error=true;return;}
            let code=if host{String::new()}else{self.input.trim().to_owned()};
            if !host{
                match Invitation::parse(&code){Ok(i) if i.is_host()=>{},_=>{self.feedback="Вставьте действующее приглашение создателя сети (BPM1).".into();self.feedback_error=true;return;}}
            }
            let stun=if self.stun_on{self.stun.trim().to_owned()}else{String::new()};
            if self.stun_on&&stun.is_empty(){self.feedback="Укажите адрес STUN или отключите эту настройку.".into();self.feedback_error=true;return;}
            let (cmd_tx,cmd_rx)=mpsc::channel();let (event_tx,event_rx)=mpsc::channel();
            self.tx=Some(cmd_tx);self.rx=Some(event_rx);self.host=host;self.invite.clear();self.input.clear();self.status="Подготовка сети…".into();self.copied=false;self.accepting=false;self.settings=false;
            self.worker=Some(std::thread::spawn(move||{let e=worker(code,stun,cmd_rx,event_tx.clone());if let Err(e)=e{let _=event_tx.send(Event::Error(e.to_string()));}}));
        }
        fn stop(&mut self){if let Some(tx)=self.tx.take(){let _=tx.send(Cmd::Stop);}self.rx=None;self.invite.clear();self.peers.clear();self.ip.clear();self.title.clear();self.status="Отключено".into();self.feedback.clear();self.input.clear();self.copied=false;self.accepting=false;}
        fn feedback(&self,ui:&mut egui::Ui){
            if !self.feedback.is_empty(){let color=if self.feedback_error{ui.visuals().error_fg_color}else{accent(ui)};ui.label(RichText::new(&self.feedback).color(color));}
        }
        fn settings_ui(&mut self,ui:&mut egui::Ui){
            panel(ui,|ui|{
                heading(ui,"Настройки");
                ui.checkbox(&mut self.light,"Светлая тема");
                ui.add_space(4.);
                ui.label(RichText::new("Подключение через интернет").strong());
                ui.add_enabled_ui(self.worker.is_none(),|ui|{
                    if ui.checkbox(&mut self.stun_on,"Определять внешний адрес (STUN)").changed()&&self.stun_on&&self.stun.is_empty(){self.stun="stun.l.google.com:19302".into();}
                    if self.stun_on{
                        ui.add(egui::TextEdit::singleline(&mut self.stun).hint_text("host:port").desired_width(f32::INFINITY));
                        caption(ui,"Служба узнаёт внешний адрес. VPN-трафик через неё не передаётся.");
                    }else{caption(ui,"Внешние службы отключены. Доступность адресов зависит от сети.");}
                });
                if self.worker.is_some(){caption(ui,"Сетевые параметры доступны после отключения.");}
                ui.separator();caption(ui,"Black Pearl 0.8.0 · IPv4 / прямой UDP · без ретрансляторов");
            });
        }
        fn setup_ui(&mut self,ui:&mut egui::Ui){
            panel(ui,|ui|{
                heading(ui,"С чего начнём?");
                caption(ui,"Создайте приватную сеть для друзей или войдите по приглашению.");
                ui.add_space(5.);
                if action(ui,"Создать сеть",true,true){self.start(true);}
                if action(ui,if self.join{"Скрыть приглашение"}else{"Присоединиться к сети"},false,true){self.join=!self.join;self.feedback.clear();}
                if self.join{
                    ui.add_space(5.);ui.label(RichText::new("Приглашение от создателя").strong());
                    ui.add(egui::TextEdit::multiline(&mut self.input).hint_text("Вставьте код BPM1…").desired_rows(3).desired_width(f32::INFINITY));
                    caption(ui,"Ctrl+V — вставить код, полученный от друга.");
                    if action(ui,"Принять приглашение",true,!self.input.trim().is_empty()){self.start(false);}
                }
                self.feedback(ui);
            });
            ui.add_space(5.);
            caption(ui,if self.stun_on{"Внешний адрес: STUN включён. Изменить можно в настройках."}else{"Для подключения через интернет может потребоваться STUN. Откройте настройки."});
        }
        fn active_ui(&mut self,ui:&mut egui::Ui,ctx:&egui::Context){
            let connected=self.ip.parse::<Ipv4Addr>().is_ok();
            let total=self.peers.lines().filter(|s|!s.is_empty()).count();
            let direct=self.peers.lines().filter(|s|s.contains("Прямой UDP")).count();
            panel(ui,|ui|{
                ui.horizontal_wrapped(|ui|{
                    let color=if connected{accent(ui)}else{ui.visuals().warn_fg_color};
                    ui.label(RichText::new(if connected{"●  Сеть активна"}else{"●  Подключение"}).color(color).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{caption(ui,if self.host{"Создатель"}else{"Участник"});});
                });
                heading(ui,if self.title.is_empty(){"Подготовка сети"}else{&self.title});
                caption(ui,"Ваш виртуальный IP");
                ui.horizontal(|ui|{
                    ui.label(RichText::new(if connected{&self.ip}else{"—"}).size(27.).monospace().strong());
                    if connected&&ui.small_button("Копировать").clicked(){ctx.copy_text(self.ip.clone());self.feedback="IP скопирован".into();self.feedback_error=false;}
                });
                ui.label(RichText::new(format!("Прямые соединения: {direct} из {total}")).color(accent(ui)));
            });
            ui.add_space(6.);
            panel(ui,|ui|{
                heading(ui,if self.host{"Добавить участника"}else{"Завершить подключение"});
                if self.host{
                    ui.label(RichText::new("1. Отправьте приглашение").strong());
                    caption(ui,"Другу нужно открыть «Присоединиться к сети».");
                    if action(ui,if self.copied{"Приглашение скопировано"}else{"Скопировать приглашение"},true,!self.invite.is_empty()){ctx.copy_text(self.invite.clone());self.copied=true;}
                    ui.add_space(5.);
                    ui.label(RichText::new("2. Примите ответ друга").strong());
                    caption(ui,"Друг скопирует ответное приглашение и пришлёт вам.");
                    ui.add_enabled_ui(!self.accepting,|ui|{
                        ui.add(egui::TextEdit::multiline(&mut self.input).hint_text("Ответное приглашение BPM1…").desired_rows(3).desired_width(f32::INFINITY));
                    });
                    if action(ui,if self.accepting{"Принимаем…"}else{"Добавить участника"},false,!self.accepting&&!self.input.trim().is_empty()){
                        if let Some(tx)=&self.tx{if tx.send(Cmd::Accept(self.input.trim().to_owned())).is_ok(){self.accepting=true;self.feedback.clear();}}
                    }
                }else{
                    ui.label(RichText::new("1. Отправьте ответ создателю").strong());
                    if action(ui,if self.copied{"Ответ скопирован"}else{"Скопировать ответ"},true,!self.invite.is_empty()){ctx.copy_text(self.invite.clone());self.copied=true;}
                    ui.label(RichText::new(if connected{"2. Подключение принято"}else{"2. Ожидаем, пока создатель примет ответ"}).strong());
                    caption(ui,if connected{"Другие участники появятся автоматически."}else{"Оставьте приложение открытым. Не нужно обмениваться приглашениями с остальными участниками."});
                }
                self.feedback(ui);
            });
            ui.add_space(6.);
            panel(ui,|ui|{
                heading(ui,"Участники");
                if total==0{caption(ui,"Пока никого нет. Отправьте приглашение другу.");}
                for (i,line) in self.peers.lines().enumerate(){
                    if i>0{ui.separator();}
                    let (ip,state)=line.split_once(" · ").unwrap_or((line,""));
                    let ok=state=="Прямой UDP";
                    ui.horizontal(|ui|{
                        let c=if ok{accent(ui)}else{ui.visuals().warn_fg_color};
                        ui.label(RichText::new("●").color(c));
                        ui.vertical(|ui|{ui.label(RichText::new(ip).monospace().strong());caption(ui,if ok{"Прямое соединение"}else{"Устанавливаем соединение…"});});
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{if ui.small_button("Копировать IP").clicked(){ctx.copy_text(ip.to_owned());}});
                    });
                }
            });
            ui.add_space(6.);
            if action(ui,"Отключиться",false,true){self.stop();}
            if !self.status.is_empty(){caption(ui,&self.status);}
        }
    }
    impl Drop for App{fn drop(&mut self){self.stop();if let Some(w)=self.worker.take(){let _=w.join();}}}
    impl eframe::App for App{
        fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
            if let Some(rx)=&self.rx{while let Ok(e)=rx.try_recv(){match e{
                Event::Ready(code,title,note)=>{self.invite=code;self.title=title;self.status=note;},
                Event::Status(ip,peers)=>{self.ip=ip;self.peers=peers;},
                Event::Accepted(ip)=>{self.input.clear();self.accepting=false;self.feedback=format!("Участник добавлен · 10.77.77.{ip}");self.feedback_error=false;},
                Event::Rejected(e)=>{self.accepting=false;self.feedback=format!("Не удалось принять ответ: {e}");self.feedback_error=true;},
                Event::Error(e)=>{self.feedback=e;self.feedback_error=true;},
            }}}
            if self.worker.as_ref().is_some_and(|w|w.is_finished()){
                if let Some(w)=self.worker.take(){let _=w.join();}
                self.tx=None;self.rx=None;self.invite.clear();self.ip.clear();self.peers.clear();self.title.clear();self.accepting=false;
            }
            if self.worker.is_some(){ctx.request_repaint_after(Duration::from_millis(150));}
            let light=self.light;
            egui::CentralPanel::default().show(ctx,|ui|{
                ui.add_space(4.);
                ui.horizontal(|ui|{
                    ui.vertical(|ui|{
                        ui.label(RichText::new("Чёрная жемчужина").size(24.).strong());
                        ui.label(RichText::new("DIRECT MESH").size(10.).color(accent(ui)));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{if ui.button(if self.settings{"Закрыть"}else{"Настройки"}).clicked(){self.settings=!self.settings;}});
                });
                ui.add_space(8.);
                egui::ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
                    if self.settings{self.settings_ui(ui);ui.add_space(8.);}
                    if self.tx.is_some(){self.active_ui(ui,ctx);}
                    else if self.worker.is_some(){panel(ui,|ui|{ui.spinner();ui.label("Отключаем сеть…");});}
                    else{self.setup_ui(ui);}
                });
            });
            if self.light!=light{set_theme(ctx,self.light);}
        }
    }
    pub fn main()->eframe::Result<()>{
        if std::env::args().any(|a|a=="--smoke"){
            let result=adapter(Ipv4Addr::new(10,77,77,7)).and_then(|s|{
                let a=s.get_adapter();
                let ips=a.get_addresses().map_err(|e|anyhow!("Read addresses: {e}"))?;
                let index=a.get_adapter_index().map_err(|e|anyhow!("Interface index: {e}"))?;
                let mtu=ipv4_interface(index)?.NlMtu as usize;
                let link_mtu=a.get_mtu().ok();
                let gateways=a.get_gateways().map_err(|e|anyhow!("Read gateways: {e}"))?;
                if !ips.contains(&IpAddr::V4(Ipv4Addr::new(10,77,77,7)))||mtu!=MTU||gateways.iter().any(|g|g.is_ipv4()&&!g.is_unspecified()){return Err(anyhow!("Unexpected adapter config: IPs={ips:?}, MTU={mtu}, gateways={gateways:?}"));}
                Ok(format!("WinTun OK: IPs={ips:?}, IPv4 MTU={mtu}, link MTU={link_mtu:?}, gateways={gateways:?}"))
            });
            let (code,report)=match result{Ok(v)=>(0,v),Err(e)=>(1,format!("WinTun error: {e:#}"))};
            let path=std::env::current_exe().ok().and_then(|p|p.parent().map(|d|d.join("wintun-smoke.log"))).unwrap_or_else(||std::path::PathBuf::from("wintun-smoke.log"));
            if std::fs::write(path,report).is_err(){std::process::exit(2);}
            std::process::exit(code);
        }
        eframe::run_native("Чёрная жемчужина",eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([550.,730.]).with_min_inner_size([400.,480.]),..Default::default()},Box::new(|cc|{set_theme(&cc.egui_ctx,false);Ok(Box::new(App::default()))}))
    }
}
#[cfg(windows)]
fn main()->eframe::Result<()>{win::main()}
