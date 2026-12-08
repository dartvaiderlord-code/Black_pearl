use easytier::{common::config::{TomlConfigLoader,ConfigFileControl},instance_manager::NetworkInstanceManager};
use jni::{JNIEnv,objects::{JClass,JString},sys::{jint,jstring}};
use once_cell::sync::Lazy;
use serde_json::json;
static MANAGER:Lazy<NetworkInstanceManager>=Lazy::new(NetworkInstanceManager::new);
fn fail(env:&mut JNIEnv,msg:&str)->jint{let _=env.throw_new("java/lang/IllegalStateException",msg);-1}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_start(mut env:JNIEnv,_:JClass,config:JString)->jint{
    let text=match env.get_string(&config){Ok(s)=>s.to_string_lossy().into_owned(),Err(_)=>return fail(&mut env,"Invalid configuration")};
    let cfg=match TomlConfigLoader::new_from_str(&text){Ok(c)=>c,Err(_)=>return fail(&mut env,"Configuration rejected")};
    if !MANAGER.list_network_instance_ids().is_empty(){return fail(&mut env,"Network already running");}
    match MANAGER.run_network_instance(cfg,false,ConfigFileControl::STATIC_CONFIG){Ok(_)=>0,Err(_)=>fail(&mut env,"Cannot start Rust core")}
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_tun(mut env:JNIEnv,_:JClass,fd:jint)->jint{
    let ids=MANAGER.list_network_instance_ids();
    let Some(id)=ids.first() else{return fail(&mut env,"Network not started");};
    match MANAGER.set_tun_fd(id,fd){Ok(_)=>0,Err(_)=>fail(&mut env,"TUN attachment failed")}
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_stop(mut env:JNIEnv,_:JClass)->jint{
    match MANAGER.retain_network_instance(Vec::new()){Ok(_)=>0,Err(_)=>fail(&mut env,"Cannot stop Rust core")}
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_blackpearl_vpn_NativeBridge_snapshot(mut env:JNIEnv,_:JClass)->jstring{
    let v=match MANAGER.collect_network_infos_sync(){
        Ok(infos)=>{if let Some(info)=infos.values().next(){
            let addr=info.my_node_info.as_ref().and_then(|n|n.virtual_ipv4.as_ref()).and_then(|a|a.address.as_ref().map(|ip|(std::net::Ipv4Addr::from(ip.addr),a.network_length)));
            let peers:Vec<_>=info.routes.iter().filter_map(|r|{
                let ip=r.ipv4_addr.as_ref()?.address.as_ref()?;
                let ip=std::net::Ipv4Addr::from(ip.addr);
                if ip.is_unspecified()||addr.is_some_and(|(own,_)|own==ip){return None;}
                Some(json!({"ip":ip.to_string(),"name":r.hostname,"cost":r.cost}))
            }).collect();
            json!({"running":info.running,"failed":info.error_msg.is_some(),"ip":addr.filter(|(ip,_)|!ip.is_unspecified()).map(|(ip,_)|ip.to_string()),"prefix":addr.map(|(_,p)|p),"peers":peers})
        }else{json!({"running":false,"failed":false,"peers":[]})}},
        Err(_)=>json!({"running":false,"failed":true,"peers":[]}),
    };
    env.new_string(v.to_string()).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}
