use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use traylet_core::config::resolve_config_path;

#[derive(Debug, Clone)]
pub struct CliOptions {
    pub config_path: PathBuf,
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

    let custom_config_passed = custom_config.is_some();
    let config_path = resolve_config_path(custom_config.as_deref());
    CliOptions {
        config_path,
        custom_config_passed,
        open_settings,
    }
}

pub fn config_path_hash(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let bytes = hasher.finalize();
    bytes[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

/// Exclusive per-config-path lock for isolated `--config <other-path>` instances.
pub struct CustomConfigLock {
    _file: File,
}

pub fn try_acquire_custom_config_lock(path: &Path) -> Option<CustomConfigLock> {
    let hash = config_path_hash(path);
    let lock_path = std::env::temp_dir().join(format!("traylet-{hash}.lock"));
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(lock_path)
        .ok()?;
    if file.try_lock().is_ok() {
        Some(CustomConfigLock { _file: file })
    } else {
        None
    }
}

pub fn build_auto_launch() -> Result<AutoLaunch, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().to_string();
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
