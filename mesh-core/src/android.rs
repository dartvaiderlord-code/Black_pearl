use super::*;
use jni::{JNIEnv,objects::{JClass,JString},sys::{jint,jstring}};
use std::{io::{Read,Write},os::fd::FromRawFd,sync::Mutex};
struct State{mesh:Mesh,tun:Option<std::fs::File>,note:String}
static STATE:Mutex<Option<State>>=Mutex::new(None);
fn err(env:&mut JNIEnv,e:impl std::fmt::Display)->jint{let _=env.throw_new("java/lang/IllegalStateException",e.to_string());-1}
fn read_string(env:&mut JNIEnv,v:&JString)->Result<String>{Ok(env.get_string(v)?.into())}
#[no_mangle]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_start(mut env:JNIEnv,_:JClass,code:JString,stun:JString)->jint{
    let result=(||->Result<()>{
        let code=read_string(&mut env,&code)?;let stun=read_string(&mut env,&stun)?;
        let mut state=STATE.lock().map_err(|_|anyhow!("Core lock"))?;ensure!(state.is_none(),"Network already running");
        let (mesh,note)=create_session(&code,&stun)?;*state=Some(State{mesh,tun:None,note});Ok(())
    })();match result{Ok(())=>0,Err(e)=>err(&mut env,e)}
}
#[no_mangle]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_accept(mut env:JNIEnv,_:JClass,code:JString)->jint{
    let result=(||->Result<u8>{let code=read_string(&mut env,&code)?;let mut state=STATE.lock().map_err(|_|anyhow!("Core lock"))?;state.as_mut().ok_or_else(||anyhow!("No network"))?.mesh.accept(&Invitation::parse(&code)?)})();match result{Ok(v)=>v as jint,Err(e)=>err(&mut env,e)}
}
#[no_mangle]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_attach(mut env:JNIEnv,_:JClass,fd:jint)->jint{
    let result=(||->Result<()>{
        let mut state=STATE.lock().map_err(|_|anyhow!("Core lock"))?;let s=state.as_mut().ok_or_else(||anyhow!("No network"))?;
        ensure!(s.mesh.ip().is_some(),"No assigned address");
        let copy=unsafe{libc::dup(fd)};ensure!(copy>=0,"Cannot duplicate TUN");
        let file=unsafe{std::fs::File::from_raw_fd(copy)};
        let flags=unsafe{libc::fcntl(copy,libc::F_GETFL)};ensure!(flags>=0 && unsafe{libc::fcntl(copy,libc::F_SETFL,flags|libc::O_NONBLOCK)}>=0,"Cannot set TUN nonblocking");
        s.tun=Some(file);Ok(())
    })();match result{Ok(())=>0,Err(e)=>err(&mut env,e)}
}
#[no_mangle]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_poll(mut env:JNIEnv,_:JClass)->jint{
    let result=(||->Result<()>{
        let mut lock=STATE.lock().map_err(|_|anyhow!("Core lock"))?;let s=lock.as_mut().ok_or_else(||anyhow!("No network"))?;
        let packets=s.mesh.poll()?;
        if let Some(t)=&mut s.tun{
            for d in packets{if s.mesh.incoming_ip(&d){match t.write(&d.payload){Ok(_)=>{},Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>{},Err(e)=>return Err(e.into())}}}
            let mut b=[0u8;2048];
            for _ in 0..128{match t.read(&mut b){Ok(0)=>break,Ok(n)=>{let _=s.mesh.send_ip(&b[..n]);},Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>break,Err(e) if e.kind()==std::io::ErrorKind::Interrupted=>continue,Err(e)=>return Err(e.into())}}
        }Ok(())
    })();match result{Ok(())=>0,Err(e)=>err(&mut env,e)}
}
#[no_mangle]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_snapshot(mut env:JNIEnv,_:JClass)->jstring{
    let result=(||->Result<String>{
        let lock=STATE.lock().map_err(|_|anyhow!("Core lock"))?;let s=lock.as_ref().ok_or_else(||anyhow!("No network"))?;
        let peers=s.mesh.peers().iter().map(|p|serde_json::json!({"ip":format!("10.77.77.{}",p.ip),"direct":p.direct})).collect::<Vec<_>>();
        Ok(serde_json::json!({"ip":s.mesh.ip().map(|i|i.to_string()),"invite":s.mesh.invitation().encode()?,"title":s.mesh.invitation().title(),"note":s.note,"peers":peers}).to_string())
    })();match result{Ok(v)=>env.new_string(v).map(|v|v.into_raw()).unwrap_or(std::ptr::null_mut()),Err(e)=>{err(&mut env,e);std::ptr::null_mut()}}
}
#[no_mangle]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_stop(_:JNIEnv,_:JClass){if let Ok(mut s)=STATE.lock(){*s=None;}}
