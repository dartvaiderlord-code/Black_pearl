//! Native direct mesh transport prototype. No public rendezvous or packet relay.
use anyhow::{anyhow, ensure, Result};
use chacha20poly1305::{aead::{Aead, Payload}, KeyInit, XChaCha20Poly1305, XNonce};
use rand::{rngs::OsRng,RngCore};
use serde::{Deserialize,Serialize};
use socket2::{Domain,Protocol,Socket,Type};
use std::{collections::BTreeMap,net::{IpAddr,Ipv4Addr,SocketAddr,UdpSocket},time::{Duration,Instant}};
use x25519_dalek::{PublicKey,StaticSecret};

mod stun;
pub type Id=[u8;32];
pub const HOST_IP:u8=7;
const MAX_CLIENTS:usize=8;
const MAX_CANDIDATES:usize=8;
const MAX_PACKET:usize=1400;
pub const MTU:usize=1280;
const MAX_DATA:usize=MTU;
const MAGIC:&[u8;4]=b"BPM1";
const HEADER:usize=4+32+8;
const PROBE_INTERVAL:Duration=Duration::from_millis(350);
const KEEPALIVE:Duration=Duration::from_secs(5);
const ALIVE:Duration=Duration::from_secs(20);

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Invitation {
    version:u8,
    room:[u8;16],
    host:Id,
    pub key:Id,
    pub candidates:Vec<SocketAddr>,
}
impl Invitation {
    pub fn encode(&self)->Result<String>{Ok(format!("BPM1:{}",serde_json::to_string(self)?))}
    pub fn parse(text:&str)->Result<Self>{
        ensure!(text.len()<=4096,"Invitation too long");
        let i:Self=serde_json::from_str(text.trim().strip_prefix("BPM1:").ok_or_else(||anyhow!("Expected BPM1 invitation"))?)?;
        i.validate()?; Ok(i)
    }
    fn validate(&self)->Result<()>{
        ensure!(self.version==1 && self.room!=[0;16] && self.key!=[0;32] && self.host!=[0;32],"Invalid invitation identity");
        ensure!(!self.candidates.is_empty() && self.candidates.len()<=MAX_CANDIDATES && self.candidates.iter().all(|a|valid_addr(*a)),"Invalid candidates");
        Ok(())
    }
    pub fn is_host(&self)->bool{self.key==self.host}
    pub fn title(&self)->String{
        const NAMES:&[&str]=&["Остров сокровищ","Остров свободы","Трактир Джека","Трюм с ромом","Пиратский драккар","Бухта черепов","Чёрные паруса","Тортуга","Каюта капитана","Золотой якорь","Семь морей","Корабль-призрак","Логово кракена","Остров штормов"];
        format!("{} · {:02X}{:02X}",NAMES[self.room[0] as usize%NAMES.len()],self.room[1],self.room[2])
    }
}
fn valid_addr(a:SocketAddr)->bool {
    a.port()!=0 && !a.ip().is_unspecified() && !a.ip().is_multicast() &&
    a.ip()!=IpAddr::V4(Ipv4Addr::BROADCAST) &&
    !matches!(a,SocketAddr::V6(v) if v.scope_id()!=0 || v.ip().segments()[0]&0xffc0==0xfe80)
}
fn normalize(a:SocketAddr)->SocketAddr{
    match a {SocketAddr::V6(v)=>v.ip().to_ipv4_mapped().map(|ip|SocketAddr::new(ip.into(),v.port())).unwrap_or(a),_=>a}
}
fn random<const N:usize>()->[u8;N]{let mut b=[0;N];OsRng.fill_bytes(&mut b);b}
fn bind(addr:SocketAddr)->Result<(UdpSocket,bool)>{
    if addr.is_ipv6(){
        let s=Socket::new(Domain::IPV6,Type::DGRAM,Some(Protocol::UDP))?;
        s.set_only_v6(false)?;s.bind(&addr.into())?;Ok((s.into(),true))
    }else{Ok((UdpSocket::bind(addr)?,false))}
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
enum Message {
    Probe([u8;16]),
    Ack([u8;16]),
    Assign(u8),
    Introduce{key:Id,ip:u8,candidates:Vec<SocketAddr>},
    #[serde(skip)]
    Data(Vec<u8>),
}
struct Peer {
    tx:[u8;32],rx:[u8;32],
    candidates:Vec<SocketAddr>,ip:u8,
    high:u64,window:u128,challenge:[u8;16],
    endpoint:Option<SocketAddr>,confirmed:Option<Instant>,
    next:Instant,
}
impl Peer {
    fn live(&self,now:Instant)->bool{self.confirmed.is_some_and(|t|now.saturating_duration_since(t)<ALIVE)}
}
#[derive(Debug,PartialEq,Eq)]
pub struct Datagram {pub from:u8,pub payload:Vec<u8>}
#[derive(Debug)]
pub struct PeerStatus {pub ip:u8,pub direct:bool,pub endpoint:Option<SocketAddr>}
pub struct Mesh{
    socket:UdpSocket,dual:bool,
    secret:StaticSecret,invite:Invitation,
    peers:BTreeMap<Id,Peer>,seq:u64,
    assigned:Option<u8>,next_sync:Instant,stun_servers:Vec<SocketAddr>,next_stun:Instant,
}
impl Mesh {
    pub fn host(bind_addr:SocketAddr)->Result<Self>{
        let mut m=Self::new(bind_addr,None)?;
        m.assigned=Some(HOST_IP);Ok(m)
    }
    pub fn client(bind_addr:SocketAddr,host:&Invitation)->Result<Self>{
        host.validate()?;ensure!(host.is_host(),"Use the host invitation");
        let mut m=Self::new(bind_addr,Some(host))?;
        m.add_peer(host.key,HOST_IP,&host.candidates)?;Ok(m)
    }
    fn new(bind_addr:SocketAddr,host:Option<&Invitation>)->Result<Self>{
        let (socket,dual)=bind(bind_addr).or_else(|e|if bind_addr.is_ipv6()&&bind_addr.ip().is_unspecified(){
            bind(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(),bind_addr.port()))
        }else{Err(e)})?;
        let secret=StaticSecret::random_from_rng(OsRng);
        let key=PublicKey::from(&secret).to_bytes();
        let local=socket.local_addr()?;
        let mut candidates=Vec::new();
        if !local.ip().is_unspecified(){candidates.push(normalize(local));}
        else {
            for iface in if_addrs::get_if_addrs()?{
                let a=SocketAddr::new(iface.ip(),local.port());
                if !a.ip().is_loopback() && !matches!(a.ip(),IpAddr::V4(v) if v.octets()[..3]==[10,77,77]) && valid_addr(a) && (dual||a.is_ipv4()) && !candidates.contains(&a){candidates.push(a);}
            }
        }
        candidates.sort_by_key(|a|if a.is_ipv6(){0}else{1});
        candidates.truncate(MAX_CANDIDATES);
        ensure!(!candidates.is_empty(),"No local candidate");
        socket.set_nonblocking(true)?;
        let (room,host)=host.map(|h|(h.room,h.host)).unwrap_or_else(||(random(),key));
        Ok(Self{socket,dual,secret,invite:Invitation{version:1,room,host,key,candidates},peers:BTreeMap::new(),seq:0,assigned:None,next_sync:Instant::now(),stun_servers:Vec::new(),next_stun:Instant::now()+Duration::from_secs(12)})
    }
    pub fn invitation(&self)->&Invitation{&self.invite}
    pub fn local_addr(&self)->Result<SocketAddr>{Ok(self.socket.local_addr()?)}
    pub fn ip(&self)->Option<Ipv4Addr>{self.assigned.map(|v|Ipv4Addr::new(10,77,77,v))}
    /// Optional numeric STUN endpoint; same socket as subsequent probes and traffic.
    /// Call before exchanging invitations. Does not run concurrently with the receive loop.
    pub fn gather_stun(&mut self,server:SocketAddr)->Result<SocketAddr>{
        ensure!(self.peers.is_empty() || (!self.invite.is_host() && self.seq==0),"STUN only before starting transport");
        ensure!(valid_addr(server) && (self.dual||server.is_ipv4()),"Unsupported STUN endpoint");
        let addr=stun::binding(&self.socket,self.wire_addr(server))?;
        if valid_addr(addr) && !self.invite.candidates.contains(&addr){
            self.invite.candidates.insert(0,addr);self.invite.candidates.truncate(MAX_CANDIDATES);
        }
        if !self.stun_servers.contains(&server)&&self.stun_servers.len()<4{self.stun_servers.push(server);}
        Ok(addr)
    }
    pub fn accept(&mut self,answer:&Invitation)->Result<u8>{
        answer.validate()?;
        ensure!(self.invite.is_host() && !answer.is_host() && answer.room==self.invite.room && answer.host==self.invite.key,"Not a response for this host");
        if let Some(p)=self.peers.get(&answer.key){let ip=p.ip;self.add_peer(answer.key,ip,&answer.candidates)?;return Ok(ip);}
        ensure!(self.peers.len()<MAX_CLIENTS,"Mesh full");
        let ip=(1..=254).find(|v|*v!=HOST_IP && !self.peers.values().any(|p|p.ip==*v)).ok_or_else(||anyhow!("No free IP"))?;
        self.add_peer(answer.key,ip,&answer.candidates)?;Ok(ip)
    }
    fn add_peer(&mut self,key:Id,ip:u8,candidates:&[SocketAddr])->Result<()>{
        ensure!(key!=self.invite.key && key!=[0;32] && (1..=254).contains(&ip),"Invalid peer");
        ensure!(!candidates.is_empty() && candidates.len()<=MAX_CANDIDATES && candidates.iter().all(|a|valid_addr(*a)),"Invalid candidates");
        if let Some(p)=self.peers.get_mut(&key){
            ensure!(p.ip==ip,"Peer IP changed");
            for a in candidates{if !p.candidates.contains(a)&&p.candidates.len()<MAX_CANDIDATES{p.candidates.push(*a);}}
            return Ok(());
        }
        ensure!(self.peers.len()<=MAX_CLIENTS && !self.peers.values().any(|p|p.ip==ip),"Too many peers or duplicate virtual IP");
        let shared=self.secret.diffie_hellman(&PublicKey::from(key));
        ensure!(shared.was_contributory(),"Invalid X25519 public key");
        let derive=|from:Id,to:Id|{
            let mut material=Vec::with_capacity(112);
            material.extend_from_slice(shared.as_bytes());
            material.extend_from_slice(&self.invite.room);
            material.extend_from_slice(&from);
            material.extend_from_slice(&to);
            blake3::derive_key("Black Pearl BPM1 directional AEAD 2026",&material)
        };
        self.peers.insert(key,Peer{tx:derive(self.invite.key,key),rx:derive(key,self.invite.key),candidates:candidates.to_vec(),ip,high:0,window:0,challenge:random(),endpoint:None,confirmed:None,next:Instant::now()});
        Ok(())
    }
    fn wire_addr(&self,a:SocketAddr)->SocketAddr{
        match a{SocketAddr::V4(v) if self.dual=>SocketAddr::new(v.ip().to_ipv6_mapped().into(),v.port()),_=>a}
    }
    fn seal(&mut self,key:Id,msg:&Message)->Result<Vec<u8>>{
        let p=self.peers.get(&key).ok_or_else(||anyhow!("Unknown peer"))?;
        self.seq=self.seq.checked_add(1).ok_or_else(||anyhow!("Sequence exhausted"))?;
        let mut header=Vec::with_capacity(HEADER);
        header.extend_from_slice(MAGIC);header.extend_from_slice(&self.invite.key);header.extend_from_slice(&self.seq.to_be_bytes());
        let payload=match msg{
            Message::Data(data)=>{ensure!(data.len()<=MAX_DATA,"MTU exceeded");let mut v=Vec::with_capacity(data.len()+1);v.push(1);v.extend_from_slice(data);v},
            _=>{let mut v=vec![0];v.extend_from_slice(&serde_json::to_vec(msg)?);v}
        };
        ensure!(HEADER+payload.len()+16<=MAX_PACKET,"Packet too large");
        let mut nonce=[0u8;24];nonce[16..].copy_from_slice(&self.seq.to_be_bytes());
        let cipher=XChaCha20Poly1305::new((&p.tx).into());
        let encrypted=cipher.encrypt(XNonce::from_slice(&nonce),Payload{msg:&payload,aad:&header}).map_err(|_|anyhow!("Encryption failed"))?;
        header.extend_from_slice(&encrypted);Ok(header)
    }
    fn emit(&mut self,key:Id,msg:&Message,targets:&[SocketAddr])->Result<()>{
        let packet=self.seal(key,msg)?;
        for a in targets{
            if self.dual||a.is_ipv4(){let _=self.socket.send_to(&packet,self.wire_addr(*a));}
        }
        Ok(())
    }
    fn open(&mut self,packet:&[u8])->Option<(Id,Message)>{
        if packet.len()<HEADER+16 || packet.len()>MAX_PACKET || &packet[..4]!=MAGIC{return None;}
        let key:Id=packet[4..36].try_into().ok()?;
        let seq=u64::from_be_bytes(packet[36..44].try_into().ok()?);
        let p=self.peers.get_mut(&key)?;
        if seq==0 || (seq<=p.high && (p.high-seq>=128 || p.window&(1u128<<(p.high-seq))!=0)){return None;}
        let mut nonce=[0;24];nonce[16..].copy_from_slice(&seq.to_be_bytes());
        let plain=XChaCha20Poly1305::new((&p.rx).into()).decrypt(XNonce::from_slice(&nonce),Payload{msg:&packet[HEADER..],aad:&packet[..HEADER]}).ok()?;
        let msg=match plain.first()?{0=>serde_json::from_slice(&plain[1..]).ok()?,1 if plain.len()<=MAX_DATA+1=>Message::Data(plain[1..].to_vec()),_=>return None};
        if seq>p.high{let gap=seq-p.high;p.window=if gap>=128{1}else{(p.window<<gap)|1};p.high=seq;}else{p.window|=1u128<<(p.high-seq);}
        Some((key,msg))
    }
    /// Poll one bounded batch and schedule simultaneous probes, keepalives and host introductions.
    /// Call at least every 50 ms while connected.
    pub fn poll(&mut self)->Result<Vec<Datagram>>{
        let now=Instant::now();
        if now>=self.next_stun{
            self.next_stun=now+Duration::from_secs(12);
            for a in &self.stun_servers{let mut msg=[0u8;20];msg[..2].copy_from_slice(&0x0011u16.to_be_bytes());msg[4..8].copy_from_slice(&0x2112a442u32.to_be_bytes());OsRng.fill_bytes(&mut msg[8..]);let _=self.socket.send_to(&msg,self.wire_addr(*a));}
        }
        let mut data=Vec::new();let mut buf=[0u8;MAX_PACKET+1];
        for _ in 0..128{
            let (n,from)=match self.socket.recv_from(&mut buf){Ok(v)=>v,Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>break,Err(e)=>return Err(e.into())};
            let from=normalize(from);if !valid_addr(from){continue;}
            let Some((key,msg))=self.open(&buf[..n])else{continue;};
            match msg{
                Message::Probe(challenge)=>{
                    if let Some(p)=self.peers.get_mut(&key){
                        if !p.candidates.contains(&from){if p.candidates.len()>=MAX_CANDIDATES{p.candidates.pop();}p.candidates.insert(0,from);}
                    }
                    self.emit(key,&Message::Ack(challenge),&[from])?;
                }
                Message::Ack(challenge)=>{
                    let p=self.peers.get_mut(&key).unwrap();
                    if p.challenge==challenge{p.confirmed=Some(now);p.endpoint=Some(from);}
                }
                Message::Assign(ip)=>{
                    if key==self.invite.host && !self.invite.is_host() && self.peers[&key].live(now) && (1..=254).contains(&ip) && ip!=HOST_IP && self.assigned.is_none_or(|v|v==ip){self.assigned=Some(ip);}
                }
                Message::Introduce{key:other,ip,candidates}=>{
                    if key==self.invite.host && !self.invite.is_host() && self.peers[&key].live(now) && self.assigned.is_some_and(|own|own!=ip) && ip!=HOST_IP{
                        let _=self.add_peer(other,ip,&candidates);
                    }
                }
                Message::Data(payload)=>{
                    let p=&self.peers[&key];
                    if p.live(now)&&p.endpoint==Some(from)&&payload.len()<=MAX_DATA{data.push(Datagram{from:p.ip,payload});}
                }
            }
        }
        let mut probes=Vec::new();
        for (key,p) in &mut self.peers{
            if now>=p.next{
                let live=p.live(now);
                p.challenge=random();
                let targets=if live{vec![p.endpoint.unwrap()]}else{p.candidates.clone()};
                probes.push((*key,p.challenge,targets));
                p.next=now+if live{KEEPALIVE}else{PROBE_INTERVAL};
            }
        }
        for (k,c,targets) in probes{self.emit(k,&Message::Probe(c),&targets)?;}
        if self.invite.is_host() && now>=self.next_sync{
            self.next_sync=now+Duration::from_secs(1);
            let live:Vec<_>=self.peers.iter().filter(|(_,p)|p.live(now)).map(|(k,p)|{
                let mut addrs=vec![p.endpoint.unwrap()];
                for a in &p.candidates{if addrs.len()<MAX_CANDIDATES&&!addrs.contains(a){addrs.push(*a);}}
                (*k,p.ip,p.endpoint.unwrap(),addrs)
            }).collect();
            for (k,ip,endpoint,_) in &live{
                self.emit(*k,&Message::Assign(*ip),&[*endpoint])?;
                for (other,other_ip,_,candidates) in &live{
                    if other!=k{self.emit(*k,&Message::Introduce{key:*other,ip:*other_ip,candidates:candidates.clone()},&[*endpoint])?;}
                }
            }
        }
        Ok(data)
    }
    pub fn send_ip(&mut self,packet:&[u8])->Result<()>{
        let own=self.assigned.ok_or_else(||anyhow!("IPv4 not assigned"))?;
        let (src,dst)=ip_octets(packet).ok_or_else(||anyhow!("Not a supported IPv4 packet"))?;
        ensure!(src==own && dst!=own,"Unexpected virtual source/destination");
        self.send(dst,packet)
    }
    pub fn incoming_ip(&self,d:&Datagram)->bool{
        self.assigned.is_some_and(|own|ip_octets(&d.payload)==Some((d.from,own)))
    }
    pub fn peers(&self)->Vec<PeerStatus>{
        let now=Instant::now();
        self.peers.values().map(|p|PeerStatus{ip:p.ip,direct:p.live(now),endpoint:p.endpoint}).collect()
    }
    /// No relay fallback. Payload is sent directly to a confirmed peer.
    pub fn send(&mut self,ip:u8,payload:&[u8])->Result<()>{
        ensure!(self.assigned.is_some(),"Local virtual IP not assigned");
        ensure!(payload.len()<=MAX_DATA,"Payload exceeds prototype limit");
        let (key,p)=self.peers.iter().find(|(_,p)|p.ip==ip&&p.live(Instant::now())).ok_or_else(||anyhow!("No direct route"))?;
        let (key,endpoint)=(*key,p.endpoint.unwrap());
        self.emit(key,&Message::Data(payload.to_vec()),&[endpoint])
    }
}
fn ip_octets(p:&[u8])->Option<(u8,u8)>{
    if p.len()<20||p.len()>MTU||p[0]>>4!=4||usize::from(p[0]&15)*4<20||usize::from(p[0]&15)*4>p.len()||usize::from(u16::from_be_bytes([p[2],p[3]]))!=p.len(){return None;}
    if p[12..15]!=[10,77,77]||p[16..19]!=[10,77,77]||!(1..=254).contains(&p[15])||!(1..=254).contains(&p[19]){return None;}
    Some((p[15],p[19]))
}
/// Resolve only an explicitly supplied STUN address; no default external service.
pub fn create_session(host_code:&str,stun:&str)->Result<(Mesh,String)>{
    use std::net::ToSocketAddrs;
    let bind="[::]:0".parse()?;
    let mut mesh=if host_code.trim().is_empty(){Mesh::host(bind)?}else{Mesh::client(bind,&Invitation::parse(host_code)?)?};
    let mut note=String::from("STUN отключён");
    if !stun.trim().is_empty(){
        note=String::from("STUN не ответил; локальные адреса сохранены");
        if let Ok(addrs)=stun.trim().to_socket_addrs(){
            for a in addrs.take(4){if let Ok(mapped)=mesh.gather_stun(a){note=format!("STUN: {mapped}");break;}}
        }
    }
    Ok((mesh,note))
}
#[cfg(target_os="android")]
mod android;
#[cfg(test)]
mod tests {
    use super::*;
    fn bind_loopback()->SocketAddr{"127.0.0.1:0".parse().unwrap()}
    #[test]
    fn two_clients_exchange_directly_after_host_sync(){
        let mut host=Mesh::host(bind_loopback()).unwrap();
        let invite=Invitation::parse(&host.invitation().encode().unwrap()).unwrap();
        let mut a=Mesh::client(bind_loopback(),&invite).unwrap();
        let mut b=Mesh::client(bind_loopback(),&invite).unwrap();
        let ai=host.accept(&Invitation::parse(&a.invitation().encode().unwrap()).unwrap()).unwrap();
        let bi=host.accept(&Invitation::parse(&b.invitation().encode().unwrap()).unwrap()).unwrap();
        assert_ne!(ai,bi);assert_ne!(ai,HOST_IP);assert_ne!(bi,HOST_IP);
        let deadline=Instant::now()+Duration::from_secs(8);
        while Instant::now()<deadline{
            host.poll().unwrap();a.poll().unwrap();b.poll().unwrap();
            if a.ip().is_some()&&b.ip().is_some()&&a.peers().iter().any(|p|p.ip==bi&&p.direct)&&b.peers().iter().any(|p|p.ip==ai&&p.direct){break;}
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(a.ip(),Some(Ipv4Addr::new(10,77,77,ai)));
        assert_eq!(b.ip(),Some(Ipv4Addr::new(10,77,77,bi)));
        drop(host);
        a.send(bi,b"direct without host").unwrap();
        let deadline=Instant::now()+Duration::from_secs(2);
        while Instant::now()<deadline{
            let packets=b.poll().unwrap();
            if packets.contains(&Datagram{from:ai,payload:b"direct without host".to_vec()}){return;}
            a.poll().unwrap();std::thread::sleep(Duration::from_millis(10));
        }
        panic!("Client-to-client data did not arrive");
    }
    #[test]
    fn rejects_wrong_room_unapproved_peer_and_replay(){
        let mut h=Mesh::host(bind_loopback()).unwrap();
        let other=Mesh::host(bind_loopback()).unwrap();
        let outsider=Mesh::client(bind_loopback(),other.invitation()).unwrap();
        assert!(h.accept(outsider.invitation()).is_err());
        let mut c=Mesh::client(bind_loopback(),h.invitation()).unwrap();
        let packet=c.seal(h.invite.key,&Message::Probe([1;16])).unwrap();
        assert!(h.open(&packet).is_none());
        h.accept(c.invitation()).unwrap();
        let mut forged=packet.clone();*forged.last_mut().unwrap()^=1;
        assert!(h.open(&forged).is_none());
        assert!(h.open(&packet).is_some());assert!(h.open(&packet).is_none());
    }
    #[test]
    fn ipv4_packet_and_reordering(){
        let mut h=Mesh::host(bind_loopback()).unwrap();
        let mut c=Mesh::client(bind_loopback(),h.invitation()).unwrap();
        let ip=h.accept(c.invitation()).unwrap();
        let mut packet=vec![0u8;MTU];packet[0]=0x45;packet[2..4].copy_from_slice(&(MTU as u16).to_be_bytes());packet[12..16].copy_from_slice(&[10,77,77,ip]);packet[16..20].copy_from_slice(&[10,77,77,HOST_IP]);
        assert_eq!(ip_octets(&packet),Some((ip,HOST_IP)));
        let a=c.seal(h.invite.key,&Message::Data(packet.clone())).unwrap();
        let b=c.seal(h.invite.key,&Message::Data(packet.clone())).unwrap();
        assert!(b.len()<=MAX_PACKET);assert!(h.open(&b).is_some());assert!(h.open(&a).is_some());assert!(h.open(&a).is_none());
        assert!(h.incoming_ip(&Datagram{from:ip,payload:packet.clone()}));
        assert!(!h.incoming_ip(&Datagram{from:ip+1,payload:packet}));
    }
    #[test]
    fn invitation_limits(){
        let h=Mesh::host(bind_loopback()).unwrap();
        let mut i=h.invitation().clone();
        i.candidates=vec!["224.0.0.1:77".parse().unwrap()];
        assert!(Invitation::parse(&i.encode().unwrap()).is_err());
        assert!(Invitation::parse("BP2:old").is_err());
    }
}
