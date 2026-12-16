//! Explicit window choices; revalidation narrows but cannot eliminate handle-reuse races.
use serde_json::{Value,json};
use windows::{Graphics::Capture::GraphicsCaptureItem, Win32::{Foundation::{CloseHandle,FILETIME,HWND},System::Threading::{OpenProcess,GetProcessTimes,PROCESS_QUERY_LIMITED_INFORMATION},UI::WindowsAndMessaging::{GetClassNameW,GetWindowThreadProcessId}}};
use windows_capture::{window::Window,settings::TryIntoCaptureItemWithType};

fn application_name(process: windows::Win32::Foundation::HANDLE) -> Option<String> {
    use windows::{core::PWSTR, Win32::System::Threading::{PROCESS_NAME_WIN32, QueryFullProcessImageNameW}};
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len) }.ok()?;
    let path = String::from_utf16_lossy(&path[..len as usize]);
    std::path::Path::new(&path).file_stem().map(|name| name.to_string_lossy().into_owned())
}
fn identity(hwnd:u64) -> Result<Value,String> {
    let raw=usize::try_from(hwnd).map_err(|e|e.to_string())? as *mut core::ffi::c_void;
    let window=Window::from_raw_hwnd(raw);
    if hwnd==0 || !window.is_valid() { return Err("Ventana ya no está disponible".into()); }
    let title=window.title().map_err(|e|e.to_string())?;
    if title.trim().is_empty() { return Err("Ventana sin título".into()); }
    let mut pid=0u32; let thread_id=unsafe {GetWindowThreadProcessId(HWND(raw),Some(&mut pid))};
    if pid==0 || thread_id==0 {return Err("Ventana sin proceso o hilo".into());}
    let mut name=[0u16;256]; let len=unsafe {GetClassNameW(HWND(raw),&mut name)};
    if len<=0 {return Err("No se puede identificar la clase de ventana".into());}
    let class=String::from_utf16(&name[..len as usize]).map_err(|e|e.to_string())?;
    let process=unsafe {OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid)}.map_err(|e|e.to_string())?;
    let (mut creation,mut exit,mut kernel,mut user)=(FILETIME::default(),FILETIME::default(),FILETIME::default(),FILETIME::default());
    let times=unsafe {GetProcessTimes(process,&mut creation,&mut exit,&mut kernel,&mut user)};
    let application = application_name(process);
    unsafe {let _=CloseHandle(process);}
    times.map_err(|e|e.to_string())?;
    let created=((creation.dwHighDateTime as u64)<<32)|creation.dwLowDateTime as u64;
    Ok(json!({"hwnd":hwnd,"pid":pid,"thread_id":thread_id,"process_created":created.to_string(),"class":class,"title":title,"application":application}))
}
pub fn list() -> Result<Vec<Value>,String> {
    let windows=Window::enumerate().map_err(|e|e.to_string())?;
    Ok(windows.into_iter().filter_map(|w|identity(w.as_raw_hwnd() as usize as u64).ok()).collect())
}
pub fn create(selected:&Value) -> Result<GraphicsCaptureItem,String> {
    let hwnd=selected.get("hwnd").and_then(Value::as_u64).ok_or("Falta HWND seleccionado")?;
    let actual=identity(hwnd)?;
    validate_identity(selected,&actual)?;
    let window=Window::from_raw_hwnd(usize::try_from(hwnd).map_err(|e|e.to_string())? as *mut core::ffi::c_void);
    let (item,_)=window.try_into_capture_item().map_err(|e|e.to_string())?;
    validate_identity(&actual, &identity(hwnd)?)?;
    Ok(item)
}
fn validate_identity(selected:&Value,actual:&Value)->Result<(),String> {
    for key in ["hwnd","pid","thread_id","process_created","class","title"] {
        if selected.get(key).is_none() || selected.get(key)!=actual.get(key) { return Err(format!("La ventana seleccionada cambió ({key}); vuelve a elegirla")); }
    }
    Ok(())
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn rejects_each_changed_or_missing_identity_field() {
        let original=json!({"hwnd":42,"pid":7,"thread_id":8,"process_created":"123","class":"Example","title":"Test"});
        assert!(validate_identity(&original,&original).is_ok());
        for key in ["hwnd","pid","thread_id","process_created","class","title"] {
            let mut changed=original.clone(); changed[key]=json!("alterado");
            assert!(validate_identity(&changed,&original).is_err(),"{key}");
            changed=original.clone(); changed.as_object_mut().unwrap().remove(key);
            assert!(validate_identity(&changed,&original).is_err(),"{key}");
        }
    }
}
