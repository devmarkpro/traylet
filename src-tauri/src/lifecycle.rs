use crate::state::HostState;
use crate::vibrancy;
use tauri::{
    AppHandle, LogicalSize, Manager, Size, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use traylet_core::anchor::RectI32;
use traylet_core::module::TrayModule;
use traylet_core::modules::hindsight::HINDSIGHT_MODULE_ID;
use traylet_core::modules::workhours::WORKHOURS_MODULE_ID;

pub const POPOVER_LABEL: &str = "popover";
pub const SETTINGS_LABEL: &str = "settings";

pub fn popover_logical_size(module_id: &str) -> (f64, f64) {
    match module_id {
        HINDSIGHT_MODULE_ID => (360.0, 540.0),
        _ => (336.0, 460.0),
    }
}

pub fn settings_logical_size() -> (f64, f64) {
    #[cfg(target_os = "macos")]
    {
        (560.0, 460.0)
    }
    #[cfg(target_os = "windows")]
    {
        (640.0, 500.0)
    }
    #[cfg(target_os = "linux")]
    {
        (620.0, 500.0)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        (620.0, 500.0)
    }
}

pub async fn open_or_toggle_popover(
    app: &AppHandle,
    module_id: &str,
    anchor_rect: Option<RectI32>,
) {
    let state = app.state::<HostState>();
    cancel_teardown(&state).await;

    if let Some(rect) = anchor_rect {
        *state.last_anchor_rect.lock().await = Some(rect);
    }

    let previous_active = state.active_popover_module.lock().await.clone();

    if let Some(win) = app.get_webview_window(POPOVER_LABEL) {
        let is_visible = win.is_visible().unwrap_or(false);
        if is_visible && previous_active.as_deref() == Some(module_id) {
            hide_popover(app).await;
            return;
        }

        if let Some(prev) = previous_active.as_deref() {
            if prev != module_id {
                set_module_view_open(&state, prev, false).await;
            }
        }

        *state.active_popover_module.lock().await = Some(module_id.to_string());
        let (w, h) = popover_logical_size(module_id);
        let _ = win.set_size(Size::Logical(LogicalSize::new(w, h)));
        let _ = win.eval(format!("window.location.hash = '#/popover/{module_id}';"));
        position_popover_if_anchored(&win, *state.last_anchor_rect.lock().await, w, h);
        let _ = win.show();
        let _ = win.set_focus();

        set_module_view_open(&state, module_id, true).await;
        trigger_module_refresh(app.clone(), module_id.to_string());
        return;
    }

    *state.active_popover_module.lock().await = Some(module_id.to_string());
    let (w, h) = popover_logical_size(module_id);
    let url = WebviewUrl::App(format!("index.html#/popover/{module_id}").into());

    let mut builder = WebviewWindowBuilder::new(app, POPOVER_LABEL, url)
        .title(if module_id == HINDSIGHT_MODULE_ID {
            "Hindsight Monitor"
        } else {
            "Work Hours"
        })
        .inner_size(w, h)
        .resizable(false)
        .decorations(false)
        .visible(false)
        .skip_taskbar(true);

    #[cfg(not(target_os = "linux"))]
    {
        builder = builder.transparent(true).always_on_top(true);
    }

    let Ok(win) = builder.build() else {
        return;
    };

    vibrancy::apply_popover_surface(&win);
    position_popover_if_anchored(&win, *state.last_anchor_rect.lock().await, w, h);

    let app_for_ev = app.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::Focused(false) => {
            let app_c = app_for_ev.clone();
            tauri::async_runtime::spawn(async move {
                hide_popover(&app_c).await;
            });
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let app_c = app_for_ev.clone();
            tauri::async_runtime::spawn(async move {
                hide_popover(&app_c).await;
            });
        }
        _ => {}
    });

    set_module_view_open(&state, module_id, true).await;
    trigger_module_refresh(app.clone(), module_id.to_string());
}

pub async fn hide_popover(app: &AppHandle) {
    let state = app.state::<HostState>();
    if let Some(win) = app.get_webview_window(POPOVER_LABEL) {
        let _ = win.hide();
    }
    if let Some(active) = state.active_popover_module.lock().await.as_deref() {
        set_module_view_open(&state, active, false).await;
    }
    schedule_idle_teardown(app.clone()).await;
}

async fn cancel_teardown(state: &HostState) {
    if let Some(handle) = state.teardown_task.lock().await.take() {
        handle.abort();
    }
}

async fn schedule_idle_teardown(app: AppHandle) {
    let state = app.state::<HostState>();
    cancel_teardown(&state).await;

    let secs = state
        .config
        .read()
        .expect("lock poisoned")
        .general
        .clamped_idle_teardown_secs();

    let app_c = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
        if let Some(win) = app_c.get_webview_window(POPOVER_LABEL) {
            if !win.is_visible().unwrap_or(false) {
                let _ = win.destroy();
            }
        }
    });
    *state.teardown_task.lock().await = Some(handle);
}

pub async fn open_settings_window(app: &AppHandle, tab: Option<&str>) {
    let route = match tab {
        Some(t) if !t.is_empty() => format!("#/settings/{t}"),
        _ => "#/settings".to_string(),
    };

    if let Some(win) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = win.eval(format!("window.location.hash = '{route}';"));
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    let (w, h) = settings_logical_size();
    let url = WebviewUrl::App(format!("index.html{route}").into());
    let mut builder = WebviewWindowBuilder::new(app, SETTINGS_LABEL, url)
        .title("Traylet Settings")
        .inner_size(w, h)
        .min_inner_size(480.0, 380.0)
        .resizable(true)
        .decorations(true)
        .visible(false)
        .center();

    #[cfg(target_os = "macos")]
    {
        builder = builder.transparent(true);
    }

    if let Ok(win) = builder.build() {
        vibrancy::apply_settings_surface(&win);
    }
}

pub fn notify_ui_ready(app: &AppHandle, window_label: &str) {
    if let Some(win) = app.get_webview_window(window_label) {
        if window_label == POPOVER_LABEL {
            let state = app.state::<HostState>();
            if let Ok(guard) = state.active_popover_module.try_lock() {
                if let Some(mod_id) = guard.as_deref() {
                    let (w, h) = popover_logical_size(mod_id);
                    let anchor = state
                        .last_anchor_rect
                        .try_lock()
                        .ok()
                        .and_then(|g| *g);
                    position_popover_if_anchored(&win, anchor, w, h);
                }
            }
        }
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn position_popover_if_anchored(
    win: &WebviewWindow,
    anchor: Option<RectI32>,
    logical_w: f64,
    logical_h: f64,
) {
    #[cfg(target_os = "linux")]
    {
        let _ = (win, anchor, logical_w, logical_h);
    }

    #[cfg(not(target_os = "linux"))]
    {
        use tauri::{PhysicalPosition, Position};
        use traylet_core::anchor::{compute_popover_origin, infer_anchor_side, SizeI32};

        let Some(icon_rect) = anchor else {
            return;
        };
        let Ok(monitors) = win.available_monitors() else {
            return;
        };
        let icon_cx = icon_rect.x + icon_rect.width / 2;
        let icon_cy = icon_rect.y + icon_rect.height / 2;
        let target_mon = monitors
            .into_iter()
            .find(|m| {
                let pos = m.position();
                let size = m.size();
                icon_cx >= pos.x
                    && icon_cx <= pos.x + size.width as i32
                    && icon_cy >= pos.y
                    && icon_cy <= pos.y + size.height as i32
            })
            .or_else(|| win.current_monitor().ok().flatten());

        let Some(mon) = target_mon else {
            return;
        };
        let scale = mon.scale_factor();
        let mon_pos = mon.position();
        let mon_size = mon.size();
        let wa = mon.work_area();

        let monitor_rect = RectI32 {
            x: mon_pos.x,
            y: mon_pos.y,
            width: mon_size.width as i32,
            height: mon_size.height as i32,
        };
        let work_rect = RectI32 {
            x: wa.position.x,
            y: wa.position.y,
            width: wa.size.width as i32,
            height: wa.size.height as i32,
        };
        let pop_size = SizeI32 {
            width: (logical_w * scale).round() as i32,
            height: (logical_h * scale).round() as i32,
        };
        let side = infer_anchor_side(monitor_rect, work_rect, icon_rect);
        let margin = if cfg!(target_os = "windows") {
            (12.0 * scale).round() as i32
        } else {
            (6.0 * scale).round() as i32
        };
        let origin = compute_popover_origin(icon_rect, pop_size, work_rect, side, margin);
        let _ = win.set_position(Position::Physical(PhysicalPosition::new(origin.x, origin.y)));
    }
}

async fn set_module_view_open(state: &HostState, module_id: &str, open: bool) {
    if module_id == WORKHOURS_MODULE_ID {
        let m = state.workhours.read().expect("lock poisoned").clone();
        m.set_view_open(open).await;
    } else if module_id == HINDSIGHT_MODULE_ID {
        let m = state.hindsight.read().expect("lock poisoned").clone();
        m.set_view_open(open).await;
        state.hindsight_notify.notify_one();
    }
}

fn trigger_module_refresh(app: AppHandle, module_id: String) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<HostState>();
        let snap = if module_id == WORKHOURS_MODULE_ID {
            let m = state.workhours.read().expect("lock poisoned").clone();
            m.refresh().await
        } else {
            let m = state.hindsight.read().expect("lock poisoned").clone();
            m.refresh().await
        };
        let _ = crate::tray::update_tray_visual(&app, &module_id).await;
        use tauri::Emitter;
        let _ = app.emit(
            "module-state-updated",
            crate::state::ModuleStateUpdatedEvent {
                module_id: snap.module_id,
                payload: snap.payload,
            },
        );
    });
}
