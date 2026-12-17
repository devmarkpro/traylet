use tauri::WebviewWindow;

pub fn apply_popover_surface(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial};
        let _ = apply_vibrancy(window, NSVisualEffectMaterial::Popover, None, Some(12.0));
    }
    #[cfg(target_os = "windows")]
    {
        use window_vibrancy::apply_acrylic;
        let _ = apply_acrylic(window, None);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = window;
    }
}

pub fn apply_settings_surface(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial};
        let _ = apply_vibrancy(window, NSVisualEffectMaterial::Sidebar, None, None);
    }
    #[cfg(target_os = "windows")]
    {
        use window_vibrancy::apply_mica;
        let _ = apply_mica(window, None);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = window;
    }
}
