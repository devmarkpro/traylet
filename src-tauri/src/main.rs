#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod commands;
mod lifecycle;
mod state;
mod tray;
mod vibrancy;
mod wake;

use state::HostState;
use tauri::Manager;
use traylet_core::config::ConfigStore;

fn main() {
    let cli_opts = cli::parse_and_handle_headless();
    let config_hash = cli::config_path_hash(&cli_opts.config_path);

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let custom_lock = if cli_opts.custom_config_passed {
        match cli::try_acquire_custom_config_lock(&cli_opts.config_path) {
            Some(lock) => Some(lock),
            None => {
                cli::signal_existing_custom_instance(&cli_opts.config_path);
                std::process::exit(0);
            }
        }
    } else {
        None
    };

    let mut builder = tauri::Builder::default();

    // Register single-instance first among plugins so second instances exit before setup runs.
    #[cfg(target_os = "linux")]
    {
        let si = tauri_plugin_single_instance::Builder::new()
            .dbus_id(format!("io.github.devmarkpro.traylet.c{config_hash}"))
            .callback(|app, _args, _cwd| {
                let app_c = app.clone();
                tauri::async_runtime::spawn(async move {
                    lifecycle::open_settings_window(&app_c, None).await;
                });
            });
        builder = builder.plugin(si.build());
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    if !cli_opts.custom_config_passed {
        let si = tauri_plugin_single_instance::Builder::new().callback(|app, _args, _cwd| {
            let app_c = app.clone();
            tauri::async_runtime::spawn(async move {
                lifecycle::open_settings_window(&app_c, None).await;
            });
        });
        builder = builder.plugin(si.build());
    }

    builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init());

    let loaded_opt = match ConfigStore::load(&cli_opts.config_path) {
        Ok(opt) => opt,
        Err(err) => {
            eprintln!(
                "Warning: failed to parse {}: {err}; opening with defaults",
                cli_opts.config_path.display()
            );
            None
        }
    };
    let first_run = loaded_opt.is_none();
    let initial_config = loaded_opt.unwrap_or_default();

    let open_settings_on_start = first_run || cli_opts.open_settings;
    let host_state = HostState::new(cli_opts.config_path.clone(), initial_config);
    let wake_tx = host_state.wake_tx.clone();
    let theme_tx = host_state.theme_tx.clone();
    let focus_settings_tx = host_state.focus_settings_tx.clone();
    #[cfg(target_os = "macos")]
    let custom_config_path_for_focus = if cli_opts.custom_config_passed {
        Some(cli_opts.config_path.clone())
    } else {
        None
    };

    let app = builder
        .manage(host_state)
        .invoke_handler(tauri::generate_handler![
            commands::get_platform_info,
            commands::get_settings_schema,
            commands::get_config,
            commands::save_config,
            commands::reload_config,
            commands::get_autostart_status,
            commands::set_autostart,
            commands::test_module_connection,
            commands::pick_file,
            commands::get_module_snapshot,
            commands::invoke_module_action,
            commands::open_settings,
            commands::open_external_url,
            commands::close_popover,
            commands::close_settings,
            commands::notify_ui_ready,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            // Register one global menu handler; rebuilding trays never accumulates duplicate handlers.
            app.on_menu_event(|app, ev| tray::handle_app_menu_event(app, ev.id().as_ref()));

            wake::spawn_os_event_listeners(
                config_hash,
                wake_tx,
                theme_tx.clone(),
                focus_settings_tx.clone(),
            );
            #[cfg(target_os = "macos")]
            if let Some(ref cfg_path) = custom_config_path_for_focus {
                cli::spawn_macos_custom_focus_listener(cfg_path, focus_settings_tx.clone());
            }

            let handle_theme = app.handle().clone();
            let mut theme_rx = theme_tx.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    match theme_rx.recv().await {
                        Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            let theme = HostState::current_theme(&handle_theme);
                            lifecycle::emit_theme_update(&handle_theme, theme).await;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });

            let handle_focus = app.handle().clone();
            let mut focus_rx = focus_settings_tx.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    match focus_rx.recv().await {
                        Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            lifecycle::open_settings_window(&handle_focus, None).await;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                {
                    let state = handle.state::<HostState>();
                    let _reload_guard = state.reload_lock.lock().await;
                    tray::rebuild_trays(&handle).await;
                    commands::spawn_poll_loops(&handle).await;
                }
                if open_settings_on_start {
                    lifecycle::open_settings_window(&handle, None).await;
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error building traylet application");

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let _keep_lock = custom_lock;

    app.run(|_app_handle, event| {
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            // Keep running in the tray when WebView windows close, unless an explicit exit code was requested.
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
