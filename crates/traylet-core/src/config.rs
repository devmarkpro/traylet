use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use tempfile::NamedTempFile;
use thiserror::Error;
use toml_edit::{DocumentMut, Item, Table, Value};

pub const DEFAULT_IDLE_TEARDOWN_SECS: u64 = 45;
pub const MIN_IDLE_TEARDOWN_SECS: u64 = 15;
pub const MAX_IDLE_TEARDOWN_SECS: u64 = 300;
pub const CONFIG_VERSION: u32 = 1;

/// Errors returned while reading, parsing, or atomically saving `config.toml`.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read or write config file: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse config TOML: {0}")]
    Parse(String),
    #[error("failed to serialize config TOML: {0}")]
    Serialize(String),
}

/// Top-level Traylet configuration stored in `config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppConfig {
    pub version: u32,
    pub general: GeneralConfig,
    pub modules: BTreeMap<String, toml::Value>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            general: GeneralConfig::default(),
            modules: BTreeMap::new(),
        }
    }
}

/// Host-wide general configuration.
/// Note: Start at Login is deliberately NOT stored here; the OS login item is
/// the single source of truth.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GeneralConfig {
    pub idle_teardown_secs: u64,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            idle_teardown_secs: DEFAULT_IDLE_TEARDOWN_SECS,
        }
    }
}

impl GeneralConfig {
    pub fn clamped_idle_teardown_secs(&self) -> u64 {
        self.idle_teardown_secs
            .clamp(MIN_IDLE_TEARDOWN_SECS, MAX_IDLE_TEARDOWN_SECS)
    }
}

/// Resolve the active `config.toml` path from CLI flag, `TRAYLET_CONFIG`, or OS default.
pub fn resolve_config_path(cli_override: Option<&Path>) -> PathBuf {
    let env_cfg = std::env::var("TRAYLET_CONFIG").ok();
    let xdg_cfg = std::env::var("XDG_CONFIG_HOME").ok();
    resolve_config_path_with_env(cli_override, env_cfg.as_deref(), xdg_cfg.as_deref())
}

/// Resolve the OS default `config.toml` path ignoring `--config` and `TRAYLET_CONFIG`.
pub fn default_config_path() -> PathBuf {
    let xdg_cfg = std::env::var("XDG_CONFIG_HOME").ok();
    resolve_config_path_with_env(None, None, xdg_cfg.as_deref())
}

/// Deterministic helper for testing config path resolution without mutating process env.
pub fn resolve_config_path_with_env(
    cli_override: Option<&Path>,
    env_config: Option<&str>,
    xdg_config_home: Option<&str>,
) -> PathBuf {
    if let Some(p) = cli_override {
        return p.to_path_buf();
    }
    if let Some(env_p) = env_config.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(env_p);
    }

    #[cfg(target_os = "windows")]
    {
        let _ = xdg_config_home;
        if let Some(app_data) = dirs::config_dir() {
            return app_data.join("traylet").join("config.toml");
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = xdg_config_home.map(str::trim).filter(|s| !s.is_empty()) {
            return PathBuf::from(xdg).join("traylet").join("config.toml");
        }
        if let Some(home) = dirs::home_dir() {
            return home.join(".config").join("traylet").join("config.toml");
        }
    }

    PathBuf::from("traylet-config.toml")
}

/// Normalize a config path deterministically before or after the file exists on disk,
/// canonicalizing the deepest existing ancestor so relative paths produce identical hashes.
pub fn canonical_lock_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };

    let mut clean = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other.as_os_str()),
        }
    }

    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut probe = clean.as_path();
    while !probe.exists() {
        if let Some(name) = probe.file_name() {
            tail.push(name.to_os_string());
        }
        match probe.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => probe = parent,
            _ => break,
        }
    }

    let mut base = fs::canonicalize(probe).unwrap_or_else(|_| probe.to_path_buf());
    for part in tail.into_iter().rev() {
        base.push(part);
    }
    base
}

/// Persistence helper for loading and atomically saving `config.toml`.
pub struct ConfigStore;

impl ConfigStore {
    /// Load `config.toml`, returning `Ok(None)` if the file does not exist yet.
    pub fn load(path: &Path) -> Result<Option<AppConfig>, ConfigError> {
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(path)?;
        let mut parsed: AppConfig =
            toml::from_str(&raw).map_err(|e| ConfigError::Parse(e.to_string()))?;
        parsed.general.idle_teardown_secs = parsed.general.clamped_idle_teardown_secs();
        Ok(Some(parsed))
    }

    /// Atomically save `config` to `path` via a temp file in the same directory and rename.
    /// Preserves unknown top-level, `[general]`, and `[modules.*]` keys already on disk.
    pub fn save_atomic(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
        let target_path = resolve_write_target(path)?;
        if let Some(parent) = target_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        let mut doc = if target_path.exists() {
            let existing = fs::read_to_string(&target_path)?;
            existing
                .parse::<DocumentMut>()
                .map_err(|e| ConfigError::Parse(e.to_string()))?
        } else {
            DocumentMut::new()
        };

        doc["version"] = toml_edit::value(i64::from(config.version.max(CONFIG_VERSION)));

        let general_tbl = ensure_table(doc.as_table_mut(), "general");
        general_tbl.remove("start_at_login");
        general_tbl["idle_teardown_secs"] =
            toml_edit::value(config.general.clamped_idle_teardown_secs() as i64);

        let modules_tbl = ensure_table(doc.as_table_mut(), "modules");
        for (mod_id, mod_val) in &config.modules {
            if let Some(src_table) = mod_val.as_table() {
                let target_tbl = ensure_table(modules_tbl, mod_id);
                merge_toml_table(target_tbl, src_table)?;
            }
        }

        let serialized = doc.to_string();
        let parent_dir = target_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut tmp = NamedTempFile::new_in(parent_dir)?;
        tmp.write_all(serialized.as_bytes())?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist(&target_path).map_err(|e| ConfigError::Io(e.error))?;
        Ok(())
    }

    /// Return whether a module is enabled in `config` (defaults to `default_enabled` if omitted).
    pub fn is_module_enabled(config: &AppConfig, module_id: &str, default_enabled: bool) -> bool {
        config
            .modules
            .get(module_id)
            .and_then(|v| v.as_table())
            .and_then(|t| t.get("enabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(default_enabled)
    }

    /// Deserialize a typed module config from `config.modules[module_id]`, falling back to `T::default()`.
    pub fn module_config<T>(config: &AppConfig, module_id: &str) -> Result<T, ConfigError>
    where
        T: Default + for<'de> Deserialize<'de>,
    {
        let Some(val) = config.modules.get(module_id) else {
            return Ok(T::default());
        };
        val.clone()
            .try_into::<T>()
            .map_err(|e| ConfigError::Parse(format!("module '{module_id}': {e}")))
    }

    /// Store a typed module config into `config.modules[module_id]`.
    pub fn set_module_config<T: Serialize>(
        config: &mut AppConfig,
        module_id: &str,
        value: &T,
    ) -> Result<(), ConfigError> {
        let toml_val =
            toml::Value::try_from(value).map_err(|e| ConfigError::Serialize(e.to_string()))?;
        config.modules.insert(module_id.to_string(), toml_val);
        Ok(())
    }
}

fn resolve_write_target(path: &Path) -> Result<PathBuf, ConfigError> {
    let mut current = path.to_path_buf();
    for _ in 0..16 {
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let link_target = fs::read_link(&current)?;
                current = if link_target.is_absolute() {
                    link_target
                } else {
                    current
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or_else(|| Path::new("."))
                        .join(link_target)
                };
            }
            _ => break,
        }
    }
    Ok(current)
}

fn ensure_table<'a>(parent: &'a mut Table, key: &str) -> &'a mut Table {
    if !parent.get(key).map(|i| i.is_table()).unwrap_or(false) {
        let converted = parent
            .get(key)
            .and_then(|i| i.as_inline_table())
            .map(|inline| inline.clone().into_table());
        let mut t = converted.unwrap_or_default();
        t.set_implicit(false);
        parent.insert(key, Item::Table(t));
    }
    parent
        .get_mut(key)
        .and_then(|item| item.as_table_mut())
        .expect("table inserted")
}

fn merge_toml_table(
    target: &mut Table,
    src: &toml::map::Map<String, toml::Value>,
) -> Result<(), ConfigError> {
    // Remove keys previously managed that are no longer present only if they are nested
    // sub-tables being replaced (e.g., app_aliases map edits); preserve unknown keys?
    // Wait: for nested key-value maps like app_aliases, deleted aliases should be removed!
    for (k, v) in src {
        if let Some(sub) = v.as_table() {
            let mut new_sub = Table::new();
            new_sub.set_implicit(false);
            for (sk, sv) in sub {
                new_sub.insert(sk, Item::Value(toml_to_edit_value(sv)?));
            }
            target.insert(k, Item::Table(new_sub));
        } else {
            target.insert(k, Item::Value(toml_to_edit_value(v)?));
        }
    }
    Ok(())
}

fn toml_to_edit_value(v: &toml::Value) -> Result<Value, ConfigError> {
    match v {
        toml::Value::String(s) => Ok(Value::from(s.as_str())),
        toml::Value::Integer(i) => Ok(Value::from(*i)),
        toml::Value::Float(f) => Ok(Value::from(*f)),
        toml::Value::Boolean(b) => Ok(Value::from(*b)),
        toml::Value::Datetime(dt) => dt
            .to_string()
            .parse::<Value>()
            .map_err(|e| ConfigError::Serialize(e.to_string())),
        toml::Value::Array(arr) => {
            let mut out = toml_edit::Array::new();
            for item in arr {
                out.push(toml_to_edit_value(item)?);
            }
            Ok(Value::Array(out))
        }
        toml::Value::Table(tbl) => {
            let mut out = toml_edit::InlineTable::new();
            for (k, val) in tbl {
                out.insert(k, toml_to_edit_value(val)?);
            }
            Ok(Value::InlineTable(out))
        }
    }
}
