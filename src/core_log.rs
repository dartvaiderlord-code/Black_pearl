use std::{io::{Read,BufRead,BufReader},process::Child,sync::{Arc,Mutex},collections::VecDeque,net::{UdpSocket,Ipv4Addr}};
#[derive(Clone,Default)]
pub(crate) struct CoreLog{lines:Arc<Mutex<VecDeque<String>>>}
fn sanitize(s:&str,secret:&str)->Option<String>{
    let l=s.to_ascii_lowercase();
    if l.contains("network_secret") || l.contains("network secret") || l.contains("bp1:") || l.contains("network_identity") || l.contains("secret_digest") || l.contains("config:") || l.contains("config ="){return None;}
    Some(if secret.is_empty(){s.to_owned()}else{s.replace(secret,"[redacted]")})
}
impl CoreLog{
    pub(crate) fn capture(child:&mut Child,secret:String)->Self{
        let this=Self::default();
        if let Some(out)=child.stdout.take(){this.read(out,secret.clone());}
        if let Some(err)=child.stderr.take(){this.read(err,secret);}
        this
    }
    fn read(&self,stream:impl Read+Send+'static,secret:String){
        let lines=self.lines.clone();
        std::thread::spawn(move||{
            let mut reader=BufReader::new(stream);
            let mut b=Vec::new();
            loop{
                b.clear();
                match reader.read_until(b'\n',&mut b){
                    Ok(0)|Err(_)=>break,
                    Ok(_)=>{
                        let text=String::from_utf8_lossy(&b);
                        if let Some(line)=sanitize(text.trim(),&secret){
                            let line:String=line.chars().take(2000).collect();
                            if let Ok(mut q)=lines.lock(){if q.len()>=32{q.pop_front();}q.push_back(line);}
                        }
                    }
                }
            }
        });
    }
    pub(crate) fn tail(&self)->String{self.lines.lock().map(|q|q.iter().cloned().collect::<Vec<_>>().join("\n")).unwrap_or_default()}
}
#[cfg(windows)]
pub(crate) fn is_elevated()->bool{
    #[link(name="shell32")] extern "system" {fn IsUserAnAdmin()->i32;}
    unsafe{IsUserAnAdmin()!=0}
}
#[cfg(not(windows))]
pub(crate) fn is_elevated()->bool{true}
pub(crate) fn local_ipv4()->Option<Ipv4Addr>{
    let s=UdpSocket::bind("0.0.0.0:0").ok()?;
    // UDP connect selects a local route but does not send any datagram.
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip(){std::net::IpAddr::V4(ip) if ip.is_private()&&!ip.is_loopback()=>Some(ip),_=>None}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn secrets_filtered(){
        assert_eq!(sanitize("network_secret=abcdef","abcdef"),None);
        assert_eq!(sanitize("failure abcdef","abcdef"),Some("failure [redacted]".into()));
        assert_eq!(sanitize("port already in use","abcdef"),Some("port already in use".into()));
    }
}
