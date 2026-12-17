use crate::schema::ModuleDescriptor;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Cross-platform representation of a module's tray indicator and menu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrayPresentation {
    /// Text shown next to the menu bar icon on macOS (`4h 12m`, `12`, `--`).
    pub macos_title: String,
    /// Single-line summary shown at the top of the Linux AppIndicator menu.
    pub linux_summary: String,
    /// Multiline hover tooltip for macOS and Windows.
    pub tooltip: String,
    /// Module-specific context menu items (above Settings / Disable / Quit).
    pub menu_items: Vec<TrayMenuItem>,
}

/// A module-specific context menu item rendered in the tray menu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrayMenuItem {
    pub action_id: String,
    pub label: String,
    pub enabled: bool,
}

/// Result of testing connectivity from the Settings UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub message: String,
}

/// Unified snapshot delivered to the frontend popover/utility view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleSnapshot {
    pub module_id: String,
    pub payload: Value,
}

/// Outcome of invoking a module action from a tray menu or popover UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModuleActionResult {
    pub ok: bool,
    pub message: Option<String>,
}

/// Common trait implemented by built-in Traylet modules.
#[async_trait]
pub trait TrayModule: Send + Sync {
    fn descriptor(&self) -> ModuleDescriptor;
    async fn refresh(&self) -> ModuleSnapshot;
    async fn invoke_action(&self, action_id: &str) -> ModuleActionResult;
    async fn set_view_open(&self, open: bool);
    fn tray_presentation(&self) -> TrayPresentation;
}
