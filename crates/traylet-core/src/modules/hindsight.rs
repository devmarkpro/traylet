use crate::icon::{HindsightBadgeStatus, HindsightIconState};
use crate::module::{
    ConnectionTestResult, ModuleActionResult, ModuleSnapshot, TrayMenuItem, TrayModule,
    TrayPresentation,
};
use crate::net::{
    build_safe_http_client, clean_token, encode_path_segment, fetch_bounded_bytes,
    normalize_base_url, token_allowed_for_url, FetchError,
};
use crate::schema::{
    ConfigField, ConfigSchema, ConfigSection, FieldKind, FieldValue, ModuleDescriptor,
};
use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;
use tokio::sync::Mutex;

pub const HINDSIGHT_MODULE_ID: &str = "hindsight";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HindsightConfig {
    pub enabled: bool,
    pub api_url: String,
    pub dashboard_url: String,
    pub token_file: String,
    pub refresh_interval_sec: u64,
    pub show_queue_count: bool,
    pub check_for_updates: bool,
}

impl Default for HindsightConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            api_url: "http://127.0.0.1:8888".to_string(),
            dashboard_url: "http://127.0.0.1:9999".to_string(),
            token_file: String::new(),
            refresh_interval_sec: 30,
            show_queue_count: true,
            check_for_updates: true,
        }
    }
}

impl HindsightConfig {
    pub fn normalized(&self) -> Self {
        Self {
            enabled: self.enabled,
            api_url: normalize_base_url(&self.api_url),
            dashboard_url: normalize_base_url(&self.dashboard_url),
            token_file: self.token_file.trim().to_string(),
            refresh_interval_sec: self.refresh_interval_sec.clamp(10, 3600),
            show_queue_count: self.show_queue_count,
            check_for_updates: self.check_for_updates,
        }
    }

    pub fn resolve_token(&self) -> (String, bool) {
        let env_file = std::env::var("HINDSIGHT_API_TOKEN_FILE").ok();
        let file_path = if !self.token_file.is_empty() {
            Some(self.token_file.as_str())
        } else {
            env_file.as_deref().map(str::trim).filter(|s| !s.is_empty())
        };

        if let Some(raw_path) = file_path {
            let expanded = expand_tilde(raw_path);
            let Ok(text) = fs::read_to_string(&expanded) else {
                return (String::new(), true);
            };
            return (clean_token(&text), false);
        }

        let inline = std::env::var("HINDSIGHT_API_TOKEN").unwrap_or_default();
        (clean_token(&inline), false)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Loading,
    Offline,
    Unauthorized,
    Degraded,
    Failed,
    Busy,
    Idle,
}

impl ServerStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Loading => "Checking...",
            Self::Offline => "Offline",
            Self::Unauthorized => "Unauthorized",
            Self::Degraded => "Degraded",
            Self::Failed => "Attention",
            Self::Busy => "Busy",
            Self::Idle => "Healthy",
        }
    }

    pub fn is_online(self) -> bool {
        matches!(self, Self::Degraded | Self::Failed | Self::Busy | Self::Idle)
    }

    pub fn is_alarming(self) -> bool {
        matches!(self, Self::Failed | Self::Degraded | Self::Unauthorized)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthState {
    pub healthy: bool,
    pub database_ok: bool,
    pub pool_in_use: u64,
    pub pool_max: u64,
    pub pool_waiting: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BankRowModel {
    pub id: String,
    pub name: String,
    pub memories: u64,
    pub observations: u64,
    pub documents: u64,
    pub pending: u64,
    pub processing: u64,
    pub failed: u64,
    pub pending_consolidation: u64,
    pub failed_consolidation: u64,
    pub last_write_at_iso: Option<String>,
    pub stats_ok: bool,
    pub has_failures: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TotalsModel {
    pub banks: u64,
    pub banks_listed: u64,
    pub memories: u64,
    pub observations: u64,
    pub documents: u64,
    pub pending: u64,
    pub processing: u64,
    pub failed: u64,
    pub pending_consolidation: u64,
    pub failed_consolidation: u64,
    pub stats_complete: bool,
    pub last_write_at_iso: Option<String>,
}

impl Default for TotalsModel {
    fn default() -> Self {
        Self {
            banks: 0,
            banks_listed: 0,
            memories: 0,
            observations: 0,
            documents: 0,
            pending: 0,
            processing: 0,
            failed: 0,
            pending_consolidation: 0,
            failed_consolidation: 0,
            stats_complete: true,
            last_write_at_iso: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MetricsModel {
    pub available: bool,
    pub llm_calls: u64,
    pub llm_failures: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub rss_bytes: f64,
    pub started_at_iso: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryDay {
    pub id: String,
    pub short_label: String,
    pub full_label: String,
    pub facts: u64,
    pub observations: u64,
    pub memories: u64,
    pub tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub calls: u64,
    pub errors: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryModel {
    pub days: Vec<HistoryDay>,
    pub facts: u64,
    pub observations: u64,
    pub memories: u64,
    pub tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub calls: u64,
    pub errors: u64,
    pub max_memories: u64,
    pub max_tokens: u64,
    pub memory_available: bool,
    pub llm_available: bool,
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunningOperation {
    pub id: String,
    pub bank: String,
    pub label: String,
    pub stage: String,
    pub processed: u64,
    pub total: u64,
    pub started_at_iso: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HindsightSnapshot {
    pub loaded: bool,
    pub loading: bool,
    pub reachable: bool,
    pub status: ServerStatus,
    pub status_label: String,
    pub is_online: bool,
    pub is_alarming: bool,
    pub meta_text: String,
    pub error_code: String,
    pub health: HealthState,
    pub api_version: String,
    pub llm_trace_enabled: bool,
    pub banks: Vec<BankRowModel>,
    pub totals: TotalsModel,
    pub metrics: MetricsModel,
    pub history: HistoryModel,
    pub running: Vec<RunningOperation>,
    pub latest_release: Option<ReleaseInfo>,
    pub update_available: bool,
    pub updated_at_iso: Option<String>,
    pub dashboard_url: String,
    pub show_queue_count: bool,
}

#[derive(Debug, Deserialize)]
struct HealthResponse {
    status: Option<String>,
    database: Option<String>,
    db_pool_in_use: Option<i64>,
    db_pool_max: Option<i64>,
    db_pool_waiting: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct VersionResponse {
    api_version: Option<String>,
    features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Deserialize)]
struct BanksListResponse {
    banks: Option<Vec<BankListItem>>,
}

#[derive(Debug, Deserialize)]
struct BankListItem {
    bank_id: Option<String>,
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BankStatsResponse {
    total_nodes: Option<i64>,
    total_observations: Option<i64>,
    total_documents: Option<i64>,
    pending_operations: Option<i64>,
    failed_operations: Option<i64>,
    pending_consolidation: Option<i64>,
    failed_consolidation: Option<i64>,
    operations_by_status: Option<HashMap<String, i64>>,
    last_memory_write_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct MemoryTimeseriesResponse {
    buckets: Option<Vec<MemoryBucket>>,
}

#[derive(Debug, Clone, Deserialize)]
struct MemoryBucket {
    time: Option<String>,
    world: Option<i64>,
    experience: Option<i64>,
    observation: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
struct LlmStatsResponse {
    buckets: Option<Vec<LlmBucket>>,
}

#[derive(Debug, Clone, Deserialize)]
struct LlmBucket {
    time: Option<String>,
    total: Option<i64>,
    statuses: Option<HashMap<String, i64>>,
    tokens: Option<LlmTokens>,
}

#[derive(Debug, Clone, Deserialize)]
struct LlmTokens {
    input: Option<i64>,
    output: Option<i64>,
    total: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct OperationsResponse {
    operations: Option<Vec<OperationItem>>,
}

#[derive(Debug, Deserialize)]
struct OperationItem {
    operation_id: Option<String>,
    status: Option<String>,
    operation_type: Option<String>,
    started_at: Option<String>,
    progress: Option<OperationProgress>,
}

#[derive(Debug, Deserialize)]
struct OperationProgress {
    stage: Option<String>,
    processed: Option<i64>,
    total: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct GitHubReleaseResponse {
    tag_name: Option<String>,
    draft: Option<bool>,
    prerelease: Option<bool>,
}

#[derive(Debug, Default)]
struct InternalState {
    loaded: bool,
    loading: bool,
    reachable: bool,
    error_code: String,
    health: HealthState,
    api_version: String,
    llm_trace_enabled: bool,
    banks: Vec<BankRowModel>,
    totals: TotalsModel,
    metrics: MetricsModel,
    history: HistoryModel,
    running: Vec<RunningOperation>,
    latest_release: Option<ReleaseInfo>,
    updated_at: Option<DateTime<Utc>>,
    view_open: bool,
    memory_history_cache: HashMap<String, (DateTime<Utc>, MemoryTimeseriesResponse)>,
    llm_history_cache: HashMap<String, (DateTime<Utc>, LlmStatsResponse)>,
    history_at: Option<DateTime<Utc>>,
    history_bank_key: String,
    last_update_check: Option<DateTime<Utc>>,
}

pub struct HindsightModule {
    config: RwLock<HindsightConfig>,
    state: RwLock<InternalState>,
    poll_lock: Mutex<()>,
    client: Client,
}

impl HindsightModule {
    pub fn schema() -> ModuleDescriptor {
        ModuleDescriptor {
            id: HINDSIGHT_MODULE_ID.to_string(),
            display_name: "Hindsight Monitor".to_string(),
            description: "Monitor Hindsight banks, operations, LLM token usage, and server health."
                .to_string(),
            supports_connection_test: true,
            schema: ConfigSchema {
                sections: vec![
                    ConfigSection {
                        id: "endpoints".to_string(),
                        title: "Server Endpoints".to_string(),
                        description: Some(
                            "API and Control Plane URLs. Bearer tokens are only sent over HTTPS or loopback."
                                .to_string(),
                        ),
                        fields: vec![
                            ConfigField {
                                key: "api_url".to_string(),
                                label: "API URL".to_string(),
                                description: None,
                                kind: FieldKind::Url { allow_empty: false },
                                default: FieldValue::String("http://127.0.0.1:8888".to_string()),
                                required: true,
                                placeholder: Some("http://127.0.0.1:8888".to_string()),
                            },
                            ConfigField {
                                key: "dashboard_url".to_string(),
                                label: "Control Plane URL".to_string(),
                                description: Some("Leave blank to hide dashboard links.".to_string()),
                                kind: FieldKind::Url { allow_empty: true },
                                default: FieldValue::String("http://127.0.0.1:9999".to_string()),
                                required: false,
                                placeholder: Some("http://127.0.0.1:9999".to_string()),
                            },
                            ConfigField {
                                key: "token_file".to_string(),
                                label: "Bearer Token File".to_string(),
                                description: Some(
                                    "Optional path to a file containing your API key (never stored inline)."
                                        .to_string(),
                                ),
                                kind: FieldKind::FilePath {
                                    hint: Some("Select token file".to_string()),
                                },
                                default: FieldValue::String(String::new()),
                                required: false,
                                placeholder: Some("~/.config/hindsight/token".to_string()),
                            },
                        ],
                    },
                    ConfigSection {
                        id: "behavior".to_string(),
                        title: "Polling & Display".to_string(),
                        description: None,
                        fields: vec![
                            ConfigField {
                                key: "refresh_interval_sec".to_string(),
                                label: "Background Refresh".to_string(),
                                description: Some(
                                    "Polls every 5s while the view is open.".to_string(),
                                ),
                                kind: FieldKind::Int {
                                    min: 10,
                                    max: 3600,
                                    unit: Some("seconds".to_string()),
                                },
                                default: FieldValue::Int(30),
                                required: true,
                                placeholder: None,
                            },
                            ConfigField {
                                key: "show_queue_count".to_string(),
                                label: "Show Queue Badge".to_string(),
                                description: Some(
                                    "Show queued operation count in the tray indicator."
                                        .to_string(),
                                ),
                                kind: FieldKind::Bool,
                                default: FieldValue::Bool(true),
                                required: false,
                                placeholder: None,
                            },
                            ConfigField {
                                key: "check_for_updates".to_string(),
                                label: "Check for Updates".to_string(),
                                description: Some(
                                    "Daily check against Hindsight GitHub releases.".to_string(),
                                ),
                                kind: FieldKind::Bool,
                                default: FieldValue::Bool(true),
                                required: false,
                                placeholder: None,
                            },
                        ],
                    },
                ],
            },
        }
    }

    pub fn new(config: HindsightConfig) -> Self {
        let client = build_safe_http_client().unwrap_or_else(|_| Client::new());
        Self {
            config: RwLock::new(config.normalized()),
            state: RwLock::new(InternalState::default()),
            poll_lock: Mutex::new(()),
            client,
        }
    }

    pub fn update_config(&self, config: HindsightConfig) {
        let normalized = config.normalized();
        let mut cfg = self.config.write().expect("lock poisoned");
        let endpoint_changed = cfg.api_url != normalized.api_url;
        *cfg = normalized;
        drop(cfg);
        if endpoint_changed {
            let mut st = self.state.write().expect("lock poisoned");
            reset_insights(&mut st);
        }
    }

    pub fn config(&self) -> HindsightConfig {
        self.config.read().expect("lock poisoned").clone()
    }

    pub fn poll_interval_secs(&self) -> u64 {
        let view_open = self.state.read().expect("lock poisoned").view_open;
        if view_open {
            5
        } else {
            self.config().refresh_interval_sec
        }
    }

    pub async fn set_view_open(&self, open: bool) {
        self.state.write().expect("lock poisoned").view_open = open;
    }

    pub async fn snapshot(&self) -> HindsightSnapshot {
        self.build_snapshot()
    }

    pub async fn test_connection(config: &HindsightConfig) -> ConnectionTestResult {
        let norm = config.normalized();
        if norm.api_url.is_empty() {
            return ConnectionTestResult {
                ok: false,
                message: "Invalid Hindsight API URL".to_string(),
            };
        }
        let (token, unreadable) = norm.resolve_token();
        if unreadable {
            return ConnectionTestResult {
                ok: false,
                message: "Token file could not be read".to_string(),
            };
        }
        if !token.is_empty() && !token_allowed_for_url(&norm.api_url) {
            return ConnectionTestResult {
                ok: false,
                message: "Refusing to send API key over non-local HTTP".to_string(),
            };
        }
        let Ok(client) = build_safe_http_client() else {
            return ConnectionTestResult {
                ok: false,
                message: "Could not initialize HTTP client".to_string(),
            };
        };
        let url = format!("{}/health", norm.api_url);
        let tok = (!token.is_empty()).then_some(token.as_str());
        match fetch_bounded_bytes(&client, Method::GET, &url, tok, "application/json", None).await {
            Ok(bytes) => {
                if let Ok(h) = serde_json::from_slice::<HealthResponse>(&bytes) {
                    let st = h.status.unwrap_or_else(|| "unknown".to_string());
                    let db = h.database.unwrap_or_else(|| "unknown".to_string());
                    ConnectionTestResult {
                        ok: st == "healthy" && db == "connected",
                        message: format!("Server status: {st}, database: {db}"),
                    }
                } else {
                    ConnectionTestResult {
                        ok: true,
                        message: "Connected to Hindsight API".to_string(),
                    }
                }
            }
            Err(err) => ConnectionTestResult {
                ok: false,
                message: format!("Connection failed ({})", err.code()),
            },
        }
    }

    pub async fn poll_once(&self, include_metrics: bool) -> HindsightSnapshot {
        self.poll_once_at(include_metrics, Utc::now()).await
    }

    pub async fn poll_once_at(
        &self,
        include_metrics: bool,
        now: DateTime<Utc>,
    ) -> HindsightSnapshot {
        let _guard = self.poll_lock.lock().await;
        let cfg = self.config();

        if cfg.api_url.is_empty() {
            let mut st = self.state.write().expect("lock poisoned");
            st.loaded = true;
            st.loading = false;
            st.reachable = false;
            st.error_code = "invalid-url".to_string();
            return self.snapshot_from_parts(&cfg, &st);
        }

        let (token, _) = cfg.resolve_token();
        if !token.is_empty() && !token_allowed_for_url(&cfg.api_url) {
            let mut st = self.state.write().expect("lock poisoned");
            st.loaded = true;
            st.loading = false;
            st.reachable = false;
            st.error_code = "insecure-url".to_string();
            return self.snapshot_from_parts(&cfg, &st);
        }

        self.state.write().expect("lock poisoned").loading = true;
        let tok = (!token.is_empty()).then_some(token.as_str());

        // 1. /health first
        let health_res = self.fetch(&cfg.api_url, "/health", tok, "application/json").await;
        let health_bytes = match health_res {
            Ok(b) => b,
            Err(err) => {
                let code = err.code();
                let mut st = self.state.write().expect("lock poisoned");
                st.reachable = code == "unauthorized" || code == "http-503";
                st.error_code = if code == "http-503" {
                    "unhealthy".to_string()
                } else {
                    code
                };
                st.health = HealthState::default();
                if !st.reachable {
                    st.api_version.clear();
                    st.banks.clear();
                    st.totals = TotalsModel::default();
                    st.metrics = MetricsModel::default();
                    reset_insights(&mut st);
                }
                st.loaded = true;
                st.loading = false;
                return self.snapshot_from_parts(&cfg, &st);
            }
        };

        let parsed_health = serde_json::from_slice::<HealthResponse>(&health_bytes)
            .map(|h| HealthState {
                healthy: h.status.as_deref() == Some("healthy"),
                database_ok: h.database.as_deref() == Some("connected"),
                pool_in_use: clamp_u64(h.db_pool_in_use.unwrap_or(0)),
                pool_max: clamp_u64(h.db_pool_max.unwrap_or(0)),
                pool_waiting: clamp_u64(h.db_pool_waiting.unwrap_or(0)),
            })
            .unwrap_or_default();

        // 2. /version, /v1/default/banks, and optional /metrics in parallel
        let version_fut = self.fetch(&cfg.api_url, "/version", tok, "application/json");
        let banks_fut = self.fetch(&cfg.api_url, "/v1/default/banks", tok, "application/json");
        let metrics_fut = async {
            if include_metrics {
                Some(self.fetch(&cfg.api_url, "/metrics", tok, "text/plain").await)
            } else {
                None
            }
        };
        let (v_res, b_res, m_res) = tokio::join!(version_fut, banks_fut, metrics_fut);

        let (new_version, new_llm_trace) = match v_res {
            Ok(bytes) => serde_json::from_slice::<VersionResponse>(&bytes)
                .map(|vr| {
                    let trace = vr
                        .features
                        .as_ref()
                        .and_then(|f| f.get("llm_trace").copied())
                        .unwrap_or(false);
                    (vr.api_version.unwrap_or_default(), trace)
                })
                .unwrap_or_default(),
            Err(_) => (String::new(), false),
        };

        let mut new_error = String::new();
        let mut new_banks = Vec::new();
        let mut new_listed_banks: u64 = 0;

        match b_res {
            Err(err) => {
                new_error = if matches!(err, FetchError::Unauthorized) {
                    "unauthorized".to_string()
                } else {
                    "banks-unavailable".to_string()
                };
            }
            Ok(b_bytes) => {
                if let Ok(list_resp) = serde_json::from_slice::<BanksListResponse>(&b_bytes) {
                    let raw_banks = list_resp.banks.unwrap_or_default();
                    new_listed_banks = raw_banks.len() as u64;

                    let valid_items: Vec<(String, String)> = raw_banks
                        .into_iter()
                        .filter_map(|item| {
                            let id = item.bank_id?;
                            if id.is_empty() || id.len() > 200 {
                                return None;
                            }
                            let display = item
                                .name
                                .filter(|n| !n.is_empty())
                                .unwrap_or_else(|| id.clone());
                            Some((id, display))
                        })
                        .take(50)
                        .collect();

                    let mut join_set = tokio::task::JoinSet::new();
                    for (id, display) in valid_items {
                        let client = self.client.clone();
                        let base_url = cfg.api_url.clone();
                        let tok_owned = tok.map(str::to_string);
                        join_set.spawn(async move {
                            let encoded = encode_path_segment(&id);
                            let url = format!("{base_url}/v1/default/banks/{encoded}/stats");
                            match fetch_bounded_bytes(
                                &client,
                                Method::GET,
                                &url,
                                tok_owned.as_deref(),
                                "application/json",
                                None,
                            )
                            .await
                            {
                                Ok(s_bytes) => {
                                    if let Ok(st) =
                                        serde_json::from_slice::<BankStatsResponse>(&s_bytes)
                                    {
                                        let failed = clamp_u64(st.failed_operations.unwrap_or(0));
                                        let failed_cons =
                                            clamp_u64(st.failed_consolidation.unwrap_or(0));
                                        let processing = st
                                            .operations_by_status
                                            .as_ref()
                                            .and_then(|m| m.get("processing").copied())
                                            .map(clamp_u64)
                                            .unwrap_or(0);
                                        return BankRowModel {
                                            id,
                                            name: display,
                                            memories: clamp_u64(st.total_nodes.unwrap_or(0)),
                                            observations: clamp_u64(
                                                st.total_observations.unwrap_or(0),
                                            ),
                                            documents: clamp_u64(st.total_documents.unwrap_or(0)),
                                            pending: clamp_u64(st.pending_operations.unwrap_or(0)),
                                            processing,
                                            failed,
                                            pending_consolidation: clamp_u64(
                                                st.pending_consolidation.unwrap_or(0),
                                            ),
                                            failed_consolidation: failed_cons,
                                            last_write_at_iso: parse_iso_opt(
                                                st.last_memory_write_at.as_deref(),
                                            )
                                            .map(|d| d.to_rfc3339()),
                                            stats_ok: true,
                                            has_failures: failed > 0 || failed_cons > 0,
                                        };
                                    }
                                    empty_failed_bank(id, display)
                                }
                                Err(_) => empty_failed_bank(id, display),
                            }
                        });
                    }
                    while let Some(res) = join_set.join_next().await {
                        if let Ok(row) = res {
                            new_banks.push(row);
                        }
                    }
                }
            }
        }

        // Busiest first (pending + failed desc), then most recent write, then name asc.
        new_banks.sort_by(|a, b| {
            let qa = a.pending.saturating_add(a.failed);
            let qb = b.pending.saturating_add(b.failed);
            qb.cmp(&qa)
                .then_with(|| {
                    let ta = parse_iso_millis_opt(a.last_write_at_iso.as_deref());
                    let tb = parse_iso_millis_opt(b.last_write_at_iso.as_deref());
                    tb.cmp(&ta)
                })
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });

        let mut t = TotalsModel {
            banks_listed: new_listed_banks,
            ..TotalsModel::default()
        };
        let mut latest_write: Option<DateTime<Utc>> = None;
        for b in &new_banks {
            t.banks = t.banks.saturating_add(1);
            t.memories = t.memories.saturating_add(b.memories);
            t.observations = t.observations.saturating_add(b.observations);
            t.documents = t.documents.saturating_add(b.documents);
            t.pending = t.pending.saturating_add(b.pending);
            t.processing = t.processing.saturating_add(b.processing);
            t.failed = t.failed.saturating_add(b.failed);
            t.pending_consolidation = t
                .pending_consolidation
                .saturating_add(b.pending_consolidation);
            t.failed_consolidation = t
                .failed_consolidation
                .saturating_add(b.failed_consolidation);
            if !b.stats_ok {
                t.stats_complete = false;
            }
            if let Some(dt) = parse_iso_opt(b.last_write_at_iso.as_deref()) {
                latest_write = Some(match latest_write {
                    Some(prev) if prev > dt => prev,
                    _ => dt,
                });
            }
        }
        t.last_write_at_iso = latest_write.map(|d| d.to_rfc3339());

        let parsed_metrics = match m_res {
            Some(Ok(bytes)) => {
                let text = String::from_utf8_lossy(&bytes);
                Some(parse_prometheus_metrics(&text))
            }
            Some(Err(_)) => Some(MetricsModel::default()),
            None => None,
        };

        let view_open = {
            let mut st = self.state.write().expect("lock poisoned");
            st.health = parsed_health;
            if let Some(pm) = parsed_metrics {
                st.metrics = pm;
            } else if new_error == "unauthorized" {
                st.metrics = MetricsModel::default();
            }
            st.reachable = true;
            st.error_code = new_error.clone();
            st.api_version = new_version;
            st.llm_trace_enabled = new_llm_trace;
            st.banks = new_banks;
            st.totals = t;
            st.loaded = true;
            st.loading = false;
            st.updated_at = Some(now);
            if !new_error.is_empty() {
                reset_insights(&mut st);
            }
            st.view_open
        };

        if view_open && new_error.is_empty() {
            self.refresh_insights(&cfg, tok, now).await;
        }
        if cfg.check_for_updates {
            self.check_updates_if_due().await;
        }

        self.build_snapshot()
    }

    async fn refresh_insights(&self, cfg: &HindsightConfig, tok: Option<&str>, now: DateTime<Utc>) {
        let (banks, include_llm, stale_history, want_history, bank_key, busy_banks) = {
            let st = self.state.read().expect("lock poisoned");
            let bank_key = st
                .banks
                .iter()
                .map(|b| b.id.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let stale = st
                .history_at
                .map(|at| (now - at).num_seconds() >= 60)
                .unwrap_or(false);
            let missing_complete = st.history_at.is_none();
            let want_history = bank_key != st.history_bank_key || stale || missing_complete;
            let busy: Vec<(String, String)> = st
                .banks
                .iter()
                .filter(|b| b.pending > 0 || b.processing > 0)
                .take(5)
                .map(|b| (b.id.clone(), b.name.clone()))
                .collect();
            (
                st.banks
                    .iter()
                    .map(|b| b.id.clone())
                    .collect::<Vec<_>>(),
                st.llm_trace_enabled,
                stale,
                want_history,
                bank_key,
                busy,
            )
        };

        // Running operations
        let mut collected_ops = Vec::new();
        for (bank_id, bank_name) in busy_banks {
            let encoded = encode_path_segment(&bank_id);
            let path = format!(
                "/v1/default/banks/{encoded}/operations?status=processing&exclude_parents=true&limit=10"
            );
            if let Ok(bytes) = self.fetch(&cfg.api_url, &path, tok, "application/json").await {
                if let Ok(resp) = serde_json::from_slice::<OperationsResponse>(&bytes) {
                    for op in resp.operations.unwrap_or_default().into_iter().take(20) {
                        if op.status.as_deref() != Some("processing") {
                            continue;
                        }
                        let total = clamp_u64(
                            op.progress.as_ref().and_then(|p| p.total).unwrap_or(0),
                        );
                        let processed = clamp_u64(
                            op.progress.as_ref().and_then(|p| p.processed).unwrap_or(0),
                        )
                        .min(total);
                        collected_ops.push(RunningOperation {
                            id: op
                                .operation_id
                                .unwrap_or_else(|| format!("{bank_id}-op-{}", collected_ops.len())),
                            bank: bank_name.clone(),
                            label: humanize(op.operation_type.as_deref().unwrap_or("operation")),
                            stage: humanize(
                                op.progress
                                    .as_ref()
                                    .and_then(|p| p.stage.as_deref())
                                    .unwrap_or(""),
                            ),
                            processed,
                            total,
                            started_at_iso: parse_iso_opt(op.started_at.as_deref())
                                .map(|d| d.to_rfc3339()),
                        });
                    }
                }
            }
        }
        collected_ops.sort_by(|a, b| {
            let ta = a
                .started_at_iso
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp_millis())
                .unwrap_or(i64::MAX);
            let tb = b
                .started_at_iso
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp_millis())
                .unwrap_or(i64::MAX);
            ta.cmp(&tb)
        });
        collected_ops.truncate(5);

        if !want_history {
            self.state.write().expect("lock poisoned").running = collected_ops;
            return;
        }

        // Prepare per-bank cache: expire wholesale whenever the previous completed
        // snapshot is >= 60s stale; otherwise prune individual entries >= 60s old.
        let (mut mem_cache, mut llm_cache) = {
            let st = self.state.read().expect("lock poisoned");
            if stale_history {
                (HashMap::new(), HashMap::new())
            } else {
                let ids: HashSet<&str> = banks.iter().map(String::as_str).collect();
                let m = st
                    .memory_history_cache
                    .iter()
                    .filter(|(k, (fetched_at, _))| {
                        ids.contains(k.as_str()) && (now - *fetched_at).num_seconds() < 60
                    })
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                let l = st
                    .llm_history_cache
                    .iter()
                    .filter(|(k, (fetched_at, _))| {
                        ids.contains(k.as_str()) && (now - *fetched_at).num_seconds() < 60
                    })
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                (m, l)
            }
        };

        for bank_id in &banks {
            let encoded = encode_path_segment(bank_id);
            if !mem_cache.contains_key(bank_id) {
                let path = format!("/v1/default/banks/{encoded}/stats/memories-timeseries?period=7d");
                if let Ok(bytes) = self.fetch(&cfg.api_url, &path, tok, "application/json").await {
                    if let Ok(parsed) = serde_json::from_slice::<MemoryTimeseriesResponse>(&bytes) {
                        mem_cache.insert(bank_id.clone(), (now, parsed));
                    }
                }
            }
            if include_llm && !llm_cache.contains_key(bank_id) {
                let path = format!("/v1/default/banks/{encoded}/llm-requests/stats?period=7d");
                if let Ok(bytes) = self.fetch(&cfg.api_url, &path, tok, "application/json").await {
                    if let Ok(parsed) = serde_json::from_slice::<LlmStatsResponse>(&bytes) {
                        llm_cache.insert(bank_id.clone(), (now, parsed));
                    }
                }
            }
        }

        let mem_responses: Vec<&MemoryTimeseriesResponse> = banks
            .iter()
            .filter_map(|id| mem_cache.get(id).map(|(_, resp)| resp))
            .collect();
        let llm_responses: Vec<&LlmStatsResponse> = if include_llm {
            banks
                .iter()
                .filter_map(|id| llm_cache.get(id).map(|(_, resp)| resp))
                .collect()
        } else {
            Vec::new()
        };
        let mem_complete = mem_responses.len() == banks.len();
        let llm_complete = !include_llm || llm_responses.len() == banks.len();
        let mut history = aggregate_history(&mem_responses, &llm_responses);
        history.partial = !(mem_complete && llm_complete);

        let mut st = self.state.write().expect("lock poisoned");
        st.running = collected_ops;
        st.memory_history_cache = mem_cache;
        st.llm_history_cache = llm_cache;
        st.history = history;
        if mem_complete && llm_complete {
            st.history_at = Some(now);
            st.history_bank_key = bank_key;
        } else {
            st.history_at = None;
        }
    }

    async fn check_updates_if_due(&self) {
        let should_check = {
            let mut st = self.state.write().expect("lock poisoned");
            if let Some(last) = st.last_update_check {
                if (Utc::now() - last).num_seconds() < 86_400 {
                    return;
                }
            }
            st.last_update_check = Some(Utc::now());
            true
        };
        if !should_check {
            return;
        }

        let url = "https://api.github.com/repos/hindsightai/hindsight/releases/latest";
        let Ok(bytes) = fetch_bounded_bytes(
            &self.client,
            Method::GET,
            url,
            None,
            "application/vnd.github+json",
            None,
        )
        .await
        else {
            return;
        };
        let Ok(rel) = serde_json::from_slice::<GitHubReleaseResponse>(&bytes) else {
            return;
        };
        if rel.draft == Some(true) || rel.prerelease == Some(true) {
            return;
        }
        let Some(tag) = rel.tag_name else {
            return;
        };
        let Some(parts) = parse_version(&tag) else {
            return;
        };
        let ver = format!("{}.{}.{}", parts[0], parts[1], parts[2]);
        self.state.write().expect("lock poisoned").latest_release = Some(ReleaseInfo {
            url: format!("https://github.com/hindsightai/hindsight/releases/tag/v{ver}"),
            version: ver,
        });
    }

    async fn fetch(
        &self,
        base_url: &str,
        path: &str,
        token: Option<&str>,
        accept: &str,
    ) -> Result<Vec<u8>, FetchError> {
        let url = format!("{base_url}{path}");
        fetch_bounded_bytes(&self.client, Method::GET, &url, token, accept, None).await
    }

    pub fn icon_state(&self) -> HindsightIconState {
        let cfg = self.config();
        let st = self.state.read().expect("lock poisoned");
        let status = compute_status(&st);
        let badge_status = match status {
            ServerStatus::Loading => HindsightBadgeStatus::Loading,
            ServerStatus::Offline => HindsightBadgeStatus::Offline,
            ServerStatus::Unauthorized => HindsightBadgeStatus::Unauthorized,
            ServerStatus::Degraded => HindsightBadgeStatus::Degraded,
            ServerStatus::Failed => HindsightBadgeStatus::Alarming,
            ServerStatus::Busy => HindsightBadgeStatus::Busy,
            ServerStatus::Idle => HindsightBadgeStatus::Idle,
        };
        HindsightIconState {
            status: badge_status,
            queue_count: st.totals.pending.min(u32::MAX as u64) as u32,
            show_queue_badge: cfg.show_queue_count,
        }
    }

    fn build_snapshot(&self) -> HindsightSnapshot {
        let cfg = self.config();
        let st = self.state.read().expect("lock poisoned");
        self.snapshot_from_parts(&cfg, &st)
    }

    fn snapshot_from_parts(&self, cfg: &HindsightConfig, st: &InternalState) -> HindsightSnapshot {
        let status = compute_status(st);
        let update_available = !st.api_version.is_empty()
            && st
                .latest_release
                .as_ref()
                .map(|r| is_newer_version(&r.version, &st.api_version))
                .unwrap_or(false);
        let meta_text = build_meta_text(cfg, st, status);

        HindsightSnapshot {
            loaded: st.loaded,
            loading: st.loading,
            reachable: st.reachable,
            status,
            status_label: status.label().to_string(),
            is_online: status.is_online(),
            is_alarming: status.is_alarming(),
            meta_text,
            error_code: st.error_code.clone(),
            health: st.health.clone(),
            api_version: st.api_version.clone(),
            llm_trace_enabled: st.llm_trace_enabled,
            banks: st.banks.clone(),
            totals: st.totals.clone(),
            metrics: st.metrics.clone(),
            history: st.history.clone(),
            running: st.running.clone(),
            latest_release: st.latest_release.clone(),
            update_available,
            updated_at_iso: st.updated_at.map(|d| d.to_rfc3339()),
            dashboard_url: cfg.dashboard_url.clone(),
            show_queue_count: cfg.show_queue_count,
        }
    }
}

#[async_trait]
impl TrayModule for HindsightModule {
    fn descriptor(&self) -> ModuleDescriptor {
        Self::schema()
    }

    async fn refresh(&self) -> ModuleSnapshot {
        let include_metrics = self.state.read().expect("lock poisoned").view_open;
        let snap = self.poll_once(include_metrics).await;
        ModuleSnapshot {
            module_id: HINDSIGHT_MODULE_ID.to_string(),
            payload: serde_json::to_value(snap).unwrap_or(Value::Null),
        }
    }

    async fn invoke_action(&self, action_id: &str) -> ModuleActionResult {
        match action_id {
            "refresh" => {
                let include_metrics = self.state.read().expect("lock poisoned").view_open;
                self.poll_once(include_metrics).await;
                ModuleActionResult {
                    ok: true,
                    message: None,
                }
            }
            _ => ModuleActionResult {
                ok: false,
                message: Some(format!("Unknown action: {action_id}")),
            },
        }
    }

    async fn set_view_open(&self, open: bool) {
        self.state.write().expect("lock poisoned").view_open = open;
    }

    fn tray_presentation(&self) -> TrayPresentation {
        let snap = self.build_snapshot();
        let cfg = self.config();

        let macos_title = if cfg.show_queue_count && snap.is_online && snap.totals.pending > 0 {
            format_compact(snap.totals.pending)
        } else {
            String::new()
        };

        let linux_summary = match snap.status {
            ServerStatus::Loading => "Hindsight: Checking...".to_string(),
            ServerStatus::Offline => "Hindsight: Offline".to_string(),
            ServerStatus::Unauthorized => "Hindsight: Unauthorized".to_string(),
            ServerStatus::Degraded => {
                if !snap.totals.stats_complete {
                    "Hindsight: Degraded (partial stats)".to_string()
                } else {
                    "Hindsight: Degraded".to_string()
                }
            }
            _ => format!(
                "Hindsight: {} · {} queued · {} failed",
                snap.status_label,
                format_compact(snap.totals.pending),
                format_compact(snap.totals.failed)
            ),
        };

        let tooltip = match snap.status {
            ServerStatus::Loading => "Hindsight: checking...".to_string(),
            ServerStatus::Offline => format!("Hindsight: offline ({})", cfg.api_url),
            ServerStatus::Unauthorized => "Hindsight: unauthorized".to_string(),
            ServerStatus::Degraded => {
                if !snap.totals.stats_complete {
                    "Hindsight: degraded (some bank stats unavailable; totals partial)".to_string()
                } else {
                    "Hindsight: degraded".to_string()
                }
            }
            _ => {
                let mut lines = vec![format!("Hindsight: {}", snap.status_label)];
                lines.push(format!(
                    "Queued: {} · Failed: {}",
                    format_compact(snap.totals.pending),
                    format_compact(snap.totals.failed)
                ));
                if snap.totals.processing > 0 {
                    lines.push(format!("Processing: {}", format_compact(snap.totals.processing)));
                }
                if !snap.totals.stats_complete {
                    lines.push("Stats unavailable for some banks; totals partial".to_string());
                }
                lines.push(format!(
                    "Memories: {} across {} bank{}",
                    format_compact(snap.totals.memories),
                    snap.totals.banks,
                    if snap.totals.banks == 1 { "" } else { "s" }
                ));
                lines.join("\n")
            }
        };

        let mut menu_items = Vec::new();
        if !cfg.dashboard_url.is_empty() {
            menu_items.push(TrayMenuItem {
                action_id: "open_dashboard".to_string(),
                label: "Open Dashboard".to_string(),
                enabled: true,
            });
        }
        menu_items.push(TrayMenuItem {
            action_id: "refresh".to_string(),
            label: "Refresh".to_string(),
            enabled: true,
        });

        TrayPresentation {
            macos_title,
            linux_summary,
            tooltip,
            menu_items,
        }
    }
}

fn compute_status(st: &InternalState) -> ServerStatus {
    if !st.loaded {
        return ServerStatus::Loading;
    }
    if !st.reachable {
        return ServerStatus::Offline;
    }
    if st.error_code == "unauthorized" {
        return ServerStatus::Unauthorized;
    }
    if !st.error_code.is_empty() {
        return ServerStatus::Degraded;
    }
    if !st.health.healthy || !st.health.database_ok || !st.totals.stats_complete {
        return ServerStatus::Degraded;
    }
    if st.totals.failed > 0 || st.totals.failed_consolidation > 0 {
        return ServerStatus::Failed;
    }
    if st.totals.pending > 0 || st.totals.processing > 0 {
        return ServerStatus::Busy;
    }
    ServerStatus::Idle
}

fn build_meta_text(cfg: &HindsightConfig, st: &InternalState, status: ServerStatus) -> String {
    if cfg.api_url.is_empty() {
        return "Invalid Hindsight API URL".to_string();
    }
    if st.error_code == "insecure-url" {
        return "Refusing to send API key over non-local HTTP".to_string();
    }
    match status {
        ServerStatus::Loading => "Checking server...".to_string(),
        ServerStatus::Offline => format!("Cannot reach {}", cfg.api_url),
        ServerStatus::Unauthorized => {
            let (tok, unreadable) = cfg.resolve_token();
            if unreadable {
                "API key file could not be read".to_string()
            } else if tok.is_empty() {
                "API key required".to_string()
            } else {
                "API key rejected by server".to_string()
            }
        }
        ServerStatus::Degraded => {
            if st.error_code == "banks-unavailable" {
                "Server up, but banks could not be listed".to_string()
            } else if !st.totals.stats_complete {
                "Some bank stats unavailable; totals are partial".to_string()
            } else {
                "Server reported unhealthy or database issue".to_string()
            }
        }
        ServerStatus::Failed => {
            let mut parts = Vec::new();
            if st.totals.failed > 0 {
                parts.push(if st.totals.failed == 1 {
                    "1 failed operation".to_string()
                } else {
                    format!("{} failed operations", format_compact(st.totals.failed))
                });
            }
            if st.totals.failed_consolidation > 0 {
                parts.push(format!(
                    "{} consolidation failed",
                    format_compact(st.totals.failed_consolidation)
                ));
            }
            parts.join(" · ")
        }
        ServerStatus::Busy => {
            if st.totals.pending > 0 {
                if st.totals.pending == 1 {
                    "1 operation queued".to_string()
                } else {
                    format!("{} operations queued", format_compact(st.totals.pending))
                }
            } else if st.totals.processing == 1 {
                "1 operation processing".to_string()
            } else {
                format!("{} operations processing", format_compact(st.totals.processing))
            }
        }
        ServerStatus::Idle => "All caught up".to_string(),
    }
}

fn empty_failed_bank(id: String, name: String) -> BankRowModel {
    BankRowModel {
        id,
        name,
        memories: 0,
        observations: 0,
        documents: 0,
        pending: 0,
        processing: 0,
        failed: 0,
        pending_consolidation: 0,
        failed_consolidation: 0,
        last_write_at_iso: None,
        stats_ok: false,
        has_failures: false,
    }
}

fn reset_insights(st: &mut InternalState) {
    st.memory_history_cache.clear();
    st.llm_history_cache.clear();
    st.history_at = None;
    st.history_bank_key.clear();
    st.history = HistoryModel::default();
    st.running.clear();
}

/// Parse Prometheus exposition text into `MetricsModel`, clamping and saturating untrusted values.
pub fn parse_prometheus_metrics(text: &str) -> MetricsModel {
    let mut m = MetricsModel::default();
    if text.is_empty() {
        return m;
    }
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((left, val_str)) = line.rsplit_once(' ') else {
            continue;
        };
        let Ok(value) = val_str.trim().parse::<f64>() else {
            continue;
        };
        if !value.is_finite() || value < 0.0 {
            continue;
        }
        let (name, labels) = match left.split_once('{') {
            Some((n, rest)) => (n, rest),
            None => (left, ""),
        };

        match name {
            "hindsight_llm_calls_total" => {
                if let Some(iv) = clamped_u64(value) {
                    m.available = true;
                    m.llm_calls = m.llm_calls.saturating_add(iv);
                    if labels.contains("success=\"false\"") {
                        m.llm_failures = m.llm_failures.saturating_add(iv);
                    }
                }
            }
            "hindsight_llm_tokens_input_tokens_total" => {
                if let Some(iv) = clamped_u64(value) {
                    m.available = true;
                    m.input_tokens = m.input_tokens.saturating_add(iv);
                }
            }
            "hindsight_llm_tokens_output_tokens_total" => {
                if let Some(iv) = clamped_u64(value) {
                    m.available = true;
                    m.output_tokens = m.output_tokens.saturating_add(iv);
                }
            }
            "process_resident_memory_bytes" => {
                m.available = true;
                m.rss_bytes = value;
            }
            "process_start_time_seconds" if (0.0..4_102_444_800.0).contains(&value) => {
                if let Some(dt) = DateTime::from_timestamp(value.round() as i64, 0) {
                    m.started_at_iso = Some(dt.to_rfc3339());
                }
            }
            _ => {}
        }
    }
    m
}

fn aggregate_history(
    memory: &[&MemoryTimeseriesResponse],
    llm: &[&LlmStatsResponse],
) -> HistoryModel {
    let now = Utc::now();
    let mut days = Vec::with_capacity(7);
    let mut index_by_key = HashMap::with_capacity(7);

    for offset in (0..=6_i64).rev() {
        let dt = now - ChronoDuration::days(offset);
        let key = dt.format("%Y-%m-%d").to_string();
        index_by_key.insert(key.clone(), days.len());
        days.push(HistoryDay {
            id: key,
            short_label: dt.format("%a").to_string(),
            full_label: dt.format("%a %-d %b").to_string(),
            ..HistoryDay::default()
        });
    }

    let mut h = HistoryModel::default();

    for resp in memory {
        if let Some(buckets) = &resp.buckets {
            h.memory_available = true;
            for b in buckets.iter().take(400) {
                let Some(key) = b.time.as_deref().and_then(|t| t.get(..10)) else {
                    continue;
                };
                let Some(&idx) = index_by_key.get(key) else {
                    continue;
                };
                let facts = clamp_u64(b.world.unwrap_or(0))
                    .saturating_add(clamp_u64(b.experience.unwrap_or(0)));
                let obs = clamp_u64(b.observation.unwrap_or(0));
                days[idx].facts = days[idx].facts.saturating_add(facts);
                days[idx].observations = days[idx].observations.saturating_add(obs);
                days[idx].memories = days[idx].facts.saturating_add(days[idx].observations);
            }
        }
    }

    for resp in llm {
        if let Some(buckets) = &resp.buckets {
            h.llm_available = true;
            for b in buckets.iter().take(400) {
                let Some(key) = b.time.as_deref().and_then(|t| t.get(..10)) else {
                    continue;
                };
                let Some(&idx) = index_by_key.get(key) else {
                    continue;
                };
                let inp = b.tokens.as_ref().and_then(|tk| tk.input).map(clamp_u64).unwrap_or(0);
                let out = b
                    .tokens
                    .as_ref()
                    .and_then(|tk| tk.output)
                    .map(clamp_u64)
                    .unwrap_or(0);
                let tot = b
                    .tokens
                    .as_ref()
                    .and_then(|tk| tk.total)
                    .map(clamp_u64)
                    .unwrap_or(0);
                days[idx].input_tokens = days[idx].input_tokens.saturating_add(inp);
                days[idx].output_tokens = days[idx].output_tokens.saturating_add(out);
                days[idx].tokens = days[idx]
                    .tokens
                    .saturating_add(if tot > 0 { tot } else { inp.saturating_add(out) });
                days[idx].calls = days[idx].calls.saturating_add(clamp_u64(b.total.unwrap_or(0)));
                if let Some(statuses) = &b.statuses {
                    for (k, &v) in statuses {
                        if k != "success" {
                            days[idx].errors = days[idx].errors.saturating_add(clamp_u64(v));
                        }
                    }
                }
            }
        }
    }

    for d in &days {
        h.facts = h.facts.saturating_add(d.facts);
        h.observations = h.observations.saturating_add(d.observations);
        h.tokens = h.tokens.saturating_add(d.tokens);
        h.input_tokens = h.input_tokens.saturating_add(d.input_tokens);
        h.output_tokens = h.output_tokens.saturating_add(d.output_tokens);
        h.calls = h.calls.saturating_add(d.calls);
        h.errors = h.errors.saturating_add(d.errors);
        h.max_memories = h.max_memories.max(d.memories);
        h.max_tokens = h.max_tokens.max(d.tokens);
    }
    h.memories = h.facts.saturating_add(h.observations);
    h.days = days;
    h
}

pub fn parse_version(raw: &str) -> Option<[u32; 3]> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let mut parts = stripped.split('.');
    let a = parts.next()?.parse::<u32>().ok()?;
    let b = parts.next()?.parse::<u32>().ok()?;
    let c = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some([a, b, c])
}

pub fn is_newer_version(a: &str, than_b: &str) -> bool {
    let (Some(pa), Some(pb)) = (parse_version(a), parse_version(than_b)) else {
        return false;
    };
    pa > pb
}

pub fn format_compact(n: u64) -> String {
    let v = n as f64;
    for (unit, threshold) in [("G", 1e9), ("M", 1e6), ("k", 1e3)] {
        if v >= threshold {
            let scaled = v / threshold;
            if scaled >= 100.0 {
                return format!("{} {unit}", scaled.round() as u64);
            }
            let one_dec = (scaled * 10.0).round() / 10.0;
            if (one_dec - one_dec.round()).abs() < f64::EPSILON {
                return format!("{} {unit}", one_dec as u64);
            }
            return format!("{one_dec:.1} {unit}");
        }
    }
    format!("{n}")
}

fn clamp_u64(v: i64) -> u64 {
    if v > 0 {
        v as u64
    } else {
        0
    }
}

fn clamped_u64(value: f64) -> Option<u64> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let rounded = value.round();
    if rounded > 9_007_199_254_740_992.0 {
        return None;
    }
    Some(rounded as u64)
}

fn parse_iso_opt(raw: Option<&str>) -> Option<DateTime<Utc>> {
    let s = raw?.trim();
    if s.is_empty() || s.len() > 48 {
        return None;
    }
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn parse_iso_millis_opt(raw: Option<&str>) -> i64 {
    parse_iso_opt(raw)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

fn humanize(raw: &str) -> String {
    raw.replace('_', " ").trim().to_string()
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}
