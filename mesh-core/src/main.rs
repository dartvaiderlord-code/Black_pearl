//! Diagnostic console, not a system VPN.
use anyhow::{anyhow,Result};
use black_pearl_mesh::{Invitation,Mesh};
use std::{io::{self,BufRead},sync::mpsc,time::Duration};
fn main()->Result<()>{
    let args:Vec<String>=std::env::args().skip(1).collect();
    if args.is_empty(){println!("Usage: black-pearl-mesh host [STUN IP:port] | client <host invitation file> [STUN IP:port]");return Ok(());}
    let bind="[::]:0".parse()?;
    let (mut mesh,stun)=match args[0].as_str(){
        "host"=>(Mesh::host(bind)?,args.get(1)),
        "client"=>{let path=args.get(1).ok_or_else(||anyhow!("Host invitation file required"))?;
            let invite=Invitation::parse(&std::fs::read_to_string(path)?)?;
            (Mesh::client(bind,&invite)?,args.get(2))},
        _=>return Err(anyhow!("Unknown mode")),
    };
    if let Some(s)=stun{
        match mesh.gather_stun(s.parse()?){Ok(a)=>println!("STUN: {a}"),Err(e)=>eprintln!("STUN: {e}; using local addresses")}
    }
    println!("Invitation (send only to intended peer):\n{}",mesh.invitation().encode()?);
    println!("Commands: save <file>, accept <file> (host only), status, send <last IPv4 octet> <text>, quit");
    let (tx,rx)=mpsc::channel();
    std::thread::spawn(move||{for line in io::stdin().lock().lines(){match line{Ok(v)=>if tx.send(v).is_err(){break;},Err(_)=>break}}});
    loop{
        for d in mesh.poll()?{println!("10.77.77.{}: {}",d.from,String::from_utf8_lossy(&d.payload));}
        match rx.recv_timeout(Duration::from_millis(20)){
            Ok(line)=>{
                let mut words=line.trim().splitn(2,' ');
                let cmd=words.next().unwrap_or("");let arg=words.next().unwrap_or("").trim();
                let result:Result<()>=match cmd{
                    "quit"=>break,
                    "save"=>std::fs::write(arg,mesh.invitation().encode()?).map_err(Into::into),
                    "accept"=>(||{let i=Invitation::parse(&std::fs::read_to_string(arg)?)?;let ip=mesh.accept(&i)?;println!("Accepted 10.77.77.{ip}");Ok(())})(),
                    "status"=>{println!("IP: {:?}, peers: {:?}",mesh.ip(),mesh.peers());Ok(())},
                    "send"=>(||{let (ip,text)=arg.split_once(' ').ok_or_else(||anyhow!("send <octet> <text>"))?;mesh.send(ip.parse()?,text.as_bytes())})(),
                    _=>Err(anyhow!("Unknown command")),
                };
                if let Err(e)=result{eprintln!("{e}");}
            }
            Err(mpsc::RecvTimeoutError::Timeout)=>{},
            Err(mpsc::RecvTimeoutError::Disconnected)=>break,
        }
    }
    Ok(())
}
