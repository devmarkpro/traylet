use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tauri::tray::TrayIcon;
use tauri::AppHandle;
use tokio::sync::{broadcast, Notify};
use tokio::task::{AbortHandle, JoinHandle};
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
pub struct ModuleStateUpdatedEvent {
    pub module_id: String,
    pub payload: serde_json::Value,
}

pub struct HostState {
    pub config_path: PathBuf,
    pub config: RwLock<AppConfig>,
    pub workhours: RwLock<Arc<WorkHoursModule>>,
    pub hindsight: RwLock<Arc<HindsightModule>>,
    pub active_popover_module: Mutex<Option<String>>,
    pub last_anchor_rect: Mutex<Option<RectI32>>,
    pub teardown_task: Mutex<Option<JoinHandle<()>>>,
    pub tray_icons: Mutex<HashMap<String, TrayIcon>>,
    pub poll_tasks: Mutex<Vec<AbortHandle>>,
    pub wake_tx: broadcast::Sender<()>,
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

        Self {
            config_path,
            config: RwLock::new(config),
            workhours: RwLock::new(wh),
            hindsight: RwLock::new(hs),
            active_popover_module: Mutex::new(None),
            last_anchor_rect: Mutex::new(None),
            teardown_task: Mutex::new(None),
            tray_icons: Mutex::new(HashMap::new()),
            poll_tasks: Mutex::new(Vec::new()),
            wake_tx,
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
        if let Some(win) = app
            .get_webview_window("popover")
            .or_else(|| app.get_webview_window("settings"))
        {
            if let Ok(theme) = win.theme() {
                return match theme {
                    tauri::Theme::Light => "light",
                    _ => "dark",
                };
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
        #[cfg(not(target_os = "macos"))]
        {
            if Self::current_theme(app) == "light" {
                IconTheme::LightTaskbar
            } else {
                IconTheme::DarkTaskbar
            }
        }
    }
}

use tauri::Manager;
