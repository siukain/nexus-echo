//! Registro opcional de atajos globales, separado del hilo de interfaz.
use std::sync::{Arc,atomic::{AtomicBool,AtomicU32,Ordering},mpsc};
#[derive(Debug,PartialEq,Eq)] pub enum Event { Show, Next, Mark, Ready, Failed }
fn action(id:usize)->Option<Event> { match id {1=>Some(Event::Show),2=>Some(Event::Next),3=>Some(Event::Mark),_=>None} }
#[cfg(windows)]
pub struct Hotkeys { thread: Arc<AtomicU32>, canceled: Arc<AtomicBool>, pub events:mpsc::Receiver<Event> }
#[cfg(windows)]
impl Hotkeys {
 pub fn start(alternate:bool)->Self {
  let (tx,events)=mpsc::sync_channel(32); let thread=Arc::new(AtomicU32::new(0)); let tid=thread.clone(); let canceled=Arc::new(AtomicBool::new(false)); let stop=canceled.clone();
  std::thread::spawn(move || unsafe {
   use windows::Win32::{Foundation::{LPARAM,WPARAM},System::Threading::GetCurrentThreadId,UI::WindowsAndMessaging::{MSG,PeekMessageW,GetMessageW,PM_NOREMOVE,WM_HOTKEY}};
   #[link(name="user32")] unsafe extern "system" { fn RegisterHotKey(hwnd:isize,id:i32,modifiers:u32,vk:u32)->i32; fn UnregisterHotKey(hwnd:isize,id:i32)->i32; }
   let mut msg=MSG::default(); let _=PeekMessageW(&mut msg,None,0,0,PM_NOREMOVE);
   tid.store(GetCurrentThreadId(),Ordering::Release);
   let mods=if alternate { 0x0002|0x0004 } else { 0x0002|0x0001 };
   let mut registered=Vec::new();
   for (id,key) in [(1, b'V'),(2,b'N'),(3,b'M')] { if RegisterHotKey(0,id,mods|0x4000,key as u32)==0 { for id in registered { UnregisterHotKey(0,id); } let _=tx.try_send(Event::Failed); tid.store(0,Ordering::Release); return; } registered.push(id); }
   let _=tx.try_send(Event::Ready);
   if stop.load(Ordering::Acquire) { for id in registered { UnregisterHotKey(0,id); } tid.store(0,Ordering::Release); return; }
   while GetMessageW(&mut msg,None,0,0).0>0 { if msg.message==WM_HOTKEY { if let Some(event)=action(msg.wParam.0) { let _=tx.try_send(event); } } }
   for id in registered { UnregisterHotKey(0,id); } tid.store(0,Ordering::Release);
   let _=(WPARAM(0),LPARAM(0));
  });
  Self {thread,canceled,events}
 }
}
#[cfg(windows)] impl Drop for Hotkeys { fn drop(&mut self) { use windows::Win32::{Foundation::{LPARAM,WPARAM},UI::WindowsAndMessaging::{PostThreadMessageW,WM_QUIT}}; self.canceled.store(true,Ordering::Release); let id=self.thread.load(Ordering::Acquire); if id!=0 { unsafe { let _=PostThreadMessageW(id,WM_QUIT,WPARAM(0),LPARAM(0)); } } } }
#[cfg(not(windows))] pub struct Hotkeys { pub events:mpsc::Receiver<Event> }
#[cfg(not(windows))] impl Hotkeys { pub fn start(_:bool)->Self {let (tx,events)=mpsc::sync_channel(1); let _=tx.try_send(Event::Failed); Self{events}} }
#[cfg(test)] mod tests { use super::*; #[test] fn recognizes_only_registered_actions(){assert_eq!(action(1),Some(Event::Show));assert_eq!(action(2),Some(Event::Next));assert_eq!(action(3),Some(Event::Mark));assert_eq!(action(4),None);} }


fn preferences_path()->Option<std::path::PathBuf>{std::env::var_os("LOCALAPPDATA").map(|v|std::path::PathBuf::from(v).join("NexusEcho").join("hotkeys.json"))}
pub fn load()->Option<Hotkeys>{ let bytes=std::fs::read(preferences_path()?).ok()?; let v:serde_json::Value=serde_json::from_slice(&bytes).ok()?; if v["enabled"]!=true {return None} Some(Hotkeys::start(v["alternate"]==true)) }
static SAVE_GENERATION:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
static SAVE_LOCK:std::sync::Mutex<()>=std::sync::Mutex::new(());
pub fn save(enabled:bool,alternate:bool){
 let generation=SAVE_GENERATION.fetch_add(1,Ordering::AcqRel)+1;
 std::thread::spawn(move || {let Ok(_guard)=SAVE_LOCK.lock() else {return}; if SAVE_GENERATION.load(Ordering::Acquire)!=generation{return} if let Some(path)=preferences_path(){ if let Some(parent)=path.parent(){let _=std::fs::create_dir_all(parent);} let _=std::fs::write(path,serde_json::json!({"enabled":enabled,"alternate":alternate}).to_string()); }});
}
pub fn load_alternate()->bool { preferences_path().and_then(|p|std::fs::read(p).ok()).and_then(|b|serde_json::from_slice::<serde_json::Value>(&b).ok()).is_some_and(|v|v["alternate"]==true) }



