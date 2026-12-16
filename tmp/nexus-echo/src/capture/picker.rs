//! System picker support for future capture integration.
use windows::{core::{Interface, w}, Graphics::Capture::{GraphicsCaptureItem, GraphicsCapturePicker}, Win32::{Foundation::{HWND, HINSTANCE, LPARAM, WPARAM, LRESULT, GetLastError, ERROR_CLASS_ALREADY_EXISTS}, System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTYPE_THREAD_CURRENT, DQTAT_COM_STA, RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED}, UI::{Shell::IInitializeWithWindow, WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, RegisterClassW, WNDCLASSW, CS_HREDRAW, CS_VREDRAW, WS_EX_TOOLWINDOW, WS_POPUP, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, WS_VISIBLE}}}};
unsafe extern "system" { fn GetModuleHandleW(name:*const u16) -> *mut core::ffi::c_void; }
unsafe extern "system" fn owner_proc(hwnd:HWND, msg:u32, wp:WPARAM, lp:LPARAM) -> LRESULT { unsafe { DefWindowProcW(hwnd,msg,wp,lp) } }
use windows_capture::{monitor::Monitor, settings::{CaptureItemTypes, TryIntoCaptureItemWithType}};


/// Calls the secure system picker with a window owned by this worker.
type PickerError = Box<dyn std::error::Error + Send + Sync>;
pub fn with_selection<T>(stop: Option<&std::sync::atomic::AtomicBool>, consume: impl FnOnce(GraphicsCaptureItem) -> std::result::Result<T, PickerError>) -> std::result::Result<Option<T>, PickerError> {
    eprintln!("picker: initializing STA");
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)?; }
    struct Apartment;
    impl Drop for Apartment { fn drop(&mut self) { unsafe { RoUninitialize(); } } }
    let _apartment = Apartment;
    let options=DispatcherQueueOptions { dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32, threadType:DQTYPE_THREAD_CURRENT, apartmentType:DQTAT_COM_STA };
    let dispatcher=unsafe { CreateDispatcherQueueController(options)? };
    eprintln!("picker: creating owner");
    let instance=HINSTANCE(unsafe { GetModuleHandleW(std::ptr::null()) });
    if instance.is_invalid() { return Err(windows::core::Error::from_win32().into()); }
    let class=WNDCLASSW { style:CS_HREDRAW|CS_VREDRAW, lpfnWndProc:Some(owner_proc), hInstance:instance, lpszClassName:w!("NexusEchoCapturePicker"), ..Default::default() };
    if unsafe { RegisterClassW(&class) } == 0 && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS { return Err(windows::core::Error::from_win32().into()); }
    let owner = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("NexusEchoCapturePicker"), w!("Nexus Echo"), WS_POPUP | WS_VISIBLE, -69000, -69000, 0, 0, None, None, Some(instance), None).map_err(|e| windows::core::Error::new(e.code(), format!("Creación de ventana propietaria: {e}")))? };
    struct Owner(HWND);
    impl Drop for Owner { fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.0); } } }
    let _owner = Owner(owner);

    let mut initial=MSG::default();
    unsafe { while PeekMessageW(&mut initial, None, 0, 0, PM_REMOVE).as_bool() { let _=TranslateMessage(&initial); DispatchMessageW(&initial); } }
    eprintln!("picker: creating picker");
    let picker = GraphicsCapturePicker::new().map_err(|e| windows::core::Error::new(e.code(), format!("Creación del selector: {e}")))?;
    eprintln!("picker: binding owner");
    let init: IInitializeWithWindow = picker.cast()?;
    unsafe { init.Initialize(owner)?; }
    eprintln!("picker: opening picker");
    let operation = picker.PickSingleItemAsync().map_err(|e| windows::core::Error::new(e.code(), format!("Inicio del selector: {e}")))?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    operation.SetCompleted(&windows_future::AsyncOperationCompletedHandler::new(move |_, status| { eprintln!("picker: async status {:?}", status); let _ = tx.send(()); Ok(()) }))?;
    let mut cancellation_requested=false;
    let item = loop {
        if !cancellation_requested && stop.is_some_and(|s|s.load(std::sync::atomic::Ordering::Acquire)) { operation.Cancel()?; cancellation_requested=true; }
        let mut msg = MSG::default();
        unsafe { while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); } }
        match rx.recv_timeout(std::time::Duration::from_millis(10)) {
            Ok(()) => break operation.GetResults(),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => (),
            Err(_) => return Err(windows::core::Error::new(windows::core::HRESULT(0x80004005u32 as i32), "El selector terminó inesperadamente").into()),
        }
    };
    eprintln!("picker: selection completed");
    let outcome = match item { Ok(item) => consume(item).map(Some), Err(e) if e.code().0 == 0 || e.code().0 == 0x800704C7u32 as i32 => Ok(None), Err(e) => Err(e.into()) };
    let _ = dispatcher.ShutdownQueueAsync();
    outcome
}

/// Preserve the exact picker item. The library uses this classification only to calculate
/// optional title-bar cropping; monitor classification leaves the selected image intact.
pub struct PickedItem(pub GraphicsCaptureItem);
impl TryIntoCaptureItemWithType for PickedItem {
    fn try_into_capture_item(self) -> windows::core::Result<(GraphicsCaptureItem, CaptureItemTypes)> {
        let monitor = Monitor::primary().map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)))?;
        Ok((self.0, CaptureItemTypes::Monitor(monitor)))
    }
}














