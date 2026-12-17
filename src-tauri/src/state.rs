use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Instant;
use tauri::async_runtime::JoinHandle;
use tauri::tray::TrayIcon;
use tauri::{AppHandle, Manager};
use tokio::sync::{broadcast, Mutex, Notify};
use traylet_core::anchor::RectI32;
use traylet_core::config::{AppConfig, ConfigStore};
use traylet_core::icon::IconTheme;
use traylet_core::modules::hindsight::{HindsightConfig, HindsightModule, HINDSIGHT_MODULE_ID};
use traylet_core::modules::workhours::{
    SystemAwController, WorkHoursConfig, WorkHoursModule, WORKHOURS_MODULE_ID,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfoPayload {
    pub platform: &'static str,
    pub theme: &'static str,
    pub accent_hex: Option<String>,
    pub config_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformThemeChangedEvent {
    pub theme: &'static str,
    pub accent_hex: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModuleStateUpdatedEvent {
    pub module_id: String,
    pub payload: serde_json::Value,
}

pub struct HostState {
    pub config_path: PathBuf,
    pub config: RwLock<AppConfig>,
    pub workhours: RwLock<Arc<WorkHoursModule>>,
    pub hindsight: RwLock<Arc<HindsightModule>>,
    pub reload_lock: Mutex<()>,
    pub popover_lock: Mutex<()>,
    pub last_blur_hide: Mutex<Option<(String, Instant)>>,
    pub active_popover_module: Mutex<Option<String>>,
    pub last_anchor_rect: Mutex<Option<RectI32>>,
    pub teardown_task: Mutex<Option<JoinHandle<()>>>,
    pub tray_icons: Mutex<HashMap<String, TrayIcon>>,
    pub last_menu_keys: Mutex<HashMap<String, String>>,
    pub poll_tasks: Mutex<Vec<JoinHandle<()>>>,
    pub wake_tx: broadcast::Sender<()>,
    pub theme_tx: broadcast::Sender<()>,
    pub focus_settings_tx: broadcast::Sender<()>,
    pub hindsight_notify: Arc<Notify>,
}

impl HostState {
    pub fn new(config_path: PathBuf, config: AppConfig) -> Self {
        let wh_cfg: WorkHoursConfig =
            ConfigStore::module_config(&config, WORKHOURS_MODULE_ID).unwrap_or_default();
        let hs_cfg: HindsightConfig =
            ConfigStore::module_config(&config, HINDSIGHT_MODULE_ID).unwrap_or_default();

        let wh = Arc::new(WorkHoursModule::new(wh_cfg, Arc::new(SystemAwController)));
        let hs = Arc::new(HindsightModule::new(hs_cfg));
        let (wake_tx, _) = broadcast::channel(16);
        let (theme_tx, _) = broadcast::channel(16);
        let (focus_settings_tx, _) = broadcast::channel(16);

        Self {
            config_path,
            config: RwLock::new(config),
            workhours: RwLock::new(wh),
            hindsight: RwLock::new(hs),
            reload_lock: Mutex::new(()),
            popover_lock: Mutex::new(()),
            last_blur_hide: Mutex::new(None),
            active_popover_module: Mutex::new(None),
            last_anchor_rect: Mutex::new(None),
            teardown_task: Mutex::new(None),
            tray_icons: Mutex::new(HashMap::new()),
            last_menu_keys: Mutex::new(HashMap::new()),
            poll_tasks: Mutex::new(Vec::new()),
            wake_tx,
            theme_tx,
            focus_settings_tx,
            hindsight_notify: Arc::new(Notify::new()),
        }
    }

    pub fn platform_str() -> &'static str {
        #[cfg(target_os = "macos")]
        {
            "macos"
        }
        #[cfg(target_os = "windows")]
        {
            "windows"
        }
        #[cfg(target_os = "linux")]
        {
            "linux"
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            "linux"
        }
    }

    pub fn current_theme(app: &AppHandle) -> &'static str {
        if let Some(tauri::Theme::Light) = app
            .get_webview_window("popover")
            .or_else(|| app.get_webview_window("settings"))
            .and_then(|win| win.theme().ok())
        {
            return "light";
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(v) = read_hkcu_dword(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                "AppsUseLightTheme",
            ) {
                return if v != 0 { "light" } else { "dark" };
            }
        }
        "dark"
    }

    pub fn icon_theme(app: &AppHandle) -> IconTheme {
        #[cfg(target_os = "macos")]
        {
            let _ = app;
            IconTheme::MacOsTemplate
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(v) = read_hkcu_dword(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                "SystemUsesLightTheme",
            ) {
                return if v != 0 {
                    IconTheme::LightTaskbar
                } else {
                    IconTheme::DarkTaskbar
                };
            }
            if Self::current_theme(app) == "light" {
                IconTheme::LightTaskbar
            } else {
                IconTheme::DarkTaskbar
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            if Self::current_theme(app) == "light" {
                IconTheme::LightTaskbar
            } else {
                IconTheme::DarkTaskbar
            }
        }
    }

    pub fn accent_hex() -> Option<String> {
        #[cfg(target_os = "windows")]
        {
            if let Some(abgr) = read_hkcu_dword(
                "Software\\Microsoft\\Windows\\DWM",
                "AccentColor",
            ) {
                let r = (abgr & 0xff) as u8;
                let g = ((abgr >> 8) & 0xff) as u8;
                let b = ((abgr >> 16) & 0xff) as u8;
                return Some(format!("#{r:02X}{g:02X}{b:02X}"));
            }
            if let Some(argb) = read_hkcu_dword(
                "Software\\Microsoft\\Windows\\DWM",
                "ColorizationColor",
            ) {
                let r = ((argb >> 16) & 0xff) as u8;
                let g = ((argb >> 8) & 0xff) as u8;
                let b = (argb & 0xff) as u8;
                return Some(format!("#{r:02X}{g:02X}{b:02X}"));
            }
            None
        }
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::{NSColor, NSColorSpace};
            let color = NSColor::controlAccentColor();
            let srgb = NSColorSpace::sRGBColorSpace();
            let rgb = color.colorUsingColorSpace(&srgb)?;
            let r = (rgb.redComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
            let g = (rgb.greenComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
            let b = (rgb.blueComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
            Some(format!("#{r:02X}{g:02X}{b:02X}"))
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            None
        }
    }
}

#[cfg(target_os = "windows")]
fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
    };

    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let value_w: Vec<u16> = value_name.encode_utf16().chain(Some(0)).collect();
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            value_w.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    if status == ERROR_SUCCESS {
        Some(data)
    } else {
        None
    }
}
