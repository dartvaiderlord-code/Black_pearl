use serde::{Serialize,Deserialize};
use super::{Mode,valid_room,valid_secret};
#[derive(Clone,Serialize,Deserialize)]
pub(crate) struct Network{
    pub name:String,pub room:String,pub secret:String,pub nick:String,pub bootstrap:String,
    pub public:bool,pub broadcast:bool,pub mode:Mode,pub autorecover:bool,
    #[serde(default)] pub owner:bool,
    #[serde(default)] pub hint:Option<String>,
}
#[derive(Default,Serialize,Deserialize)]
#[serde(default)]
pub(crate) struct Settings{pub networks:Vec<Network>,pub auto:Option<usize>,pub light:bool}
fn validate(s:&Settings)->Result<(),String>{
    if s.networks.len()>64 || s.auto.is_some_and(|i|i>=s.networks.len()){return Err("Некорректный список профилей".into());}
    for p in &s.networks{
        if p.hint.as_deref().is_some_and(|v|super::private_hint(v).is_none()) || p.name.trim().is_empty() || p.name.chars().count()>64 || !valid_room(&p.room) || !valid_secret(&p.secret) || p.nick.trim().is_empty() || p.nick.len()>1024 || p.bootstrap.len()>2048 || (!p.public && !p.bootstrap.is_empty() && !p.bootstrap.starts_with("tcp://") && !p.bootstrap.starts_with("udp://")){
            return Err("Некорректные данные профиля".into());
        }
    }Ok(())
}
#[cfg(windows)]
fn path()->Result<std::path::PathBuf,String>{
    std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).map(|p|p.join("BlackPearl").join("profiles.dat")).ok_or_else(||"LOCALAPPDATA отсутствует".into())
}
#[cfg(windows)]
fn dpapi(input:&[u8],protect:bool)->Result<Vec<u8>,String>{
    use windows_sys::Win32::{Foundation::LocalFree,Security::Cryptography::{CryptProtectData,CryptUnprotectData,CRYPT_INTEGER_BLOB,CRYPTPROTECT_UI_FORBIDDEN}};
    use std::ptr::{null,null_mut};
    let size=u32::try_from(input.len()).map_err(|_|"Слишком большой файл")?;
    let data=CRYPT_INTEGER_BLOB{cbData:size,pbData:input.as_ptr() as *mut u8};
    let mut output=CRYPT_INTEGER_BLOB{cbData:0,pbData:null_mut()};
    // DPAPI uses the current Windows user, not the machine-wide flag.
    let result=unsafe{
        if protect{CryptProtectData(&data,null(),null(),null(),null(),CRYPTPROTECT_UI_FORBIDDEN,&mut output)}
        else{CryptUnprotectData(&data,null_mut(),null(),null(),null(),CRYPTPROTECT_UI_FORBIDDEN,&mut output)}
    };
    if result==0{return Err(std::io::Error::last_os_error().to_string());}
    let bytes=if output.cbData==0{Vec::new()}else{unsafe{std::slice::from_raw_parts(output.pbData,output.cbData as usize)}.to_vec()};
    if !output.pbData.is_null(){unsafe{LocalFree(output.pbData.cast());}}
    Ok(bytes)
}
#[cfg(windows)]
pub(crate) fn load()->Result<Settings,String>{
    let p=path()?;
    match std::fs::metadata(&p){
        Ok(m) if m.len()>1024*1024=>return Err("Файл профилей слишком велик".into()),
        Ok(_)=>{},
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(Settings::default()),
        Err(e)=>return Err(e.to_string()),
    }
    let bytes=std::fs::read(p).map_err(|e|e.to_string())?;
    let decrypted=dpapi(&bytes,false)?;
    let settings:Settings=serde_json::from_slice(&decrypted).map_err(|e|e.to_string())?;
    validate(&settings)?;Ok(settings)
}
#[cfg(not(windows))]
pub(crate) fn load()->Result<Settings,String>{Ok(Settings::default())}
#[cfg(windows)]
pub(crate) fn save(settings:&Settings)->Result<(),String>{
    use std::io::Write;
    validate(settings)?;
    let p=path()?;let dir=p.parent().ok_or("Нет папки профилей")?;
    std::fs::create_dir_all(dir).map_err(|e|e.to_string())?;
    let bytes=dpapi(&serde_json::to_vec(settings).map_err(|e|e.to_string())?,true)?;
    let temp=dir.join(format!("profiles-{}.tmp",super::token()));
    let result=(||->std::io::Result<()>{
        let mut f=std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
        f.write_all(&bytes)?;f.sync_all()?;drop(f);
        std::fs::rename(&temp,&p)?;Ok(())
    })();
    if result.is_err(){let _=std::fs::remove_file(&temp);}
    result.map_err(|e|e.to_string())
}
#[cfg(not(windows))]
pub(crate) fn save(_: &Settings)->Result<(),String>{Err("Постоянные профили доступны в Windows".into())}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn old_profile_defaults_to_guest(){
        let old=r#"{"name":"old","room":"pearl-test","secret":"0123456789abcdef0123456789abcdef0123456789abcdef","nick":"PC","bootstrap":"","public":true,"broadcast":false,"mode":"Latency","autorecover":true}"#;
        let p:Network=serde_json::from_str(old).unwrap();assert!(!p.owner);
        let mut p=p;p.owner=true;let round:Network=serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();assert!(round.owner);
    }
    #[test]fn validate_bad_auto(){let mut s=Settings::default();s.auto=Some(0);assert!(validate(&s).is_err());}
    #[test]fn settings_json(){let mut s=Settings::default();s.light=true;let bytes=serde_json::to_vec(&s).unwrap();let decoded:Settings=serde_json::from_slice(&bytes).unwrap();assert!(decoded.light);assert!(validate(&decoded).is_ok());}
    #[cfg(windows)]
    #[test]fn dpapi_roundtrip(){let input=b"Black Pearl test invitation";let enc=dpapi(input,true).unwrap();assert_ne!(enc,input);assert_eq!(dpapi(&enc,false).unwrap(),input);}
}
