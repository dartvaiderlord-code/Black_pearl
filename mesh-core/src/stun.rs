use super::*;
pub(crate) fn binding(socket:&UdpSocket,server:SocketAddr)->Result<SocketAddr>{
    let mut req=[0u8;20];req[..2].copy_from_slice(&1u16.to_be_bytes());
    req[4..8].copy_from_slice(&0x2112a442u32.to_be_bytes());OsRng.fill_bytes(&mut req[8..]);
    let mut data=[0u8;2048];
    for _ in 0..3{
        socket.send_to(&req,server)?;
        let deadline=Instant::now()+Duration::from_millis(700);
        while Instant::now()<deadline{
            match socket.recv_from(&mut data){
                Ok((n,from)) if normalize(from)==normalize(server)=>{if let Ok(a)=parse(&req,&data[..n]){return Ok(normalize(a));}},
                Ok(_)=>{},
                Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>std::thread::sleep(Duration::from_millis(10)),
                Err(e)=>return Err(e.into()),
            }
        }
    }
    Err(anyhow!("STUN did not answer"))
}
fn parse(req:&[u8;20],data:&[u8])->Result<SocketAddr>{
    ensure!(data.len()>=20 && data[..2]==[1,1] && data[4..20]==req[4..20],"Wrong STUN response");
    let end=20+u16::from_be_bytes([data[2],data[3]]) as usize;
    ensure!(end<=data.len() && end%4==0,"Truncated STUN response");
    let mut i=20;
    while i+4<=end{
        let kind=u16::from_be_bytes([data[i],data[i+1]]);
        let len=u16::from_be_bytes([data[i+2],data[i+3]]) as usize;
        i+=4;ensure!(i+len<=end,"Truncated STUN attribute");
        let b=&data[i..i+len];
        if kind==0x20 && len>=4{
            let port=u16::from_be_bytes([b[2],b[3]])^0x2112;
            let ip=match (b[1],len){
                (1,8)=>IpAddr::V4(Ipv4Addr::new(b[4]^req[4],b[5]^req[5],b[6]^req[6],b[7]^req[7])),
                (2,20)=>{let mut bytes=[0;16];for j in 0..16{bytes[j]=b[j+4]^req[j+4];}IpAddr::V6(std::net::Ipv6Addr::from(bytes))},
                _=>return Err(anyhow!("Invalid XOR-MAPPED-ADDRESS")),
            };
            let a=SocketAddr::new(ip,port);ensure!(valid_addr(a),"Invalid mapped address");return Ok(a);
        }
        i+=(len+3)&!3;
    }
    Err(anyhow!("No XOR-MAPPED-ADDRESS"))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn mapping_response(){
        let mut req=[0;20];req[4..8].copy_from_slice(&[0x21,0x12,0xa4,0x42]);
        let mut reply=req.to_vec();reply[..4].copy_from_slice(&[1,1,0,12]);
        reply.extend_from_slice(&[0,0x20,0,8,0,1,0x32,0x9a,0xe1,0x12,0xa6,0x43]);
        assert_eq!(parse(&req,&reply).unwrap(),"192.0.2.1:5000".parse().unwrap());
        assert!(parse(&req,&reply[..30]).is_err());
    }
    #[test]fn stun_uses_original_udp_socket(){
        let srv=UdpSocket::bind("127.0.0.1:0").unwrap();
        srv.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let server=srv.local_addr().unwrap();
        let mut host=Mesh::host("127.0.0.1:0".parse().unwrap()).unwrap();
        let expected=host.local_addr().unwrap();
        let t=std::thread::spawn(move||{
            let mut req=[0u8;20];let (n,source)=srv.recv_from(&mut req).unwrap();
            assert_eq!(source,expected);assert_eq!(n,20);
            let mut response=req.to_vec();response[..4].copy_from_slice(&[1,1,0,12]);
            response.extend_from_slice(&[0,0x20,0,8,0,1,0x32,0x9a,0xe1,0x12,0xa6,0x43]);
            srv.send_to(&response,source).unwrap();
        });
        assert_eq!(host.gather_stun(server).unwrap(),"192.0.2.1:5000".parse().unwrap());
        assert_eq!(host.local_addr().unwrap(),expected);t.join().unwrap();
    }
}
