use std::{io::{Read,Write},net::{Ipv4Addr,SocketAddr,TcpListener,TcpStream},sync::atomic::{AtomicBool,Ordering},time::{Duration,Instant}};
use rand::{rngs::OsRng,RngCore};
const PORT:u16=45991;
const SIZE:usize=8*1024*1024;
const MAGIC:&[u8;8]=b"BPSPEED1";
fn check(cancel:&AtomicBool,until:Instant)->Result<(),String>{if cancel.load(Ordering::Relaxed){Err("отменено".into())}else if Instant::now()>=until{Err("таймаут".into())}else{Ok(())}}
fn settings(s:&TcpStream)->Result<(),String>{s.set_read_timeout(Some(Duration::from_millis(500))).map_err(|e|e.to_string())?;s.set_write_timeout(Some(Duration::from_millis(500))).map_err(|e|e.to_string())?;Ok(())}
fn retry(e:&std::io::Error)->bool{matches!(e.kind(),std::io::ErrorKind::WouldBlock|std::io::ErrorKind::TimedOut|std::io::ErrorKind::Interrupted)}
fn read(s:&mut TcpStream,mut b:&mut[u8],c:&AtomicBool,t:Instant)->Result<(),String>{while !b.is_empty(){check(c,t)?;match s.read(b){Ok(0)=>return Err("соединение закрыто".into()),Ok(n)=>{b=&mut b[n..];},Err(e) if retry(&e)=>{},Err(e)=>return Err(e.to_string())}}Ok(())}
fn write(s:&mut TcpStream,mut b:&[u8],c:&AtomicBool,t:Instant)->Result<(),String>{while !b.is_empty(){check(c,t)?;match s.write(b){Ok(0)=>return Err("соединение закрыто".into()),Ok(n)=>b=&b[n..],Err(e) if retry(&e)=>{},Err(e)=>return Err(e.to_string())}}Ok(())}
fn rate(elapsed:Duration)->f64{SIZE as f64*8.0/elapsed.as_secs_f64().max(0.001)/1e6}
pub fn receive(local:Ipv4Addr,peer:Ipv4Addr,c:&AtomicBool)->Result<String,String>{
    let listener=TcpListener::bind((local,PORT)).map_err(|e|e.to_string())?;
    listener.set_nonblocking(true).map_err(|e|e.to_string())?;
    let until=Instant::now()+Duration::from_secs(20);
    let mut stream=loop{check(c,until)?;match listener.accept(){Ok((s,a)) if a.ip()==std::net::IpAddr::V4(peer)=>break s,Ok(_)=>{},Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>std::thread::sleep(Duration::from_millis(50)),Err(e)=>return Err(e.to_string())}};
    drop(listener);stream.set_nonblocking(false).map_err(|e|e.to_string())?;settings(&stream)?;
    let end=Instant::now()+Duration::from_secs(30);
    let mut magic=[0;8];read(&mut stream,&mut magic,c,end)?;if &magic!=MAGIC{return Err("неверный протокол".into());}
    write(&mut stream,b"OK",c,end)?;let start=Instant::now();
    let mut buf=vec![0;65536];for _ in 0..SIZE/buf.len(){read(&mut stream,&mut buf,c,end)?;}
    let mbps=rate(start.elapsed());write(&mut stream,b"DONE",c,end)?;
    Ok(format!("Приём: {mbps:.1} Мбит/с · 8 МиБ"))
}
pub fn send(local:Ipv4Addr,peer:Ipv4Addr,c:&AtomicBool)->Result<String,String>{
    check(c,Instant::now()+Duration::from_secs(1))?;
    let mut stream=TcpStream::connect_timeout(&SocketAddr::from((peer,PORT)),Duration::from_secs(3)).map_err(|e|e.to_string())?;
    if stream.local_addr().map_err(|e|e.to_string())?.ip()!=std::net::IpAddr::V4(local){return Err("маршрут не использует виртуальный IP".into());}
    settings(&stream)?;
    let mut buf=vec![0;SIZE];OsRng.fill_bytes(&mut buf);
    let end=Instant::now()+Duration::from_secs(30);write(&mut stream,MAGIC,c,end)?;
    let mut ack=[0;2];read(&mut stream,&mut ack,c,end)?;if &ack!=b"OK"{return Err("получатель не готов".into());}
    let start=Instant::now();write(&mut stream,&buf,c,end)?;
    let mut done=[0;4];read(&mut stream,&mut done,c,end)?;if &done!=b"DONE"{return Err("нет подтверждения".into());}
    Ok(format!("Отправка: {:.1} Мбит/с · 8 МиБ",rate(start.elapsed())))
}
#[cfg(test)]mod tests{use super::*;#[test]fn rate_math(){assert!((rate(Duration::from_secs(1))-67.108864).abs()<0.001);}}
