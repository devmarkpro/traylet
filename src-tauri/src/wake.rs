use tokio::sync::broadcast;

pub fn spawn_wake_listener(wake_tx: broadcast::Sender<()>) {
    #[cfg(target_os = "windows")]
    spawn_windows_wake_listener(wake_tx);

    #[cfg(target_os = "macos")]
    spawn_macos_wake_listener(wake_tx);

    #[cfg(target_os = "linux")]
    spawn_linux_wake_listener(wake_tx);
}

#[cfg(target_os = "windows")]
fn spawn_windows_wake_listener(wake_tx: broadcast::Sender<()>) {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
        TranslateMessage, HWND_MESSAGE, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
        WM_POWERBROADCAST, WNDCLASSW,
    };

    static WAKE_TX: OnceLock<broadcast::Sender<()>> = OnceLock::new();
    let _ = WAKE_TX.set(wake_tx);

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_POWERBROADCAST {
            let wp = wparam as u32;
            if wp == PBT_APMRESUMEAUTOMATIC || wp == PBT_APMRESUMESUSPEND {
                if let Some(tx) = WAKE_TX.get() {
                    let _ = tx.send(());
                }
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    std::thread::spawn(move || unsafe {
        let class_name: Vec<u16> = "TrayletWakeListener\0".encode_utf16().collect();
        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let _hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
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

    unsafe {
        let workspace = NSWorkspace::sharedWorkspace();
        let center = workspace.notificationCenter();
        let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
            let _ = wake_tx.send(());
        });
        let observer = center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceDidWakeNotification),
            None,
            None,
            &block,
        );
        // Keep observer alive for process lifetime
        std::mem::forget(observer);
    }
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
            if let Ok(going_to_sleep) = msg.body().deserialize::<bool>() {
                if !going_to_sleep {
                    let _ = wake_tx.send(());
                }
            }
        }
    });
}
