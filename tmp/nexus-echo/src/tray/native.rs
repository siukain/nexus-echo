use super::{Action, Indicator, Snapshot};
use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

struct Shortcut(GlobalHotKeyManager, HotKey);
impl Drop for Shortcut {
    fn drop(&mut self) {
        let _ = self.0.unregister(self.1);
    }
}

pub(super) struct Native {
    icon: TrayIcon,
    items: Vec<(Action, MenuItem)>,
    last: Option<Snapshot>,
    shortcut: Option<Shortcut>,
    launch: Option<AutoLaunch>,
}
fn waveform(state: Indicator) -> Icon {
    // A small version of the five rounded bars in the app logo.
    let color = match state {
        Indicator::Idle if cfg!(target_os = "macos") => [0, 0, 0],
        Indicator::Idle | Indicator::Active => [66, 221, 183],
        Indicator::Recording => [255, 66, 77],
        Indicator::Paused => [255, 163, 62],
        Indicator::Advice => [67, 160, 255],
        Indicator::Attention => [255, 201, 56],
    };
    let mut rgba = Vec::with_capacity(36 * 36 * 4);
    for y in 0..36 {
        for x in 0..36 {
            let mut alpha = 0f32;
            for (i, h) in [3., 8., 13., 8., 3.].iter().enumerate() {
                let dx = x as f32 + 0.5 - (4. + 7. * i as f32);
                let dy = ((y as f32 - 17.5).abs() - h).max(0.);
                alpha = alpha.max((2.86 - dx.hypot(dy)).clamp(0., 1.))
            }
            rgba.extend_from_slice(&[color[0], color[1], color[2], (alpha * 255.) as u8]);
        }
    }
    Icon::from_rgba(rgba, 36, 36).expect("fixed size RGBA waveform")
}
impl Native {
    pub(super) fn new() -> Option<Self> {
        let menu = Menu::new();
        let mut items = Vec::new();
        use Action::*;
        for action in [
            Status, Panel, ClosePanel, Main, Prepare, Upcoming, Clients, History, PauseTips, Next,
            Privacy, Pause, Stop, Accounts, Settings, Quit,
        ] {
            if action == Pause && !cfg!(windows) {
                continue;
            }
            if matches!(
                action,
                Panel | Prepare | PauseTips | Pause | Accounts | Quit
            ) {
                menu.append(&PredefinedMenuItem::separator()).ok()?
            }
            let item = MenuItem::new("Nexus Echo", false, None);
            menu.append(&item).ok()?;
            items.push((action, item))
        }
        let builder = TrayIconBuilder::new()
            .with_tooltip("Nexus Echo")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(true);
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(waveform(Indicator::Idle));
        #[cfg(windows)]
        let builder = builder.with_icon(waveform(Indicator::Idle));
        let icon = builder.build().ok()?;
        let launch = std::env::current_exe().ok().and_then(|path| {
            AutoLaunchBuilder::new()
                .set_app_name("Nexus Echo")
                .set_app_path(path.to_str()?)
                .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
                .set_args(&["--in-tray"])
                .build()
                .ok()
        });
        let mut native = Self {
            icon,
            items,
            last: None,
            shortcut: None,
            launch,
        };
        native.refresh(Snapshot::default());
        Some(native)
    }
    pub(super) fn startup(&self) -> bool {
        self.launch
            .as_ref()
            .and_then(|l| l.is_enabled().ok())
            .unwrap_or(false)
    }
    pub(super) fn set_startup(&self, enable: bool) -> bool {
        let Some(launch) = &self.launch else {
            return false;
        };
        let result = if enable {
            launch.enable()
        } else {
            launch.disable()
        };
        result.is_ok() && self.startup() == enable
    }
    pub(super) fn set_shortcut(&mut self, enable: bool) -> bool {
        if !enable {
            self.shortcut = None;
            return true;
        }
        if self.shortcut.is_some() {
            return true;
        }
        let Ok(manager) = GlobalHotKeyManager::new() else {
            return false;
        };
        let modifier = if cfg!(windows) {
            Modifiers::CONTROL
        } else {
            Modifiers::META
        };
        let key = HotKey::new(Some(modifier | Modifiers::SHIFT), Code::Space);
        if manager.register(key).is_err() {
            return false;
        }
        self.shortcut = Some(Shortcut(manager, key));
        true
    }
    pub(super) fn refresh(&mut self, now: Snapshot) {
        if self.last == Some(now) {
            return;
        }
        let state = now.indicator();
        if self.last.map(|last| last.indicator()) != Some(state) {
            let image = waveform(state);
            #[cfg(target_os = "macos")]
            if state == Indicator::Idle {
                let _ = self.icon.set_icon_templated(Some(image));
            } else {
                let _ = self.icon.set_icon(Some(image));
            }
            #[cfg(windows)]
            let _ = self.icon.set_icon(Some(image));
        }
        let status = now.status();
        let _ = self
            .icon
            .set_tooltip(Some(format!("Nexus Echo · {status}")));
        #[cfg(target_os = "macos")]
        self.icon.set_title(Some(match state {
            Indicator::Recording => " REC",
            Indicator::Paused => " Ⅱ",
            Indicator::Attention if now.soon => " ≤5′",
            _ => "",
        }));
        for (action, item) in &self.items {
            let (text, enabled) = now.entry(*action);
            item.set_text(text);
            item.set_enabled(enabled);
        }
        self.last = Some(now)
    }
    pub(super) fn actions(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        for ev in TrayIconEvent::receiver().try_iter() {
            if let TrayIconEvent::Click {
                id,
                button: MouseButton::Left,
                button_state,
                ..
            } = ev
            {
                if &id == self.icon.id() {
                    actions.push(match button_state {
                        MouseButtonState::Down => Action::IconDown,
                        MouseButtonState::Up => Action::IconUp,
                    })
                }
            }
        }
        for ev in MenuEvent::receiver().try_iter() {
            if let Some((action, _)) = self.items.iter().find(|(_, item)| item.id() == ev.id()) {
                actions.push(*action)
            }
        }
        if let Some(shortcut) = &self.shortcut {
            for event in GlobalHotKeyEvent::receiver().try_iter() {
                if event.id == shortcut.1.id() && event.state == HotKeyState::Pressed {
                    actions.push(Action::Panel)
                }
            }
        }
        actions
    }
    pub(super) fn anchor(&self) -> Option<(f32, f32)> {
        let r = self.icon.rect()?;
        Some((
            r.position.x as f32 + r.size.width as f32 / 2.,
            r.position.y as f32 + r.size.height as f32 / 2.,
        ))
    }
}
pub(super) fn visible(window: &gpui::Window, show: bool) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    #[cfg(target_os = "macos")]
    {
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return false;
        };
        // GPUI owns the borrowed view for the duration of the main-thread callback.
        let view = unsafe { handle.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
        let Some(ns) = view.window() else {
            return false;
        };
        if show {
            window.activate_window()
        } else {
            ns.orderOut(None)
        }
        true
    }
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{SW_HIDE, SW_RESTORE, ShowWindow},
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return false;
        };
        let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
        // The handle belongs to the GPUI window and is used on its UI thread.
        unsafe {
            let _ = ShowWindow(hwnd, if show { SW_RESTORE } else { SW_HIDE });
        }
        if show {
            window.activate_window()
        }
        true
    }
}
