use async_trait::async_trait;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use traylet_core::module::TrayModule;
use traylet_core::modules::workhours::{
    ActivityWatchController, WorkHoursConfig, WorkHoursModule,
};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

struct FakeAwController {
    installed: bool,
    running: AtomicBool,
    stop_succeeds: bool,
    launch_succeeds: bool,
    local_hostname: String,
    stop_calls: AtomicUsize,
    launch_calls: AtomicUsize,
}

impl FakeAwController {
    fn new(running: bool, local_hostname: &str) -> Self {
        Self {
            installed: true,
            running: AtomicBool::new(running),
            stop_succeeds: true,
            launch_succeeds: true,
            local_hostname: local_hostname.to_string(),
            stop_calls: AtomicUsize::new(0),
            launch_calls: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl ActivityWatchController for FakeAwController {
    fn is_installed(&self) -> bool {
        self.installed
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    async fn stop_all(&self) -> Result<(), String> {
        self.stop_calls.fetch_add(1, Ordering::SeqCst);
        if self.stop_succeeds {
            self.running.store(false, Ordering::SeqCst);
            Ok(())
        } else {
            Err("ActivityWatch did not quit, so tracking may still be running".to_string())
        }
    }

    async fn launch(&self) -> Result<(), String> {
        self.launch_calls.fetch_add(1, Ordering::SeqCst);
        if self.launch_succeeds {
            self.running.store(true, Ordering::SeqCst);
            Ok(())
        } else {
            Err("Could not launch ActivityWatch".to_string())
        }
    }

    fn local_hostnames(&self) -> Vec<String> {
        vec![self.local_hostname.clone()]
    }
}

#[tokio::test]
async fn discovers_newest_afk_bucket_and_matching_hostname_window_bucket() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/0/buckets/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "aw-watcher-afk_oldbox": {
                "hostname": "oldbox",
                "last_updated": "2026-12-10T10:00:00Z"
            },
            "aw-watcher-afk_newbox.local": {
                "hostname": "newbox.local",
                "last_updated": "2026-12-17T10:00:00Z"
            },
            "aw-watcher-window_oldbox": {
                "hostname": "oldbox"
            },
            "aw-watcher-window_newbox.local": {
                "hostname": "newbox.local"
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/0/query/"))
        .respond_with(|req: &wiremock::Request| {
            let body: serde_json::Value = req.body_json().unwrap();
            let q = body["query"].as_array().unwrap();
            let joined = q
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(joined.contains("aw-watcher-afk_newbox.local"));
            assert!(joined.contains("aw-watcher-window_newbox.local"));
            assert!(!joined.contains("oldbox"));
            ResponseTemplate::new(200).set_body_json(json!([
                { "total": 0.0, "apps": [] },
                { "total": 0.0, "apps": [] },
                { "total": 0.0, "apps": [] },
                { "total": 0.0, "apps": [] },
                { "total": 0.0, "apps": [] },
                { "total": 0.0, "apps": [] },
                { "total": 3600.0, "apps": [{ "duration": 1800.0, "data": { "app": "Ghostty" } }] }
            ]))
        })
        .mount(&server)
        .await;

    let ctrl = Arc::new(FakeAwController::new(true, "newbox"));
    let cfg = WorkHoursConfig {
        enabled: true,
        api_url: server.uri(),
        daily_goal_hours: 8,
        refresh_interval_sec: 60,
        app_aliases: BTreeMap::new(),
    };
    let module = WorkHoursModule::new(cfg, ctrl);
    let snap = module.poll_once().await;
    assert!(snap.online);
    assert_eq!(snap.today_sec, 3600.0);
    assert!(snap.can_control_activitywatch);
}

#[tokio::test]
async fn computes_week_sum_active_day_avg_peak_and_merges_windows_exe_aliases() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/0/buckets/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "aw-watcher-afk_devbox": {
                "hostname": "devbox",
                "last_updated": "2026-12-17T10:00:00Z"
            },
            "aw-watcher-window_devbox": {
                "hostname": "devbox"
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/0/query/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "total": 3600.0, "apps": [] },
            { "total": 0.0, "apps": [] },
            { "total": 7200.0, "apps": [] },
            { "total": 10.0, "apps": [] },
            { "total": 10800.0, "apps": [] },
            { "total": 3600.0, "apps": [] },
            {
                "total": 14400.0,
                "apps": [
                    { "duration": 20.0, "data": { "app": "Code.exe" } },
                    { "duration": 15.0, "data": { "app": "code.exe" } },
                    { "duration": 10.0, "data": { "app": "Code" } },
                    { "duration": 10.0, "data": { "app": "noise.exe" } },
                    { "duration": 600.0, "data": { "app": "chrome.exe" } }
                ]
            }
        ])))
        .mount(&server)
        .await;

    let mut aliases = BTreeMap::new();
    aliases.insert("Code".to_string(), "VS Code".to_string());
    aliases.insert("chrome".to_string(), "Chrome".to_string());

    let ctrl = Arc::new(FakeAwController::new(true, "devbox"));
    let cfg = WorkHoursConfig {
        enabled: true,
        api_url: server.uri(),
        daily_goal_hours: 8,
        refresh_interval_sec: 60,
        app_aliases: aliases,
    };
    let module = WorkHoursModule::new(cfg, ctrl);
    let snap = module.poll_once().await;

    // 5 active days (> 60s): 3600, 7200, 10800, 3600, 14400 => sum 39600, avg 7920
    // All 7 days sum = 39610.0, peak = 14400.0
    assert!((snap.week_total_sec - 39610.0).abs() < 1e-6);
    assert!((snap.week_avg_sec - 7920.0).abs() < 1e-6);
    assert!((snap.week_peak_sec - 14400.0).abs() < 1e-6);

    // Merged "VS Code" = 20 + 15 + 10 = 45s (>= 30s!) despite every raw entry < 30s
    assert_eq!(snap.top_apps.len(), 2);
    assert_eq!(snap.top_apps[0].name, "Chrome");
    assert!((snap.top_apps[0].seconds - 600.0).abs() < 1e-6);
    assert_eq!(snap.top_apps[1].name, "VS Code");
    assert!((snap.top_apps[1].seconds - 45.0).abs() < 1e-6);
}

#[tokio::test]
async fn handles_nan_huge_and_negative_durations_without_panicking() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/0/buckets/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "aw-watcher-afk_box": { "hostname": "box" }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/0/query/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "total": -50.0, "apps": [] },
            { "total": 1e30, "apps": [] }
        ])))
        .mount(&server)
        .await;

    let ctrl = Arc::new(FakeAwController::new(true, "box"));
    let cfg = WorkHoursConfig {
        enabled: true,
        api_url: server.uri(),
        daily_goal_hours: 8,
        refresh_interval_sec: 60,
        app_aliases: BTreeMap::new(),
    };
    let module = WorkHoursModule::new(cfg, ctrl);
    let snap = module.poll_once().await;
    assert!(snap.online);
    assert_eq!(snap.week_days[0].seconds, 0.0);
    let pres = module.tray_presentation();
    assert!(!pres.macos_title.is_empty());
}

#[tokio::test]
async fn blocks_pause_control_for_non_loopback_or_mismatched_hostname() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/0/buckets/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "aw-watcher-afk_otherbox": { "hostname": "otherbox" }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/0/query/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "total": 120.0, "apps": [] }
        ])))
        .mount(&server)
        .await;

    let ctrl = Arc::new(FakeAwController::new(true, "my-laptop"));
    let cfg = WorkHoursConfig {
        enabled: true,
        api_url: server.uri(),
        daily_goal_hours: 8,
        refresh_interval_sec: 60,
        app_aliases: BTreeMap::new(),
    };
    let module = WorkHoursModule::new(cfg, ctrl.clone());
    let snap = module.poll_once().await;
    assert!(!snap.is_local_instance);
    assert!(!snap.can_control_activitywatch);
    let res = module.invoke_action("toggle_pause").await;
    assert!(!res.ok);
    assert_eq!(ctrl.stop_calls.load(Ordering::SeqCst), 0);

    // Also test non-loopback endpoint directly
    let remote_cfg = WorkHoursConfig {
        enabled: true,
        api_url: "http://127.example.com:5600".to_string(),
        daily_goal_hours: 8,
        refresh_interval_sec: 60,
        app_aliases: BTreeMap::new(),
    };
    let remote_mod = WorkHoursModule::new(remote_cfg, ctrl);
    assert!(!remote_mod.snapshot().await.is_local_instance);
}

#[tokio::test]
async fn pause_sends_afk_heartbeat_stops_aw_and_resume_offers_when_stopped_locally() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/0/buckets/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "aw-watcher-afk_box": { "hostname": "box" }
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/0/query/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "total": 1800.0, "apps": [] }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/0/buckets/aw-watcher-afk_box/heartbeat"))
        .and(query_param("pulsetime", "1"))
        .respond_with(|req: &wiremock::Request| {
            let body: serde_json::Value = req.body_json().unwrap();
            assert_eq!(body["data"]["status"], "afk");
            ResponseTemplate::new(200)
        })
        .expect(1)
        .mount(&server)
        .await;

    let ctrl = Arc::new(FakeAwController::new(true, "box"));
    let cfg = WorkHoursConfig {
        enabled: true,
        api_url: server.uri(),
        daily_goal_hours: 8,
        refresh_interval_sec: 60,
        app_aliases: BTreeMap::new(),
    };
    let module = WorkHoursModule::new(cfg.clone(), ctrl.clone());
    let s1 = module.poll_once().await;
    assert!(s1.online && !s1.primary_action_is_resume);

    let paused = module.pause().await;
    assert!(paused.paused);
    assert!(!paused.online);
    assert!(paused.primary_action_is_resume);
    assert_eq!(ctrl.stop_calls.load(Ordering::SeqCst), 1);

    // Simulate ActivityWatch already stopped at startup on a local endpoint
    let offline_server = MockServer::start().await;
    let ctrl_stopped = Arc::new(FakeAwController::new(false, "box"));
    let stopped_mod = WorkHoursModule::new(
        WorkHoursConfig {
            api_url: offline_server.uri(),
            ..cfg
        },
        ctrl_stopped.clone(),
    );
    let s2 = stopped_mod.poll_once().await;
    assert!(!s2.online);
    assert!(s2.can_control_activitywatch);
    assert!(s2.primary_action_is_resume);
}
