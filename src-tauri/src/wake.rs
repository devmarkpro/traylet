use tokio::sync::broadcast;

#[cfg(target_os = "windows")]
pub const WM_TRAYLET_FOCUS_SETTINGS: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 1;

pub fn spawn_os_event_listeners(
    config_hash: String,
    wake_tx: broadcast::Sender<()>,
    theme_tx: broadcast::Sender<()>,
    focus_settings_tx: broadcast::Sender<()>,
) {
    #[cfg(target_os = "windows")]
    spawn_windows_os_listener(config_hash, wake_tx, theme_tx, focus_settings_tx);

    #[cfg(target_os = "macos")]
    {
        let _ = (config_hash, theme_tx, focus_settings_tx);
        spawn_macos_wake_listener(wake_tx);
    }

    #[cfg(target_os = "linux")]
    {
        let _ = (config_hash, theme_tx, focus_settings_tx);
        spawn_linux_wake_listener(wake_tx);
    }
}

#[cfg(target_os = "windows")]
fn spawn_windows_os_listener(
    config_hash: String,
    wake_tx: broadcast::Sender<()>,
    theme_tx: broadcast::Sender<()>,
    focus_settings_tx: broadcast::Sender<()>,
) {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Power::RegisterSuspendResumeNotification;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
        TranslateMessage, DEVICE_NOTIFY_WINDOW_HANDLE, MSG, PBT_APMRESUMEAUTOMATIC,
        PBT_APMRESUMESUSPEND, WM_POWERBROADCAST, WM_SETTINGCHANGE, WNDCLASSW, WS_EX_TOOLWINDOW,
        WS_OVERLAPPEDWINDOW,
    };

    struct WindowsEventSenders {
        wake_tx: broadcast::Sender<()>,
        theme_tx: broadcast::Sender<()>,
        focus_settings_tx: broadcast::Sender<()>,
    }

    static SENDERS: OnceLock<WindowsEventSenders> = OnceLock::new();
    let _ = SENDERS.set(WindowsEventSenders {
        wake_tx,
        theme_tx,
        focus_settings_tx,
    });

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if let Some(senders) = SENDERS.get() {
            if msg == WM_POWERBROADCAST
                && matches!(wparam as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND)
            {
                let _ = senders.wake_tx.send(());
            } else if msg == WM_SETTINGCHANGE {
                let _ = senders.theme_tx.send(());
            } else if msg == WM_TRAYLET_FOCUS_SETTINGS {
                let _ = senders.focus_settings_tx.send(());
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    std::thread::spawn(move || unsafe {
        let class_name: Vec<u16> = "TrayletOsEventWindow\0".encode_utf16().collect();
        let window_title: Vec<u16> = format!("TrayletHost_{config_hash}\0")
            .encode_utf16()
            .collect();
        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        // Hidden top-level window (not HWND_MESSAGE) so broadcast WM_POWERBROADCAST
        // and WM_SETTINGCHANGE arrive alongside FindWindowW custom-config focus pings.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if !hwnd.is_null() {
            let _ = RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE);
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(target_os = "macos")]
fn spawn_macos_wake_listener(wake_tx: broadcast::Sender<()>) {
    use block2::RcBlock;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification};
    use objc2_foundation::NSNotification;
    use std::ptr::NonNull;

    let workspace = NSWorkspace::sharedWorkspace();
    let center = workspace.notificationCenter();
    let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
        let _ = wake_tx.send(());
    });
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceDidWakeNotification),
            None,
            None,
            &block,
        )
    };
    // Keep observer alive for process lifetime
    std::mem::forget(observer);
}

#[cfg(target_os = "linux")]
fn spawn_linux_wake_listener(wake_tx: broadcast::Sender<()>) {
    use futures_util::StreamExt;
    tauri::async_runtime::spawn(async move {
        let Ok(conn) = zbus::Connection::system().await else {
            return;
        };
        let Ok(proxy) = zbus::Proxy::new(
            &conn,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
        )
        .await
        else {
            return;
        };
        let Ok(mut stream) = proxy.receive_signal("PrepareForSleep").await else {
            return;
        };
        while let Some(msg) = stream.next().await {
            if matches!(msg.body().deserialize::<bool>(), Ok(false)) {
                let _ = wake_tx.send(());
            }
        }
    });
}
