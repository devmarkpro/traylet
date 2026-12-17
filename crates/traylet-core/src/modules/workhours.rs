use crate::icon::WorkHoursIconState;
use crate::module::{
    ConnectionTestResult, ModuleActionResult, ModuleSnapshot, TrayMenuItem, TrayModule,
    TrayPresentation,
};
use crate::net::{
    build_safe_http_client, encode_path_segment, fetch_bounded_bytes, is_canonical_loopback_host,
    normalize_base_url,
};
use crate::schema::{
    ConfigField, ConfigSchema, ConfigSection, FieldKind, FieldValue, ModuleDescriptor,
};
use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveTime, TimeZone, Utc};
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tokio::sync::Mutex;
use url::Url;

pub const WORKHOURS_MODULE_ID: &str = "workhours";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WorkHoursConfig {
    pub enabled: bool,
    pub api_url: String,
    pub daily_goal_hours: u32,
    pub refresh_interval_sec: u64,
    pub app_aliases: BTreeMap<String, String>,
}

impl Default for WorkHoursConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            api_url: "http://localhost:5600".to_string(),
            daily_goal_hours: 8,
            refresh_interval_sec: 60,
            app_aliases: BTreeMap::new(),
        }
    }
}

impl WorkHoursConfig {
    pub fn normalized(&self) -> Self {
        Self {
            enabled: self.enabled,
            api_url: normalize_base_url(&self.api_url),
            daily_goal_hours: self.daily_goal_hours.clamp(1, 16),
            refresh_interval_sec: self.refresh_interval_sec.clamp(15, 600),
            app_aliases: self.app_aliases.clone(),
        }
    }

    pub fn daily_goal_sec(&self) -> f64 {
        f64::from(self.daily_goal_hours.clamp(1, 16)) * 3600.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DayStat {
    pub id: usize,
    pub label: String,
    pub date_label: String,
    pub seconds: f64,
    pub is_today: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppStat {
    pub id: String,
    pub name: String,
    pub raw_app: String,
    pub seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkHoursSnapshot {
    pub online: bool,
    pub loading: bool,
    pub paused: bool,
    pub transition_busy: bool,
    pub has_stats: bool,
    pub error_text: String,
    pub today_sec: f64,
    pub daily_goal_hours: u32,
    pub today_progress: f64,
    pub today_percent: i64,
    pub goal_met: bool,
    pub week_total_sec: f64,
    pub week_avg_sec: f64,
    pub week_peak_sec: f64,
    pub week_max_sec: f64,
    pub top_app_max_sec: f64,
    pub week_days: Vec<DayStat>,
    pub top_apps: Vec<AppStat>,
    pub updated_at_iso: Option<String>,
    pub is_local_instance: bool,
    pub can_control_activitywatch: bool,
    pub primary_action_is_resume: bool,
    pub api_url: String,
}

/// Abstract OS controller for local ActivityWatch install/process lifecycle.
#[async_trait]
pub trait ActivityWatchController: Send + Sync {
    fn is_installed(&self) -> bool;
    fn is_running(&self) -> bool;
    async fn stop_all(&self) -> Result<(), String>;
    async fn launch(&self) -> Result<(), String>;
    fn local_hostnames(&self) -> Vec<String>;
}

/// Native OS implementation for ActivityWatch lifecycle management.
pub struct SystemAwController;

impl SystemAwController {
    #[cfg(target_os = "windows")]
    fn windows_exe_candidates() -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            out.push(
                PathBuf::from(local_app_data)
                    .join("Programs")
                    .join("ActivityWatch")
                    .join("aw-qt.exe"),
            );
        }
        if let Ok(prog_files) = std::env::var("ProgramFiles") {
            out.push(
                PathBuf::from(prog_files)
                    .join("ActivityWatch")
                    .join("aw-qt.exe"),
            );
        }
        out
    }

    #[cfg(target_os = "macos")]
    fn macos_app_candidates() -> Vec<PathBuf> {
        let mut out = vec![PathBuf::from("/Applications/ActivityWatch.app")];
        if let Some(home) = dirs::home_dir() {
            out.push(home.join("Applications").join("ActivityWatch.app"));
        }
        out
    }

    #[cfg(target_os = "linux")]
    fn linux_binary_path() -> Option<PathBuf> {
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("aw-qt");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }
}

#[async_trait]
impl ActivityWatchController for SystemAwController {
    fn is_installed(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            Self::windows_exe_candidates().iter().any(|p| p.is_file())
        }
        #[cfg(target_os = "macos")]
        {
            Self::macos_app_candidates().iter().any(|p| p.exists())
        }
        #[cfg(target_os = "linux")]
        {
            Self::linux_binary_path().is_some()
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            false
        }
    }

    fn is_running(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let Ok(out) = std::process::Command::new("tasklist")
                .args(["/FI", "IMAGENAME eq aw-qt.exe", "/NH"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            else {
                return false;
            };
            let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            text.contains("aw-qt.exe")
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let Ok(status) = std::process::Command::new("pgrep")
                .args(["-x", "aw-qt"])
                .status()
            else {
                return false;
            };
            status.success()
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            false
        }
    }

    async fn stop_all(&self) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = tokio::process::Command::new("taskkill")
                .args(["/IM", "aw-qt.exe", "/T"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .await;
            for _ in 0..12 {
                if !self.is_running() {
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            let _ = tokio::process::Command::new("taskkill")
                .args(["/F", "/IM", "aw-qt.exe", "/T"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .await;
            for _ in 0..10 {
                if !self.is_running() {
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            Err("ActivityWatch did not quit, so tracking may still be running".to_string())
        }
        #[cfg(target_os = "macos")]
        {
            let _ = tokio::process::Command::new("osascript")
                .args(["-e", "tell application \"ActivityWatch\" to quit"])
                .status()
                .await;
            for _ in 0..20 {
                if !self.is_running() {
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            Err("ActivityWatch did not quit, so tracking may still be running".to_string())
        }
        #[cfg(target_os = "linux")]
        {
            let _ = tokio::process::Command::new("pkill")
                .args(["-TERM", "-x", "aw-qt"])
                .status()
                .await;
            for _ in 0..20 {
                if !self.is_running() {
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            Err("ActivityWatch did not quit, so tracking may still be running".to_string())
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            Err("Unsupported platform".to_string())
        }
    }

    async fn launch(&self) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            let Some(exe) = Self::windows_exe_candidates().into_iter().find(|p| p.is_file()) else {
                return Err("ActivityWatch (aw-qt.exe) not found".to_string());
            };
            tokio::process::Command::new(exe)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Could not launch ActivityWatch: {e}"))
        }
        #[cfg(target_os = "macos")]
        {
            let Some(app) = Self::macos_app_candidates().into_iter().find(|p| p.exists()) else {
                return Err("ActivityWatch.app not found in /Applications".to_string());
            };
            tokio::process::Command::new("open")
                .args(["-g", "-a"])
                .arg(app)
                .status()
                .await
                .map_err(|e| format!("Could not launch ActivityWatch: {e}"))?;
            Ok(())
        }
        #[cfg(target_os = "linux")]
        {
            let Some(bin) = Self::linux_binary_path() else {
                return Err("aw-qt not found on PATH".to_string());
            };
            tokio::process::Command::new(bin)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Could not launch ActivityWatch: {e}"))
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            Err("Unsupported platform".to_string())
        }
    }

    fn local_hostnames(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut push_unique = |candidate: &str| {
            let trimmed = candidate.trim();
            if !trimmed.is_empty()
                && !names.iter().any(|existing| existing.eq_ignore_ascii_case(trimmed))
            {
                names.push(trimmed.to_string());
            }
        };

        if let Ok(os_host) = hostname::get() {
            let s = os_host.to_string_lossy();
            push_unique(&s);
        }
        for key in ["COMPUTERNAME", "HOSTNAME"] {
            if let Ok(val) = std::env::var(key) {
                push_unique(&val);
            }
        }
        if let Ok(etc_host) = std::fs::read_to_string("/etc/hostname") {
            push_unique(&etc_host);
        }
        names
    }
}

#[derive(Debug, Default)]
struct InternalState {
    online: bool,
    loading: bool,
    paused: bool,
    transition_busy: bool,
    error_text: String,
    today_sec: f64,
    week_days: Vec<DayStat>,
    top_apps: Vec<AppStat>,
    updated_at: Option<DateTime<Utc>>,
    afk_bucket: String,
    window_bucket: String,
    afk_hostname: String,
}

pub struct WorkHoursModule {
    config: RwLock<WorkHoursConfig>,
    state: RwLock<InternalState>,
    op_lock: Mutex<()>,
    client: Client,
    controller: Arc<dyn ActivityWatchController>,
}

#[derive(Debug, Deserialize)]
struct BucketInfo {
    hostname: Option<String>,
    last_updated: Option<String>,
    created: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QueryResultItem {
    total: Option<f64>,
    apps: Option<Vec<QueryEvent>>,
}

#[derive(Debug, Deserialize)]
struct QueryEvent {
    duration: Option<f64>,
    data: Option<QueryEventData>,
}

#[derive(Debug, Deserialize)]
struct QueryEventData {
    app: Option<String>,
}

impl WorkHoursModule {
    pub fn schema() -> ModuleDescriptor {
        ModuleDescriptor {
            id: WORKHOURS_MODULE_ID.to_string(),
            display_name: "Work Hours".to_string(),
            description: "Track daily active time and top apps from ActivityWatch.".to_string(),
            supports_connection_test: true,
            schema: ConfigSchema {
                sections: vec![
                    ConfigSection {
                        id: "connection".to_string(),
                        title: "ActivityWatch Server".to_string(),
                        description: Some("Local or remote ActivityWatch REST API endpoint.".to_string()),
                        fields: vec![ConfigField {
                            key: "api_url".to_string(),
                            label: "API URL".to_string(),
                            description: None,
                            kind: FieldKind::Url { allow_empty: false },
                            default: FieldValue::String("http://localhost:5600".to_string()),
                            required: true,
                            placeholder: Some("http://localhost:5600".to_string()),
                        }],
                    },
                    ConfigSection {
                        id: "tracking".to_string(),
                        title: "Goals & Polling".to_string(),
                        description: None,
                        fields: vec![
                            ConfigField {
                                key: "daily_goal_hours".to_string(),
                                label: "Daily Goal".to_string(),
                                description: Some("Target active hours per workday.".to_string()),
                                kind: FieldKind::Int {
                                    min: 1,
                                    max: 16,
                                    unit: Some("hours".to_string()),
                                },
                                default: FieldValue::Int(8),
                                required: true,
                                placeholder: None,
                            },
                            ConfigField {
                                key: "refresh_interval_sec".to_string(),
                                label: "Refresh Interval".to_string(),
                                description: Some("Background poll frequency.".to_string()),
                                kind: FieldKind::Int {
                                    min: 15,
                                    max: 600,
                                    unit: Some("seconds".to_string()),
                                },
                                default: FieldValue::Int(60),
                                required: true,
                                placeholder: None,
                            },
                        ],
                    },
                    ConfigSection {
                        id: "aliases".to_string(),
                        title: "App Name Aliases".to_string(),
                        description: Some(
                            "Map raw process or bundle names to friendly labels before Top 5 aggregation."
                                .to_string(),
                        ),
                        fields: vec![ConfigField {
                            key: "app_aliases".to_string(),
                            label: "Aliases".to_string(),
                            description: None,
                            kind: FieldKind::KeyValueMap {
                                key_label: "Raw App".to_string(),
                                value_label: "Display Name".to_string(),
                                example_pairs: vec![
                                    ("Code".to_string(), "VS Code".to_string()),
                                    ("Google Chrome".to_string(), "Chrome".to_string()),
                                ],
                            },
                            default: FieldValue::Map(BTreeMap::new()),
                            required: false,
                            placeholder: None,
                        }],
                    },
                ],
            },
        }
    }

    pub fn new(config: WorkHoursConfig, controller: Arc<dyn ActivityWatchController>) -> Self {
        let client = build_safe_http_client().unwrap_or_else(|_| Client::new());
        Self {
            config: RwLock::new(config.normalized()),
            state: RwLock::new(InternalState {
                loading: true,
                ..InternalState::default()
            }),
            op_lock: Mutex::new(()),
            client,
            controller,
        }
    }

    pub fn update_config(&self, config: WorkHoursConfig) {
        let normalized = config.normalized();
        let mut cfg = self.config.write().expect("lock poisoned");
        let url_changed = cfg.api_url != normalized.api_url;
        *cfg = normalized;
        drop(cfg);
        if url_changed {
            let mut st = self.state.write().expect("lock poisoned");
            st.afk_bucket.clear();
            st.window_bucket.clear();
            st.afk_hostname.clear();
        }
    }

    pub fn config(&self) -> WorkHoursConfig {
        self.config.read().expect("lock poisoned").clone()
    }

    pub async fn test_connection(config: &WorkHoursConfig) -> ConnectionTestResult {
        let norm = config.normalized();
        if norm.api_url.is_empty() {
            return ConnectionTestResult {
                ok: false,
                message: "Invalid ActivityWatch URL".to_string(),
            };
        }
        let Ok(client) = build_safe_http_client() else {
            return ConnectionTestResult {
                ok: false,
                message: "Could not initialize HTTP client".to_string(),
            };
        };
        let url = format!("{}/api/0/buckets/", norm.api_url);
        match fetch_bounded_bytes(&client, Method::GET, &url, None, "application/json", None).await {
            Ok(bytes) => match serde_json::from_slice::<BTreeMap<String, BucketInfo>>(&bytes) {
                Ok(buckets) => {
                    let afk_count = buckets.keys().filter(|k| k.starts_with("aw-watcher-afk_")).count();
                    ConnectionTestResult {
                        ok: true,
                        message: format!("Connected ({afk_count} AFK bucket(s) found)"),
                    }
                }
                Err(_) => ConnectionTestResult {
                    ok: false,
                    message: "Server responded, but bucket JSON was unexpected".to_string(),
                },
            },
            Err(err) => ConnectionTestResult {
                ok: false,
                message: format!("Connection failed ({err})"),
            },
        }
    }

    pub async fn snapshot(&self) -> WorkHoursSnapshot {
        self.build_snapshot()
    }

    pub async fn poll_once(&self) -> WorkHoursSnapshot {
        let _guard = self.op_lock.lock().await;
        let cfg = self.config();
        let is_paused = self.state.read().expect("lock poisoned").paused;
        if is_paused {
            if self.controller.is_running() {
                self.state.write().expect("lock poisoned").paused = false;
            } else {
                return self.build_snapshot();
            }
        }

        if cfg.api_url.is_empty() {
            let mut st = self.state.write().expect("lock poisoned");
            st.online = false;
            st.loading = false;
            st.error_text = "Invalid ActivityWatch URL".to_string();
            return self.snapshot_from_parts(&cfg, &st);
        }

        let need_discovery = {
            let st = self.state.read().expect("lock poisoned");
            st.afk_bucket.is_empty() || st.window_bucket.is_empty()
        };

        if need_discovery && !self.discover_buckets(&cfg).await {
            return self.build_snapshot();
        }

        self.query_work_hours(&cfg).await;
        self.build_snapshot()
    }

    pub async fn pause(&self) -> WorkHoursSnapshot {
        let _guard = self.op_lock.lock().await;
        let cfg = self.config();
        let is_local = self.is_local_instance_for(&cfg, &self.state.read().expect("lock poisoned"));
        if !is_local {
            let mut st = self.state.write().expect("lock poisoned");
            st.error_text = "Pause is only allowed for local ActivityWatch instances".to_string();
            return self.snapshot_from_parts(&cfg, &st);
        }

        {
            let mut st = self.state.write().expect("lock poisoned");
            st.transition_busy = true;
        }

        let marker_recorded = self.send_pause_heartbeat(&cfg).await;
        let stop_res = self.controller.stop_all().await;

        let mut st = self.state.write().expect("lock poisoned");
        st.transition_busy = false;
        st.loading = false;
        match stop_res {
            Err(msg) => {
                st.error_text = msg;
            }
            Ok(()) => {
                st.paused = true;
                st.online = false;
                st.error_text = if marker_recorded {
                    String::new()
                } else {
                    "Paused, but the AFK marker was not recorded, so a quick resume may merge the pause into active time"
                        .to_string()
                };
            }
        }
        self.snapshot_from_parts(&cfg, &st)
    }

    pub async fn resume(&self) -> WorkHoursSnapshot {
        let _guard = self.op_lock.lock().await;
        let cfg = self.config();
        let is_local = self.is_local_instance_for(&cfg, &self.state.read().expect("lock poisoned"));
        if !is_local {
            let mut st = self.state.write().expect("lock poisoned");
            st.error_text = "Resume is only allowed for local ActivityWatch instances".to_string();
            return self.snapshot_from_parts(&cfg, &st);
        }

        {
            let mut st = self.state.write().expect("lock poisoned");
            st.transition_busy = true;
            st.paused = false;
            st.loading = true;
            st.error_text.clear();
            st.afk_bucket.clear();
            st.window_bucket.clear();
            st.afk_hostname.clear();
        }

        if !self.controller.is_running() {
            if let Err(err) = self.controller.launch().await {
                let mut st = self.state.write().expect("lock poisoned");
                st.loading = false;
                st.transition_busy = false;
                st.error_text = err;
                return self.snapshot_from_parts(&cfg, &st);
            }
        }

        for _ in 0..8 {
            if self.discover_buckets(&cfg).await {
                self.query_work_hours(&cfg).await;
                if self.state.read().expect("lock poisoned").online {
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        }

        let mut st = self.state.write().expect("lock poisoned");
        st.loading = false;
        st.transition_busy = false;
        self.snapshot_from_parts(&cfg, &st)
    }

    pub fn icon_state(&self) -> WorkHoursIconState {
        let cfg = self.config();
        let st = self.state.read().expect("lock poisoned");
        let goal_sec = cfg.daily_goal_sec();
        let progress = if goal_sec > 0.0 {
            (st.today_sec / goal_sec).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        WorkHoursIconState {
            progress,
            goal_met: st.online && st.today_sec >= goal_sec,
            paused: st.paused,
            online: st.online,
        }
    }

    async fn discover_buckets(&self, cfg: &WorkHoursConfig) -> bool {
        let url = format!("{}/api/0/buckets/", cfg.api_url);
        let Ok(bytes) =
            fetch_bounded_bytes(&self.client, Method::GET, &url, None, "application/json", None)
                .await
        else {
            let mut st = self.state.write().expect("lock poisoned");
            st.online = false;
            st.loading = false;
            st.error_text = format!("ActivityWatch server unreachable at {}", cfg.api_url);
            return false;
        };

        let Ok(buckets) = serde_json::from_slice::<BTreeMap<String, BucketInfo>>(&bytes) else {
            let mut st = self.state.write().expect("lock poisoned");
            st.online = false;
            st.loading = false;
            st.error_text = format!("ActivityWatch server unreachable at {}", cfg.api_url);
            return false;
        };

        let mut best_afk: Option<(String, i64, String)> = None;
        for (key, info) in &buckets {
            if !key.starts_with("aw-watcher-afk_") {
                continue;
            }
            let ts = parse_iso_millis(info.last_updated.as_deref().or(info.created.as_deref()));
            let hostname = info.hostname.clone().unwrap_or_default();
            if best_afk
                .as_ref()
                .map(|(_, prev_ts, _)| ts > *prev_ts)
                .unwrap_or(true)
            {
                best_afk = Some((key.clone(), ts, hostname));
            }
        }

        let Some((found_afk, _, afk_host)) = best_afk else {
            let mut st = self.state.write().expect("lock poisoned");
            st.online = false;
            st.loading = false;
            st.error_text = "No AFK watcher bucket found".to_string();
            return false;
        };

        let found_win = buckets
            .iter()
            .find(|(key, info)| {
                key.starts_with("aw-watcher-window_")
                    && info.hostname.as_deref() == Some(afk_host.as_str())
            })
            .map(|(k, _)| k.clone())
            .unwrap_or_default();

        let mut st = self.state.write().expect("lock poisoned");
        st.afk_bucket = found_afk;
        st.window_bucket = found_win;
        st.afk_hostname = afk_host;
        true
    }

    async fn query_work_hours(&self, cfg: &WorkHoursConfig) {
        let (afk_bucket, window_bucket) = {
            let st = self.state.read().expect("lock poisoned");
            (st.afk_bucket.clone(), st.window_bucket.clone())
        };
        if afk_bucket.is_empty() {
            return;
        }

        let (periods, meta) = build_timeperiods();
        let mut query_lines = vec![
            format!("afk = query_bucket(\"{afk_bucket}\");"),
            "not_afk = filter_keyvals(afk, \"status\", [\"not-afk\"]);".to_string(),
        ];
        if !window_bucket.is_empty() {
            query_lines.push(format!("win = query_bucket(\"{window_bucket}\");"));
            query_lines.push("win = filter_period_intersect(win, not_afk);".to_string());
            query_lines.push("by_app = merge_events_by_keys(win, [\"app\"]);".to_string());
            query_lines.push("by_app = sort_by_duration(by_app);".to_string());
            query_lines.push(
                "RETURN = {\"total\": sum_durations(not_afk), \"apps\": limit_events(by_app, 16)};"
                    .to_string(),
            );
        } else {
            query_lines.push("RETURN = {\"total\": sum_durations(not_afk), \"apps\": []};".to_string());
        }

        let url = format!("{}/api/0/query/", cfg.api_url);
        let body = json!({
            "timeperiods": periods,
            "query": query_lines,
        });

        let res = fetch_bounded_bytes(
            &self.client,
            Method::POST,
            &url,
            None,
            "application/json",
            Some(body),
        )
        .await;

        let bytes = match res {
            Ok(b) => b,
            Err(err) => {
                let mut st = self.state.write().expect("lock poisoned");
                if matches!(err, crate::net::FetchError::HttpStatus(_)) {
                    st.afk_bucket.clear();
                    st.window_bucket.clear();
                    st.afk_hostname.clear();
                }
                st.online = false;
                st.loading = false;
                st.error_text = match err {
                    crate::net::FetchError::HttpStatus(code) => {
                        format!("Query failed (HTTP {code})")
                    }
                    _ => format!("ActivityWatch server unreachable at {}", cfg.api_url),
                };
                return;
            }
        };

        let Ok(items) = serde_json::from_slice::<Vec<QueryResultItem>>(&bytes) else {
            let mut st = self.state.write().expect("lock poisoned");
            st.online = false;
            st.loading = false;
            st.error_text = format!("ActivityWatch server unreachable at {}", cfg.api_url);
            return;
        };

        if items.is_empty() {
            return;
        }

        let mut days = Vec::with_capacity(items.len());
        for (idx, item) in items.iter().enumerate() {
            let (label, date_label, is_today) = meta
                .get(idx)
                .cloned()
                .unwrap_or_else(|| (String::new(), String::new(), false));
            days.push(DayStat {
                id: idx,
                label,
                date_label,
                seconds: sanitize_duration(item.total.unwrap_or(0.0)),
                is_today,
            });
        }

        let last = &items[items.len() - 1];
        let today_sec = sanitize_duration(last.total.unwrap_or(0.0));
        let top_apps = aggregate_top_apps(last.apps.as_deref().unwrap_or(&[]), &cfg.app_aliases);

        let mut st = self.state.write().expect("lock poisoned");
        st.week_days = days;
        st.today_sec = today_sec;
        st.top_apps = top_apps;
        st.online = true;
        st.loading = false;
        st.error_text.clear();
        st.updated_at = Some(Utc::now());
    }

    async fn send_pause_heartbeat(&self, cfg: &WorkHoursConfig) -> bool {
        let (online, afk_bucket) = {
            let st = self.state.read().expect("lock poisoned");
            (st.online, st.afk_bucket.clone())
        };
        if !online || afk_bucket.is_empty() {
            return false;
        }
        let encoded_bucket = encode_path_segment(&afk_bucket);
        let url = format!(
            "{}/api/0/buckets/{}/heartbeat?pulsetime=1",
            cfg.api_url, encoded_bucket
        );
        let payload = json!({
            "timestamp": Utc::now().to_rfc3339(),
            "duration": 0,
            "data": { "status": "afk" }
        });
        fetch_bounded_bytes(
            &self.client,
            Method::POST,
            &url,
            None,
            "application/json",
            Some(payload),
        )
        .await
        .is_ok()
    }

    fn is_local_instance_for(&self, cfg: &WorkHoursConfig, st: &InternalState) -> bool {
        let Ok(parsed) = Url::parse(&cfg.api_url) else {
            return false;
        };
        let Some(host) = parsed.host_str() else {
            return false;
        };
        if !is_canonical_loopback_host(host) {
            return false;
        }
        if st.afk_hostname.is_empty() {
            return true;
        }
        let target = normalize_hostname(&st.afk_hostname);
        if target.is_empty() {
            return false;
        }
        self.controller
            .local_hostnames()
            .into_iter()
            .any(|local| normalize_hostname(&local) == target)
    }

    fn build_snapshot(&self) -> WorkHoursSnapshot {
        let cfg = self.config();
        let st = self.state.read().expect("lock poisoned");
        self.snapshot_from_parts(&cfg, &st)
    }

    fn snapshot_from_parts(&self, cfg: &WorkHoursConfig, st: &InternalState) -> WorkHoursSnapshot {
        let has_stats = st.online || (st.paused && st.updated_at.is_some());
        let goal_sec = cfg.daily_goal_sec();
        let today_progress = if goal_sec > 0.0 {
            (st.today_sec / goal_sec).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let today_percent = if goal_sec > 0.0 && st.today_sec.is_finite() {
            let pct = (st.today_sec / goal_sec * 100.0).round();
            if pct.abs() > 9_007_199_254_740_992.0 {
                0
            } else {
                pct as i64
            }
        } else {
            0
        };

        let week_total_sec: f64 = st.week_days.iter().map(|d| d.seconds).sum();
        let active_days: Vec<f64> = st
            .week_days
            .iter()
            .filter(|d| d.seconds > 60.0)
            .map(|d| d.seconds)
            .collect();
        let week_avg_sec = if active_days.is_empty() {
            0.0
        } else {
            active_days.iter().sum::<f64>() / active_days.len() as f64
        };
        let week_peak_sec = st
            .week_days
            .iter()
            .map(|d| d.seconds)
            .fold(0.0_f64, f64::max);
        let week_max_sec = goal_sec.max(week_peak_sec);
        let top_app_max_sec = st
            .top_apps
            .first()
            .map(|a| a.seconds.max(1.0))
            .unwrap_or(1.0);

        let is_local_instance = self.is_local_instance_for(cfg, st);
        let running = self.controller.is_running();
        let installed = self.controller.is_installed();
        let can_control = is_local_instance && (installed || running);
        let primary_action_is_resume = !running && (st.paused || !st.online);

        WorkHoursSnapshot {
            online: st.online,
            loading: st.loading,
            paused: st.paused,
            transition_busy: st.transition_busy,
            has_stats,
            error_text: st.error_text.clone(),
            today_sec: st.today_sec,
            daily_goal_hours: cfg.daily_goal_hours,
            today_progress,
            today_percent,
            goal_met: st.online && st.today_sec >= goal_sec,
            week_total_sec,
            week_avg_sec,
            week_peak_sec,
            week_max_sec,
            top_app_max_sec,
            week_days: st.week_days.clone(),
            top_apps: st.top_apps.clone(),
            updated_at_iso: st.updated_at.map(|d| d.to_rfc3339()),
            is_local_instance,
            can_control_activitywatch: can_control,
            primary_action_is_resume,
            api_url: cfg.api_url.clone(),
        }
    }
}

#[async_trait]
impl TrayModule for WorkHoursModule {
    fn descriptor(&self) -> ModuleDescriptor {
        Self::schema()
    }

    async fn refresh(&self) -> ModuleSnapshot {
        let snap = self.poll_once().await;
        ModuleSnapshot {
            module_id: WORKHOURS_MODULE_ID.to_string(),
            payload: serde_json::to_value(snap).unwrap_or(Value::Null),
        }
    }

    async fn invoke_action(&self, action_id: &str) -> ModuleActionResult {
        match action_id {
            "refresh" => {
                self.poll_once().await;
                ModuleActionResult {
                    ok: true,
                    message: None,
                }
            }
            "toggle_pause" => {
                let snap = self.build_snapshot();
                if !snap.can_control_activitywatch || snap.transition_busy {
                    return ModuleActionResult {
                        ok: false,
                        message: Some("ActivityWatch cannot be controlled on this endpoint".to_string()),
                    };
                }
                let res = if snap.primary_action_is_resume {
                    self.resume().await
                } else {
                    self.pause().await
                };
                ModuleActionResult {
                    ok: res.error_text.is_empty() || res.paused || res.online,
                    message: (!res.error_text.is_empty()).then_some(res.error_text),
                }
            }
            _ => ModuleActionResult {
                ok: false,
                message: Some(format!("Unknown action: {action_id}")),
            },
        }
    }

    async fn set_view_open(&self, _open: bool) {}

    fn tray_presentation(&self) -> TrayPresentation {
        let cfg = self.config();
        let snap = self.build_snapshot();

        let macos_title = if snap.paused {
            if snap.updated_at_iso.is_some() {
                format_duration_short(snap.today_sec)
            } else {
                "Paused".to_string()
            }
        } else if snap.online {
            format_duration_short(snap.today_sec)
        } else {
            "--".to_string()
        };

        let linux_summary = if snap.paused {
            if snap.updated_at_iso.is_some() {
                format!(
                    "Paused · {} ({}%)",
                    format_duration_full(snap.today_sec),
                    snap.today_percent
                )
            } else {
                "Work Hours: Paused".to_string()
            }
        } else if snap.online {
            format!(
                "Today: {} ({}% of {}h)",
                format_duration_full(snap.today_sec),
                snap.today_percent,
                cfg.daily_goal_hours
            )
        } else {
            "Work Hours: Offline".to_string()
        };

        let tooltip = if snap.paused {
            let mut lines = vec!["Work Hours: Tracking paused".to_string()];
            if !snap.error_text.is_empty() {
                lines.push(snap.error_text.clone());
            }
            if snap.updated_at_iso.is_some() {
                lines.push(format!(
                    "Today: {} ({}% of {}h goal)",
                    format_duration_full(snap.today_sec),
                    snap.today_percent,
                    cfg.daily_goal_hours
                ));
            }
            lines.join("\n")
        } else if !snap.online {
            "Work Hours: ActivityWatch offline".to_string()
        } else {
            let mut lines = vec![format!(
                "Today: {} ({}% of {}h goal)",
                format_duration_full(snap.today_sec),
                snap.today_percent,
                cfg.daily_goal_hours
            )];
            if snap.week_avg_sec > 0.0 {
                lines.push(format!("7-day avg: {}", format_duration_full(snap.week_avg_sec)));
            }
            lines.join("\n")
        };

        let mut menu_items = Vec::new();
        if snap.can_control_activitywatch {
            menu_items.push(TrayMenuItem {
                action_id: "toggle_pause".to_string(),
                label: if snap.primary_action_is_resume {
                    "Resume Tracking".to_string()
                } else {
                    "Pause Tracking".to_string()
                },
                enabled: !snap.transition_busy,
            });
        }
        menu_items.push(TrayMenuItem {
            action_id: "open_dashboard".to_string(),
            label: "Open ActivityWatch".to_string(),
            enabled: !snap.paused,
        });
        menu_items.push(TrayMenuItem {
            action_id: "refresh".to_string(),
            label: "Refresh".to_string(),
            enabled: !snap.transition_busy,
        });

        TrayPresentation {
            macos_title,
            linux_summary,
            tooltip,
            menu_items,
        }
    }
}

fn normalize_hostname(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    lower.strip_suffix(".local").unwrap_or(&lower).to_string()
}

fn parse_iso_millis(raw: Option<&str>) -> i64 {
    raw.and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

fn sanitize_duration(sec: f64) -> f64 {
    if sec.is_finite() && sec > 0.0 {
        sec.min(9_007_199_254_740_992.0)
    } else {
        0.0
    }
}

fn clamp_duration_secs(sec: f64) -> u64 {
    sanitize_duration(sec).round() as u64
}

pub fn format_duration_full(sec: f64) -> String {
    let s = clamp_duration_secs(sec);
    let h = s / 3600;
    let m = (s % 3600) / 60;
    if h > 0 && m > 0 {
        format!("{h}h {m}m")
    } else if h > 0 {
        format!("{h}h")
    } else {
        format!("{m}m")
    }
}

pub fn format_duration_short(sec: f64) -> String {
    let s = clamp_duration_secs(sec);
    let h = s / 3600;
    let m = (s % 3600) / 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else {
        format!("{m}m")
    }
}

fn resolve_app_alias(raw: &str, aliases: &BTreeMap<String, String>) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Unknown".to_string();
    }
    if let Some(exact) = aliases.get(trimmed) {
        return exact.clone();
    }
    let lower = trimmed.to_ascii_lowercase();
    for (k, v) in aliases {
        if k.to_ascii_lowercase() == lower {
            return v.clone();
        }
    }
    if let Some(stripped) = lower.strip_suffix(".exe") {
        for (k, v) in aliases {
            let k_lower = k.to_ascii_lowercase();
            let k_stripped = k_lower.strip_suffix(".exe").unwrap_or(&k_lower);
            if k_stripped == stripped {
                return v.clone();
            }
        }
    }
    trimmed.to_string()
}

fn aggregate_top_apps(events: &[QueryEvent], aliases: &BTreeMap<String, String>) -> Vec<AppStat> {
    let mut merged: BTreeMap<String, (String, f64)> = BTreeMap::new();
    for ev in events {
        let dur = sanitize_duration(ev.duration.unwrap_or(0.0));
        if dur <= 0.0 {
            continue;
        }
        let raw = ev
            .data
            .as_ref()
            .and_then(|d| d.app.as_deref())
            .unwrap_or("");
        let display = resolve_app_alias(raw, aliases);
        let entry = merged
            .entry(display)
            .or_insert_with(|| (raw.trim().to_string(), 0.0));
        entry.1 += dur;
    }

    let mut list: Vec<AppStat> = merged
        .into_iter()
        .filter(|(_, (_, secs))| *secs >= 30.0)
        .map(|(name, (raw_app, seconds))| AppStat {
            id: name.clone(),
            name,
            raw_app,
            seconds,
        })
        .collect();

    list.sort_by(|a, b| {
        b.seconds
            .total_cmp(&a.seconds)
            .then_with(|| a.name.cmp(&b.name))
    });
    list.truncate(5);
    list
}

fn resolve_day_start<Tz: TimeZone>(
    tz: &Tz,
    day: chrono::NaiveDate,
    fallback: DateTime<Tz>,
) -> DateTime<Tz> {
    let naive_mid = day.and_time(NaiveTime::MIN);
    if let Some(dt) = tz.from_local_datetime(&naive_mid).earliest() {
        return dt;
    }
    for mins in (15..=240).step_by(15) {
        let candidate = naive_mid + ChronoDuration::minutes(mins);
        if let Some(dt) = tz.from_local_datetime(&candidate).earliest() {
            return dt;
        }
    }
    fallback
}

fn build_timeperiods() -> (Vec<String>, Vec<(String, String, bool)>) {
    let now = Local::now();
    let today = now.date_naive();
    let mut periods = Vec::with_capacity(7);
    let mut meta = Vec::with_capacity(7);

    for offset in (0..=6_i64).rev() {
        let day = today - ChronoDuration::days(offset);
        let start_local = resolve_day_start(&Local, day, now);
        let end_local = if offset == 0 {
            now
        } else {
            resolve_day_start(&Local, day + ChronoDuration::days(1), now)
        };
        periods.push(format!(
            "{}/{}",
            start_local.to_rfc3339(),
            end_local.to_rfc3339()
        ));
        meta.push((
            start_local.format("%a").to_string(),
            start_local.format("%a %-d %b").to_string(),
            offset == 0,
        ));
    }
    (periods, meta)
}

#[cfg(test)]
mod tests {
    use super::resolve_day_start;
    use chrono::{FixedOffset, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

    #[derive(Clone, Copy)]
    struct MidnightGapTz {
        gap_day: NaiveDate,
    }

    impl TimeZone for MidnightGapTz {
        type Offset = FixedOffset;

        fn from_offset(_offset: &Self::Offset) -> Self {
            Self {
                gap_day: NaiveDate::from_ymd_opt(2026, 3, 22).unwrap(),
            }
        }

        fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<Self::Offset> {
            let secs = if *local >= self.gap_day { 3600 } else { 0 };
            LocalResult::Single(FixedOffset::east_opt(secs).unwrap())
        }

        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<Self::Offset> {
            if local.date() == self.gap_day && local.time() < NaiveTime::from_hms_opt(1, 0, 0).unwrap() {
                return LocalResult::None;
            }
            let secs = if local.date() >= self.gap_day { 3600 } else { 0 };
            LocalResult::Single(FixedOffset::east_opt(secs).unwrap())
        }

        fn offset_from_utc_date(&self, utc: &chrono::NaiveDate) -> Self::Offset {
            FixedOffset::east_opt(if *utc >= self.gap_day { 3600 } else { 0 }).unwrap()
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> Self::Offset {
            FixedOffset::east_opt(if utc.date() >= self.gap_day { 3600 } else { 0 }).unwrap()
        }
    }

    #[test]
    fn resolve_day_start_handles_dst_midnight_gap_without_inverting() {
        let gap_day = NaiveDate::from_ymd_opt(2026, 3, 22).unwrap();
        let tz = MidnightGapTz { gap_day };
        let later_same_day = tz
            .from_local_datetime(&gap_day.and_hms_opt(12, 0, 0).unwrap())
            .single()
            .unwrap();
        let start = resolve_day_start(&tz, gap_day, later_same_day);
        assert_eq!(start.naive_local().date(), gap_day);
        assert_eq!(start.naive_local().time(), NaiveTime::from_hms_opt(1, 0, 0).unwrap());
        assert!(start < later_same_day);
    }
}
