use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use traylet_core::config::{canonical_lock_path, resolve_config_path};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use traylet_core::config::default_config_path;

#[derive(Debug, Clone)]
pub struct CliOptions {
    pub config_path: PathBuf,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    pub custom_config_passed: bool,
    pub open_settings: bool,
}

pub fn parse_and_handle_headless() -> CliOptions {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut custom_config: Option<PathBuf> = None;
    let mut open_settings = false;
    let mut login_action: Option<&'static str> = None;
    let mut show_help = false;
    let mut show_version = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--config" => {
                if i + 1 < args.len() {
                    custom_config = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                } else {
                    eprintln!("Missing path after --config");
                    std::process::exit(2);
                }
            }
            "--settings" => {
                open_settings = true;
                i += 1;
            }
            "--enable-login" => {
                login_action = Some("enable");
                i += 1;
            }
            "--disable-login" => {
                login_action = Some("disable");
                i += 1;
            }
            "--login-status" => {
                login_action = Some("status");
                i += 1;
            }
            "-h" | "--help" => {
                show_help = true;
                i += 1;
            }
            "-V" | "--version" => {
                show_version = true;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    if show_help || show_version || login_action.is_some() {
        attach_parent_console_windows();
    }

    if show_help {
        println!(
            "traylet {}\n\nUsage:\n  traylet [--config <path>] [--settings]\n  traylet [--enable-login | --disable-login | --login-status]\n  traylet [--help | --version]",
            env!("CARGO_PKG_VERSION")
        );
        std::process::exit(0);
    }

    if show_version {
        println!("traylet {}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }

    if let Some(action) = login_action {
        let code = match action {
            "enable" => {
                if set_autostart_enabled(true).is_ok() {
                    0
                } else {
                    1
                }
            }
            "disable" => {
                if set_autostart_enabled(false).is_ok() {
                    0
                } else {
                    1
                }
            }
            "status" => match is_autostart_enabled() {
                Ok(true) => {
                    println!("enabled");
                    0
                }
                Ok(false) => {
                    println!("disabled");
                    0
                }
                Err(_) => {
                    println!("disabled");
                    1
                }
            },
            _ => 1,
        };
        std::process::exit(code);
    }

    let config_path = resolve_config_path(custom_config.as_deref());
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let custom_config_passed =
        canonical_lock_path(&config_path) != canonical_lock_path(&default_config_path());
    CliOptions {
        config_path,
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        custom_config_passed,
        open_settings,
    }
}

pub fn config_path_hash(path: &Path) -> String {
    let canonical = canonical_lock_path(path);
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let bytes = hasher.finalize();
    bytes[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn config_lock_dir(config_path: &Path) -> PathBuf {
    let dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(dirs_fallback_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn dirs_fallback_dir() -> Option<PathBuf> {
    default_config_path().parent().map(Path::to_path_buf)
}

/// Exclusive per-config-path lock for isolated `--config` / `TRAYLET_CONFIG` instances
/// on Windows and macOS (Linux uses `tauri-plugin-single-instance` D-Bus IDs directly).
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub struct CustomConfigLock {
    _file: std::fs::File,
    #[cfg(target_os = "macos")]
    sock_path: Option<PathBuf>,
}

#[cfg(all(any(target_os = "windows", target_os = "macos"), target_os = "macos"))]
impl Drop for CustomConfigLock {
    fn drop(&mut self) {
        if let Some(sock) = &self.sock_path {
            let _ = std::fs::remove_file(sock);
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn try_acquire_custom_config_lock(path: &Path) -> Option<CustomConfigLock> {
    let hash = config_path_hash(path);
    let dir = config_lock_dir(path);
    let lock_path = dir.join(format!(".traylet-{hash}.lock"));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(lock_path)
        .ok()?;
    if file.try_lock().is_ok() {
        Some(CustomConfigLock {
            _file: file,
            #[cfg(target_os = "macos")]
            sock_path: Some(macos_custom_socket_path(path, &hash)),
        })
    } else {
        None
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn signal_existing_custom_instance(path: &Path) {
    let hash = config_path_hash(path);
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
        let class_name: Vec<u16> = "TrayletOsEventWindow\0".encode_utf16().collect();
        let window_title: Vec<u16> = format!("TrayletHost_{hash}\0").encode_utf16().collect();
        unsafe {
            let hwnd = FindWindowW(class_name.as_ptr(), window_title.as_ptr());
            if !hwnd.is_null() {
                let _ = PostMessageW(hwnd, crate::wake::WM_TRAYLET_FOCUS_SETTINGS, 0, 0);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let sock_path = macos_custom_socket_path(path, &hash);
        let _ = std::os::unix::net::UnixStream::connect(sock_path);
    }
}

#[cfg(target_os = "macos")]
fn macos_custom_socket_path(config_path: &Path, hash: &str) -> PathBuf {
    let candidate = config_lock_dir(config_path).join(format!(".traylet-{hash}.sock"));
    if candidate.to_string_lossy().len() < 95 {
        return candidate;
    }
    if let Some(app_dir) = dirs_fallback_dir() {
        let _ = std::fs::create_dir_all(&app_dir);
        let p = app_dir.join(format!(".traylet-{hash}.sock"));
        if p.to_string_lossy().len() < 95 {
            return p;
        }
    }
    std::env::temp_dir().join(format!("traylet-{hash}.sock"))
}

#[cfg(target_os = "macos")]
pub fn spawn_macos_custom_focus_listener(
    config_path: &Path,
    focus_settings_tx: tokio::sync::broadcast::Sender<()>,
) {
    use std::os::unix::net::UnixListener;
    let hash = config_path_hash(config_path);
    let sock_path = macos_custom_socket_path(config_path, &hash);
    let _ = std::fs::remove_file(&sock_path);
    std::thread::spawn(move || {
        let Ok(listener) = UnixListener::bind(&sock_path) else {
            return;
        };
        for stream in listener.incoming() {
            if stream.is_ok() {
                let _ = focus_settings_tx.send(());
            }
        }
    });
}

fn autostart_exe_path() -> Result<String, String> {
    #[cfg(target_os = "linux")]
    if let Ok(appimage) = std::env::var("APPIMAGE") {
        let trimmed = appimage.trim();
        if !trimmed.is_empty() {
            return Ok(quote_if_needed(trimmed));
        }
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().to_string();

    #[cfg(not(target_os = "macos"))]
    {
        Ok(quote_if_needed(&exe_str))
    }
    #[cfg(target_os = "macos")]
    {
        Ok(exe_str)
    }
}

#[cfg(not(target_os = "macos"))]
fn quote_if_needed(raw: &str) -> String {
    if raw.chars().any(char::is_whitespace) && !raw.starts_with('"') {
        format!("\"{}\"", raw.replace('"', "\\\""))
    } else {
        raw.to_string()
    }
}

pub fn build_auto_launch() -> Result<AutoLaunch, String> {
    let exe_str = autostart_exe_path()?;
    let mut builder = AutoLaunchBuilder::new();
    builder.set_app_name("Traylet");
    builder.set_app_path(&exe_str);
    #[cfg(target_os = "macos")]
    builder.set_use_launch_agent(true);
    builder.build().map_err(|e| e.to_string())
}

pub fn is_autostart_enabled() -> Result<bool, String> {
    let launcher = build_auto_launch()?;
    launcher.is_enabled().map_err(|e| e.to_string())
}

pub fn set_autostart_enabled(enabled: bool) -> Result<bool, String> {
    let launcher = build_auto_launch()?;
    if enabled {
        launcher.enable().map_err(|e| e.to_string())?;
    } else {
        let _ = launcher.disable();
    }
    launcher.is_enabled().map_err(|e| e.to_string())
}

#[cfg(windows)]
fn attach_parent_console_windows() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console_windows() {}
