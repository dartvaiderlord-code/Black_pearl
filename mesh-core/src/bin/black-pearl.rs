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
    enum Event{Ready(String,String,String),Status(String,String),Error(String)}
    fn worker(code:String,stun:String,rx:mpsc::Receiver<Cmd>,tx:mpsc::Sender<Event>)->Result<()>{
        let (mut mesh,note)=create_session(&code,&stun)?;
        let _=tx.send(Event::Ready(mesh.invitation().encode()?,mesh.invitation().title(),note));
        let mut tun=None;
        let mut last=std::time::Instant::now()-Duration::from_secs(2);
        loop{
            for _ in 0..16{match rx.try_recv(){
                Ok(Cmd::Stop)|Err(mpsc::TryRecvError::Disconnected)=>return Ok(()),
                Ok(Cmd::Accept(code))=>{match Invitation::parse(&code).and_then(|i|mesh.accept(&i)){Ok(_)=>{},Err(e)=>{let _=tx.send(Event::Error(e.to_string()));}}},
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
    #[derive(Default)]
    struct App{input:String,invite:String,stun:String,title:String,status:String,ip:String,peers:String,host:bool,tx:Option<mpsc::Sender<Cmd>>,rx:Option<mpsc::Receiver<Event>>,worker:Option<std::thread::JoinHandle<()>>}
    impl App{
        fn start(&mut self,host:bool){
            if !elevated(){self.status="Запустите Start.cmd от администратора".into();return;}
            let code=if host{String::new()}else{self.input.trim().to_owned()};
            if !host&&code.is_empty(){self.status="Вставьте приглашение хоста".into();return;}
            let stun=self.stun.trim().to_owned();
            let (cmd_tx,cmd_rx)=mpsc::channel();let (event_tx,event_rx)=mpsc::channel();
            self.tx=Some(cmd_tx);self.rx=Some(event_rx);self.host=host;self.invite.clear();self.input.clear();self.status="Запуск сетевого ядра…".into();
            self.worker=Some(std::thread::spawn(move||{let e=worker(code,stun,cmd_rx,event_tx.clone());if let Err(e)=e{let _=event_tx.send(Event::Error(e.to_string()));}}));
        }
        fn stop(&mut self){if let Some(tx)=self.tx.take(){let _=tx.send(Cmd::Stop);}self.rx=None;self.invite.clear();self.peers.clear();self.ip.clear();self.title.clear();self.status="Отключено".into();}
    }
    impl Drop for App{fn drop(&mut self){self.stop();if let Some(w)=self.worker.take(){let _=w.join();}}}
    impl eframe::App for App{
        fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
            if let Some(rx)=&self.rx{while let Ok(e)=rx.try_recv(){match e{
                Event::Ready(code,title,note)=>{self.invite=code;self.title=title;self.status=note;},
                Event::Status(ip,peers)=>{self.ip=ip;self.peers=peers;},
                Event::Error(e)=>self.status=e,
            }}}
            if self.worker.as_ref().is_some_and(|w|w.is_finished()){if let Some(w)=self.worker.take(){let _=w.join();}self.tx=None;self.rx=None;self.invite.clear();self.ip.clear();self.peers.clear();}
            ctx.request_repaint_after(Duration::from_millis(100));
            egui::CentralPanel::default().show(ctx,|ui|egui::ScrollArea::vertical().show(ui,|ui|{
                ui.heading("Чёрная жемчужина");ui.label(RichText::new("0.7.1 · DIRECT MESH").color(egui::Color32::from_rgb(132,215,191)));ui.separator();
                ui.heading(if self.title.is_empty(){"Сеть не выбрана"}else{&self.title});ui.label(&self.status);
                ui.label(RichText::new(if self.ip.is_empty(){"—"}else{&self.ip}).size(25.0).monospace());
                if self.tx.is_none()&&self.worker.is_none(){
                    ui.label("STUN (необязательно, host:port)");ui.text_edit_singleline(&mut self.stun);
                    ui.label("Для связи через интернет можно указать stun.l.google.com:19302. Без STUN — только известные адреса.");
                    if ui.button("Создать сеть").clicked(){self.start(true);}
                    ui.label("Приглашение хоста");ui.add(egui::TextEdit::multiline(&mut self.input).desired_rows(3).desired_width(f32::INFINITY));
                    if ui.button("Присоединиться").clicked(){self.start(false);}
                }else if self.tx.is_some(){
                    if !self.invite.is_empty(){
                        ui.label(if self.host{"Отправьте приглашение клиенту"}else{"Отправьте ответное приглашение хосту"});
                        if ui.button("Скопировать приглашение").clicked(){ctx.copy_text(self.invite.clone());}
                    }
                    if self.host{
                        ui.label("Ответное приглашение клиента");
                        ui.add(egui::TextEdit::multiline(&mut self.input).desired_rows(3).desired_width(f32::INFINITY));
                        if ui.button("Принять клиента").clicked(){if let Some(tx)=&self.tx{let _=tx.send(Cmd::Accept(std::mem::take(&mut self.input)));}}
                    }
                    ui.separator();ui.heading("Участники");ui.label(if self.peers.is_empty(){"Ожидаем участников"}else{&self.peers});
                    if ui.button("Отключиться").clicked(){self.stop();}
                }else{ui.label("Остановка…");}
                ui.separator();ui.small("Только прямой UDP. Хост синхронизирует клиентов. Обычный интернет не маршрутизируется через VPN.");
            }));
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
        eframe::run_native("Чёрная жемчужина",eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([560.,690.]),..Default::default()},Box::new(|cc|{cc.egui_ctx.set_visuals(egui::Visuals::dark());Ok(Box::new(App::default()))}))
    }
}
#[cfg(windows)]
fn main()->eframe::Result<()>{win::main()}
