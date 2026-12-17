use crate::cli;
use crate::lifecycle;
use crate::state::{HostState, ModuleStateUpdatedEvent, PlatformInfoPayload};
use crate::tray;
use serde::Deserialize;
use std::collections::BTreeMap;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use traylet_core::config::{AppConfig, ConfigStore};
use traylet_core::module::{ConnectionTestResult, ModuleActionResult, TrayModule};
use traylet_core::modules::hindsight::{HindsightConfig, HindsightModule, HINDSIGHT_MODULE_ID};
use traylet_core::modules::workhours::{WorkHoursConfig, WorkHoursModule, WORKHOURS_MODULE_ID};
use traylet_core::schema::{validate_module_table, ModuleDescriptor};

#[derive(Debug, Deserialize)]
pub struct IncomingConfigPayload {
    pub version: u32,
    pub general: traylet_core::config::GeneralConfig,
    pub modules: BTreeMap<String, serde_json::Value>,
}

#[tauri::command]
pub fn get_platform_info(app: AppHandle, state: State<'_, HostState>) -> PlatformInfoPayload {
    PlatformInfoPayload {
        platform: HostState::platform_str(),
        theme: HostState::current_theme(&app),
        accent_hex: None,
        config_path: state.config_path.to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub fn get_settings_schema() -> Vec<ModuleDescriptor> {
    vec![WorkHoursModule::schema(), HindsightModule::schema()]
}

#[tauri::command]
pub fn get_config(state: State<'_, HostState>) -> serde_json::Value {
    let cfg = state.config.read().expect("lock poisoned").clone();
    serde_json::to_value(cfg).unwrap_or(serde_json::Value::Null)
}

#[tauri::command]
pub async fn save_config(
    app: AppHandle,
    state: State<'_, HostState>,
    config: IncomingConfigPayload,
) -> Result<(), String> {
    let mut next_cfg = AppConfig {
        version: config.version.max(1),
        general: config.general,
        modules: BTreeMap::new(),
    };
    next_cfg.general.idle_teardown_secs = next_cfg.general.clamped_idle_teardown_secs();

    for (mod_id, val) in config.modules {
        let toml_val = json_to_toml(&val)?;
        if let Some(tbl) = toml_val.as_table() {
            let schema_opt = match mod_id.as_str() {
                WORKHOURS_MODULE_ID => Some(WorkHoursModule::schema().schema),
                HINDSIGHT_MODULE_ID => Some(HindsightModule::schema().schema),
                _ => None,
            };
            if let Some(schema) = schema_opt {
                let errs = validate_module_table(&schema, tbl);
                if !errs.is_empty() {
                    let msg = errs
                        .into_iter()
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                        .join("; ");
                    return Err(msg);
                }
            }
        }
        next_cfg.modules.insert(mod_id, toml_val);
    }

    ConfigStore::save_atomic(&state.config_path, &next_cfg).map_err(|e| e.to_string())?;
    apply_config_and_reload(&app, next_cfg).await;
    Ok(())
}

#[tauri::command]
pub async fn reload_config(
    app: AppHandle,
    state: State<'_, HostState>,
) -> Result<serde_json::Value, String> {
    let loaded = ConfigStore::load(&state.config_path)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let val = serde_json::to_value(&loaded).map_err(|e| e.to_string())?;
    apply_config_and_reload(&app, loaded).await;
    Ok(val)
}

#[tauri::command]
pub fn get_autostart_status() -> Result<bool, String> {
    cli::is_autostart_enabled()
}

#[tauri::command]
pub fn set_autostart(enabled: bool) -> Result<bool, String> {
    cli::set_autostart_enabled(enabled)
}

#[tauri::command]
pub async fn test_module_connection(
    module_id: String,
    module_config: serde_json::Value,
) -> Result<ConnectionTestResult, String> {
    match module_id.as_str() {
        WORKHOURS_MODULE_ID => {
            let cfg: WorkHoursConfig =
                serde_json::from_value(module_config).map_err(|e| e.to_string())?;
            Ok(WorkHoursModule::test_connection(&cfg).await)
        }
        HINDSIGHT_MODULE_ID => {
            let cfg: HindsightConfig =
                serde_json::from_value(module_config).map_err(|e| e.to_string())?;
            Ok(HindsightModule::test_connection(&cfg).await)
        }
        _ => Err(format!("Unknown module: {module_id}")),
    }
}

#[tauri::command]
pub async fn pick_file(app: AppHandle, title: Option<String>) -> Option<String> {
    let mut dialog = app.dialog().file();
    if let Some(t) = title {
        dialog = dialog.set_title(t);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    dialog.pick_file(move |picked| {
        let path_str = picked.and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().to_string());
        let _ = tx.send(path_str);
    });
    rx.await.ok().flatten()
}

#[tauri::command]
pub async fn get_module_snapshot(
    state: State<'_, HostState>,
    module_id: String,
) -> Result<serde_json::Value, String> {
    match module_id.as_str() {
        WORKHOURS_MODULE_ID => {
            let m = state.workhours.read().expect("lock poisoned").clone();
            Ok(serde_json::to_value(m.snapshot().await).map_err(|e| e.to_string())?)
        }
        HINDSIGHT_MODULE_ID => {
            let m = state.hindsight.read().expect("lock poisoned").clone();
            Ok(serde_json::to_value(m.snapshot().await).map_err(|e| e.to_string())?)
        }
        _ => Err(format!("Unknown module: {module_id}")),
    }
}

#[tauri::command]
pub async fn invoke_module_action(
    app: AppHandle,
    module_id: String,
    action_id: String,
) -> Result<ModuleActionResult, String> {
    invoke_module_action_internal(&app, &module_id, &action_id).await
}

pub async fn invoke_module_action_internal(
    app: &AppHandle,
    module_id: &str,
    action_id: &str,
) -> Result<ModuleActionResult, String> {
    let state = app.state::<HostState>();
    let (res, snap) = match module_id {
        WORKHOURS_MODULE_ID => {
            let m = state.workhours.read().expect("lock poisoned").clone();
            let res = m.invoke_action(action_id).await;
            let snap = serde_json::to_value(m.snapshot().await).unwrap_or(serde_json::Value::Null);
            (res, snap)
        }
        HINDSIGHT_MODULE_ID => {
            let m = state.hindsight.read().expect("lock poisoned").clone();
            let res = m.invoke_action(action_id).await;
            let snap = serde_json::to_value(m.snapshot().await).unwrap_or(serde_json::Value::Null);
            (res, snap)
        }
        _ => return Err(format!("Unknown module: {module_id}")),
    };

    let _ = tray::update_tray_visual(app, module_id).await;
    let _ = app.emit(
        "module-state-updated",
        ModuleStateUpdatedEvent {
            module_id: module_id.to_string(),
            payload: snap,
        },
    );
    Ok(res)
}

#[tauri::command]
pub async fn open_settings(app: AppHandle, module_id: Option<String>) {
    lifecycle::open_settings_window(&app, module_id.as_deref()).await;
}

#[tauri::command]
pub fn open_external_url(app: AppHandle, url: String) -> Result<(), String> {
    if !traylet_core::net::is_safe_external_url(&url) {
        return Err("Refusing to open non-HTTP(S) URL".to_string());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn close_popover(app: AppHandle) {
    lifecycle::hide_popover(&app).await;
}

#[tauri::command]
pub fn close_settings(app: AppHandle) {
    if let Some(win) = app.get_webview_window(lifecycle::SETTINGS_LABEL) {
        let _ = win.destroy();
    }
}

#[tauri::command]
pub fn notify_ui_ready(app: AppHandle, window_label: String) {
    lifecycle::notify_ui_ready(&app, &window_label);
}

pub async fn disable_module_internal(app: &AppHandle, module_id: &str) -> Result<(), String> {
    let state = app.state::<HostState>();
    let mut cfg = state.config.read().expect("lock poisoned").clone();
    let entry = cfg
        .modules
        .entry(module_id.to_string())
        .or_insert_with(|| toml::Value::Table(Default::default()));
    if let Some(tbl) = entry.as_table_mut() {
        tbl.insert("enabled".to_string(), toml::Value::Boolean(false));
    }
    ConfigStore::save_atomic(&state.config_path, &cfg).map_err(|e| e.to_string())?;
    apply_config_and_reload(app, cfg).await;
    Ok(())
}

pub async fn apply_config_and_reload(app: &AppHandle, next_cfg: AppConfig) {
    let state = app.state::<HostState>();
    let wh_cfg: WorkHoursConfig =
        ConfigStore::module_config(&next_cfg, WORKHOURS_MODULE_ID).unwrap_or_default();
    let hs_cfg: HindsightConfig =
        ConfigStore::module_config(&next_cfg, HINDSIGHT_MODULE_ID).unwrap_or_default();

    state
        .workhours
        .read()
        .expect("lock poisoned")
        .update_config(wh_cfg);
    state
        .hindsight
        .read()
        .expect("lock poisoned")
        .update_config(hs_cfg);
    *state.config.write().expect("lock poisoned") = next_cfg;

    tray::rebuild_trays(app).await;
    spawn_poll_loops(app).await;
}

pub async fn spawn_poll_loops(app: &AppHandle) {
    let state = app.state::<HostState>();
    {
        let mut tasks = state.poll_tasks.lock().await;
        for handle in tasks.drain(..) {
            handle.abort();
        }
    }

    let cfg = state.config.read().expect("lock poisoned").clone();
    let mut new_handles = Vec::new();

    if ConfigStore::is_module_enabled(&cfg, WORKHOURS_MODULE_ID, true) {
        let app_c = app.clone();
        let wh = state.workhours.read().expect("lock poisoned").clone();
        let mut wake_rx = state.wake_tx.subscribe();
        let jh = tauri::async_runtime::spawn(async move {
            loop {
                let snap = wh.refresh().await;
                let _ = tray::update_tray_visual(&app_c, WORKHOURS_MODULE_ID).await;
                let _ = app_c.emit(
                    "module-state-updated",
                    ModuleStateUpdatedEvent {
                        module_id: snap.module_id,
                        payload: snap.payload,
                    },
                );
                let interval = wh.config().refresh_interval_sec;
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(interval)) => {}
                    _ = wake_rx.recv() => {}
                }
            }
        });
        new_handles.push(jh);
    }

    if ConfigStore::is_module_enabled(&cfg, HINDSIGHT_MODULE_ID, true) {
        let app_c = app.clone();
        let hs = state.hindsight.read().expect("lock poisoned").clone();
        let hs_notify = state.hindsight_notify.clone();
        let mut wake_rx = state.wake_tx.subscribe();
        let jh = tauri::async_runtime::spawn(async move {
            loop {
                let snap = hs.refresh().await;
                let _ = tray::update_tray_visual(&app_c, HINDSIGHT_MODULE_ID).await;
                let _ = app_c.emit(
                    "module-state-updated",
                    ModuleStateUpdatedEvent {
                        module_id: snap.module_id,
                        payload: snap.payload,
                    },
                );
                let interval = hs.poll_interval_secs();
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(interval)) => {}
                    _ = wake_rx.recv() => {}
                    _ = hs_notify.notified() => {}
                }
            }
        });
        new_handles.push(jh);
    }

    *state.poll_tasks.lock().await = new_handles;
}

fn json_to_toml(val: &serde_json::Value) -> Result<toml::Value, String> {
    let serialized = serde_json::to_string(val).map_err(|e| e.to_string())?;
    let round: serde_json::Value = serde_json::from_str(&serialized).map_err(|e| e.to_string())?;
    toml::Value::try_from(round).map_err(|e| e.to_string())
}
