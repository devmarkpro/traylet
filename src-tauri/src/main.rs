#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod commands;
mod lifecycle;
mod state;
mod tray;
mod vibrancy;
mod wake;

use state::HostState;
use traylet_core::config::{AppConfig, ConfigStore};

fn main() {
    let cli_opts = cli::parse_and_handle_headless();

    let custom_lock = if cli_opts.custom_config_passed {
        match cli::try_acquire_custom_config_lock(&cli_opts.config_path) {
            Some(lock) => Some(lock),
            None => {
                eprintln!(
                    "Another traylet instance is already running for {}",
                    cli_opts.config_path.display()
                );
                std::process::exit(0);
            }
        }
    } else {
        None
    };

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
    let initial_config = loaded_opt.unwrap_or_else(AppConfig::default);

    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init());

    if !cli_opts.custom_config_passed {
        let mut si = tauri_plugin_single_instance::Builder::new().callback(|app, _args, _cwd| {
            let app_c = app.clone();
            tauri::async_runtime::spawn(async move {
                lifecycle::open_settings_window(&app_c, None).await;
            });
        });
        #[cfg(target_os = "linux")]
        {
            let hash = cli::config_path_hash(&cli_opts.config_path);
            si = si.dbus_id(format!("io.github.devmarkpro.traylet.c{hash}"));
        }
        builder = builder.plugin(si.build());
    }

    let open_settings_on_start = first_run || cli_opts.open_settings;
    let host_state = HostState::new(cli_opts.config_path.clone(), initial_config);
    let wake_tx = host_state.wake_tx.clone();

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

            wake::spawn_wake_listener(wake_tx);

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tray::rebuild_trays(&handle).await;
                commands::spawn_poll_loops(&handle).await;
                if open_settings_on_start {
                    lifecycle::open_settings_window(&handle, None).await;
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error building traylet application");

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
