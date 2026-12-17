use crate::lifecycle;
use crate::state::HostState;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Rect, Size};
use tauri_plugin_opener::OpenerExt;
use traylet_core::anchor::RectI32;
use traylet_core::config::ConfigStore;
use traylet_core::icon::{
    render_hindsight_icon, render_neutral_icon, render_workhours_icon, TrayletNeutralIconState,
};
use traylet_core::module::{TrayModule, TrayPresentation};
use traylet_core::modules::hindsight::HINDSIGHT_MODULE_ID;
use traylet_core::modules::workhours::WORKHOURS_MODULE_ID;

const NEUTRAL_TRAY_ID: &str = "traylet-empty";

pub async fn rebuild_trays(app: &AppHandle) {
    let state = app.state::<HostState>();
    let old_ids: Vec<String> = {
        let mut guard = state.tray_icons.lock().await;
        guard.drain().map(|(id, _)| id).collect()
    };
    state.last_menu_keys.lock().await.clear();
    for id in old_ids {
        let _ = app.remove_tray_by_id(&id);
    }

    let cfg = state.config.read().expect("lock poisoned").clone();
    let wh_enabled = ConfigStore::is_module_enabled(&cfg, WORKHOURS_MODULE_ID, true);
    let hs_enabled = ConfigStore::is_module_enabled(&cfg, HINDSIGHT_MODULE_ID, true);

    if !wh_enabled && !hs_enabled {
        let _ = register_neutral_tray(app).await;
        return;
    }
    if wh_enabled {
        let _ = register_module_tray(app, WORKHOURS_MODULE_ID).await;
    }
    if hs_enabled {
        let _ = register_module_tray(app, HINDSIGHT_MODULE_ID).await;
    }
}

pub async fn refresh_all_tray_visuals(app: &AppHandle) {
    let active_ids: Vec<String> = {
        let state = app.state::<HostState>();
        let guard = state.tray_icons.lock().await;
        guard.keys().cloned().collect()
    };
    for id in active_ids {
        if id == NEUTRAL_TRAY_ID {
            let maybe_tray = {
                let state = app.state::<HostState>();
                let guard = state.tray_icons.lock().await;
                guard.get(NEUTRAL_TRAY_ID).cloned()
            };
            if let Some(tray) = maybe_tray {
                let icon = to_tauri_image(render_neutral_icon(
                    32,
                    HostState::icon_theme(app),
                    TrayletNeutralIconState { active: false },
                ));
                if cfg!(target_os = "macos") {
                    let _ = tray.set_icon_templated(Some(icon));
                } else {
                    let _ = tray.set_icon(Some(icon));
                }
            }
        } else {
            let _ = update_tray_visual(app, &id).await;
        }
    }
}

/// Global menu dispatcher registered once in `App::setup`.
pub fn handle_app_menu_event(app: &AppHandle, event_id: &str) {
    if event_id == "traylet:quit" {
        app.exit(0);
        return;
    }
    if event_id == "traylet:settings" {
        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            lifecycle::open_settings_window(&app_c, None).await;
        });
        return;
    }

    for module_id in [WORKHOURS_MODULE_ID, HINDSIGHT_MODULE_ID] {
        let mod_prefix = format!("{module_id}:");
        if let Some(rest) = event_id.strip_prefix(&mod_prefix) {
            handle_module_menu_rest(app, module_id, rest);
            return;
        }
    }
}

fn handle_module_menu_rest(app: &AppHandle, module_id: &str, rest: &str) {
    match rest {
        "open_view" => {
            let app_c = app.clone();
            let mod_c = module_id.to_string();
            tauri::async_runtime::spawn(async move {
                lifecycle::open_or_toggle_popover(&app_c, &mod_c, None).await;
            });
        }
        "settings" => {
            let app_c = app.clone();
            let mod_c = module_id.to_string();
            tauri::async_runtime::spawn(async move {
                lifecycle::open_settings_window(&app_c, Some(&mod_c)).await;
            });
        }
        "disable" => {
            let app_c = app.clone();
            let mod_c = module_id.to_string();
            tauri::async_runtime::spawn(async move {
                let _ = crate::commands::disable_module_internal(&app_c, &mod_c).await;
            });
        }
        _ => {
            if let Some(action_id) = rest.strip_prefix("action:") {
                if action_id == "open_dashboard" {
                    let state = app.state::<HostState>();
                    let url = if module_id == WORKHOURS_MODULE_ID {
                        state.workhours.read().expect("lock poisoned").config().api_url
                    } else {
                        state
                            .hindsight
                            .read()
                            .expect("lock poisoned")
                            .config()
                            .dashboard_url
                    };
                    if traylet_core::net::is_safe_external_url(&url) {
                        let _ = app.opener().open_url(url, None::<&str>);
                    }
                    return;
                }
                let app_c = app.clone();
                let mod_c = module_id.to_string();
                let act_c = action_id.to_string();
                tauri::async_runtime::spawn(async move {
                    let _ =
                        crate::commands::invoke_module_action_internal(&app_c, &mod_c, &act_c)
                            .await;
                });
            }
        }
    }
}

async fn register_neutral_tray(app: &AppHandle) -> tauri::Result<()> {
    let icon = to_tauri_image(render_neutral_icon(
        32,
        HostState::icon_theme(app),
        TrayletNeutralIconState { active: false },
    ));
    let settings_item = MenuItem::with_id(app, "traylet:settings", "Open Settings...", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "traylet:quit", "Quit Traylet", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&settings_item, &quit_item])?;

    let tray = TrayIconBuilder::with_id(NEUTRAL_TRAY_ID)
        .icon_templated(icon)
        .tooltip("Traylet (all modules disabled)")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "linux"))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app_c = tray.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    lifecycle::open_settings_window(&app_c, None).await;
                });
            }
        })
        .build(app)?;

    let state = app.state::<HostState>();
    state
        .tray_icons
        .lock()
        .await
        .insert(NEUTRAL_TRAY_ID.to_string(), tray);
    Ok(())
}

async fn register_module_tray(app: &AppHandle, module_id: &str) -> tauri::Result<()> {
    let state = app.state::<HostState>();
    let (presentation, rgba_icon) = {
        if module_id == WORKHOURS_MODULE_ID {
            let m = state.workhours.read().expect("lock poisoned").clone();
            let icon = render_workhours_icon(32, HostState::icon_theme(app), m.icon_state());
            (m.tray_presentation(), icon)
        } else {
            let m = state.hindsight.read().expect("lock poisoned").clone();
            let icon = render_hindsight_icon(32, HostState::icon_theme(app), m.icon_state());
            (m.tray_presentation(), icon)
        }
    };

    let menu_key = menu_state_key(&presentation);
    let menu = build_module_menu(app, module_id, &presentation)?;
    let builder = TrayIconBuilder::with_id(module_id)
        .icon_templated(to_tauri_image(rgba_icon))
        .tooltip(&presentation.tooltip)
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "linux"));

    #[cfg(target_os = "macos")]
    let builder = if !presentation.macos_title.is_empty() {
        builder.title(&presentation.macos_title)
    } else {
        builder
    };

    let mod_id_click = module_id.to_string();

    let tray = builder
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let app_c = tray.app_handle().clone();
                let mod_c = mod_id_click.clone();
                let anchor = Some(tauri_rect_to_anchor(rect));
                tauri::async_runtime::spawn(async move {
                    lifecycle::open_or_toggle_popover(&app_c, &mod_c, anchor).await;
                });
            }
        })
        .build(app)?;

    state
        .last_menu_keys
        .lock()
        .await
        .insert(module_id.to_string(), menu_key);
    state
        .tray_icons
        .lock()
        .await
        .insert(module_id.to_string(), tray);
    Ok(())
}

pub async fn update_tray_visual(app: &AppHandle, module_id: &str) -> tauri::Result<()> {
    let state = app.state::<HostState>();
    let (presentation, rgba_icon, use_template) = {
        if module_id == WORKHOURS_MODULE_ID {
            let m = state.workhours.read().expect("lock poisoned").clone();
            let icon_state = m.icon_state();
            let is_template = cfg!(target_os = "macos") && !icon_state.paused && !icon_state.goal_met;
            (
                m.tray_presentation(),
                render_workhours_icon(32, HostState::icon_theme(app), icon_state),
                is_template,
            )
        } else {
            let m = state.hindsight.read().expect("lock poisoned").clone();
            let icon_state = m.icon_state();
            let is_template = cfg!(target_os = "macos")
                && !matches!(
                    icon_state.status,
                    traylet_core::icon::HindsightBadgeStatus::Alarming
                        | traylet_core::icon::HindsightBadgeStatus::Degraded
                        | traylet_core::icon::HindsightBadgeStatus::Unauthorized
                );
            (
                m.tray_presentation(),
                render_hindsight_icon(32, HostState::icon_theme(app), icon_state),
                is_template,
            )
        }
    };

    let maybe_tray = state.tray_icons.lock().await.get(module_id).cloned();
    let Some(tray) = maybe_tray else {
        return Ok(());
    };

    if use_template {
        let _ = tray.set_icon_templated(Some(to_tauri_image(rgba_icon)));
    } else {
        let _ = tray.set_icon(Some(to_tauri_image(rgba_icon)));
    }
    let _ = tray.set_tooltip(Some(&presentation.tooltip));

    #[cfg(target_os = "macos")]
    {
        let title_opt = if presentation.macos_title.is_empty() {
            None
        } else {
            Some(format!(" {}", presentation.macos_title))
        };
        let _ = tray.set_title(title_opt);
    }

    let next_key = menu_state_key(&presentation);
    let menu_changed = {
        let mut keys = state.last_menu_keys.lock().await;
        if keys.get(module_id).map(String::as_str) != Some(next_key.as_str()) {
            keys.insert(module_id.to_string(), next_key);
            true
        } else {
            false
        }
    };

    if menu_changed {
        if let Ok(menu) = build_module_menu(app, module_id, &presentation) {
            let _ = tray.set_menu(Some(menu));
        }
    }
    Ok(())
}

fn menu_state_key(pres: &TrayPresentation) -> String {
    let mut parts = Vec::with_capacity(pres.menu_items.len() + 1);
    #[cfg(target_os = "linux")]
    parts.push(pres.linux_summary.clone());
    for item in &pres.menu_items {
        parts.push(format!("{}:{}:{}", item.action_id, item.label, item.enabled));
    }
    parts.join("|")
}

fn build_module_menu(
    app: &AppHandle,
    module_id: &str,
    pres: &TrayPresentation,
) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;

    #[cfg(target_os = "linux")]
    {
        let summary = MenuItem::with_id(
            app,
            format!("{module_id}:summary"),
            &pres.linux_summary,
            false,
            None::<&str>,
        )?;
        let open_label = if module_id == HINDSIGHT_MODULE_ID {
            "Open Hindsight"
        } else {
            "Open Work Hours"
        };
        let open_item = MenuItem::with_id(
            app,
            format!("{module_id}:open_view"),
            open_label,
            true,
            None::<&str>,
        )?;
        menu.append(&summary)?;
        menu.append(&open_item)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }

    for item in &pres.menu_items {
        let mi = MenuItem::with_id(
            app,
            format!("{module_id}:action:{}", item.action_id),
            &item.label,
            item.enabled,
            None::<&str>,
        )?;
        menu.append(&mi)?;
    }

    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let settings_item = MenuItem::with_id(
        app,
        format!("{module_id}:settings"),
        "Settings...",
        true,
        None::<&str>,
    )?;
    let disable_label = if module_id == HINDSIGHT_MODULE_ID {
        "Disable Hindsight Monitor"
    } else {
        "Disable Work Hours"
    };
    let disable_item = MenuItem::with_id(
        app,
        format!("{module_id}:disable"),
        disable_label,
        true,
        None::<&str>,
    )?;
    menu.append(&settings_item)?;
    menu.append(&disable_item)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;

    let quit_item = MenuItem::with_id(app, "traylet:quit", "Quit Traylet", true, None::<&str>)?;
    menu.append(&quit_item)?;
    Ok(menu)
}

fn to_tauri_image(icon: traylet_core::icon::RgbaIcon) -> Image<'static> {
    Image::new_owned(icon.rgba, icon.width, icon.height)
}

fn tauri_rect_to_anchor(rect: Rect) -> RectI32 {
    let (x, y) = match rect.position {
        tauri::Position::Physical(p) => (p.x, p.y),
        tauri::Position::Logical(p) => (p.x.round() as i32, p.y.round() as i32),
    };
    let (width, height) = match rect.size {
        Size::Physical(s) => (s.width as i32, s.height as i32),
        Size::Logical(s) => (s.width.round() as i32, s.height.round() as i32),
    };
    RectI32 {
        x,
        y,
        width,
        height,
    }
}
