use serde_json::json;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tempfile::TempDir;
use traylet_core::module::TrayModule;
use traylet_core::modules::hindsight::{
    is_newer_version, parse_prometheus_metrics, HindsightConfig, HindsightModule, ServerStatus,
};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn refuses_token_over_non_loopback_http_and_blocks_off_origin_redirect() {
    let dir = TempDir::new().unwrap();
    let tok_path = dir.path().join("token.txt");
    fs::write(&tok_path, "Bearer secret_abc123\n").unwrap();

    // Non-loopback HTTP endpoint with token must refuse with insecure-url and make 0 requests
    let bad_cfg = HindsightConfig {
        enabled: true,
        api_url: "http://127.example.com:8888".to_string(),
        dashboard_url: "http://127.0.0.1:9999".to_string(),
        token_file: tok_path.to_string_lossy().to_string(),
        refresh_interval_sec: 30,
        show_queue_count: true,
        check_for_updates: false,
    };
    let bad_mod = HindsightModule::new(bad_cfg);
    let snap = bad_mod.poll_once(false).await;
    assert_eq!(snap.status, ServerStatus::Offline);
    assert_eq!(snap.error_code, "insecure-url");
    assert_eq!(snap.meta_text, "Refusing to send API key over non-local HTTP");
    assert!(!snap.reachable);

    // Off-origin redirect must fail with redirected and not leak Authorization to target
    let server_a = MockServer::start().await;
    let server_b = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{}/health", server_b.uri())),
        )
        .mount(&server_a)
        .await;

    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server_b)
        .await;

    let redir_cfg = HindsightConfig {
        enabled: true,
        api_url: server_a.uri(),
        dashboard_url: "".to_string(),
        token_file: tok_path.to_string_lossy().to_string(),
        refresh_interval_sec: 30,
        show_queue_count: true,
        check_for_updates: false,
    };
    let redir_mod = HindsightModule::new(redir_cfg);
    let snap2 = redir_mod.poll_once(false).await;
    assert_eq!(snap2.error_code, "redirected");
    assert!(!snap2.reachable);
}

#[tokio::test]
async fn enforces_50_bank_cap_sorting_and_status_precedence() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "healthy",
            "database": "connected",
            "db_pool_in_use": 2,
            "db_pool_max": 10,
            "db_pool_waiting": 0
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "api_version": "0.9.2",
            "features": { "llm_trace": false }
        })))
        .mount(&server)
        .await;

    let mut banks_json = Vec::new();
    for i in 0..55 {
        banks_json.push(json!({
            "bank_id": format!("bank_{i:02}"),
            "name": format!("Bank {i:02}")
        }));
    }
    Mock::given(method("GET"))
        .and(path("/v1/default/banks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "banks": banks_json })))
        .mount(&server)
        .await;

    for i in 0..55 {
        let failed = if i == 12 { 3 } else { 0 };
        let pending = if i == 5 { 4 } else { 0 };
        Mock::given(method("GET"))
            .and(path(format!("/v1/default/banks/bank_{i:02}/stats")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "total_nodes": 10,
                "total_observations": 2,
                "total_documents": 1,
                "pending_operations": pending,
                "failed_operations": failed,
                "pending_consolidation": 0,
                "failed_consolidation": 0,
                "operations_by_status": { "processing": 0 },
                "last_memory_write_at": "2026-12-17T10:00:00Z"
            })))
            .mount(&server)
            .await;
    }

    let cfg = HindsightConfig {
        enabled: true,
        api_url: server.uri(),
        dashboard_url: "http://127.0.0.1:9999".to_string(),
        token_file: "".to_string(),
        refresh_interval_sec: 30,
        show_queue_count: true,
        check_for_updates: false,
    };
    let module = HindsightModule::new(cfg);
    let snap = module.poll_once(false).await;

    assert_eq!(snap.totals.banks_listed, 55);
    assert_eq!(snap.totals.banks, 50);
    assert_eq!(snap.banks.len(), 50);
    // Bank 05 has 4 queued, Bank 12 has 3 failed -> Bank 05 sorts first, Bank 12 second
    assert_eq!(snap.banks[0].id, "bank_05");
    assert_eq!(snap.banks[1].id, "bank_12");
    assert_eq!(snap.status, ServerStatus::Failed);
    assert!(snap.is_alarming);
    assert!(snap.is_online);

    // Also test HTTP 503 on /health -> reachable == true, Degraded (is_alarming == true)
    let srv_503 = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&srv_503)
        .await;
    let m503 = HindsightModule::new(HindsightConfig {
        api_url: srv_503.uri(),
        check_for_updates: false,
        ..HindsightConfig::default()
    });
    let s503 = m503.poll_once(false).await;
    assert!(s503.reachable);
    assert_eq!(s503.status, ServerStatus::Degraded);
    assert_eq!(s503.error_code, "unhealthy");
    assert!(s503.is_alarming);
}

#[test]
fn parses_prometheus_metrics_and_saturates_extreme_values() {
    let text = r#"
# HELP hindsight_llm_calls_total Total calls
hindsight_llm_calls_total{success="true"} 12
hindsight_llm_calls_total{success="false"} 3
hindsight_llm_calls_total{success="true"} 1e30
hindsight_llm_tokens_input_tokens_total 500
hindsight_llm_tokens_output_tokens_total -40
hindsight_llm_tokens_output_tokens_total 250
process_resident_memory_bytes 104857600
process_start_time_seconds 1700000000
process_start_time_seconds 999999999999
malformed_line_without_number foo
"#;

    let m = parse_prometheus_metrics(text);
    assert!(m.available);
    assert_eq!(m.llm_calls, 15);
    assert_eq!(m.llm_failures, 3);
    assert_eq!(m.input_tokens, 500);
    assert_eq!(m.output_tokens, 250);
    assert!((m.rss_bytes - 104_857_600.0).abs() < 1e-6);
    assert!(m.started_at_iso.is_some());
}

#[tokio::test]
async fn fetches_running_ops_and_caches_per_bank_7d_history_with_partial_retry() {
    let dir = TempDir::new().unwrap();
    let tok_path = dir.path().join("tok");
    fs::write(&tok_path, "tok_secret\n").unwrap();

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .and(header("authorization", "Bearer tok_secret"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "healthy",
            "database": "connected"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "api_version": "0.9.5",
            "features": { "llm_trace": true }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "banks": [
                { "bank_id": "alpha bank", "name": "Alpha" },
                { "bank_id": "beta", "name": "Beta" }
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/alpha%20bank/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "total_nodes": 100,
            "pending_operations": 1,
            "operations_by_status": { "processing": 1 }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/beta/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "total_nodes": 20,
            "pending_operations": 0,
            "operations_by_status": { "processing": 0 }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/metrics"))
        .respond_with(ResponseTemplate::new(200).set_body_string("process_resident_memory_bytes 2097152\n"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/alpha%20bank/operations"))
        .and(query_param("status", "processing"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "operations": [{
                "operation_id": "op1",
                "status": "processing",
                "operation_type": "retain_memories",
                "started_at": "2026-12-17T10:00:00Z",
                "progress": { "stage": "extract_facts", "processed": 4, "total": 10 }
            }]
        })))
        .mount(&server)
        .await;

    let today_key = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let alpha_today = today_key.clone();
    let alpha_mem_calls = Arc::new(AtomicUsize::new(0));
    let alpha_mem_calls_clone = alpha_mem_calls.clone();
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/alpha%20bank/stats/memories-timeseries"))
        .respond_with(move |_: &wiremock::Request| {
            alpha_mem_calls_clone.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_json(json!({
                "buckets": [{ "time": format!("{alpha_today}T00:00:00Z"), "world": 3, "experience": 2, "observation": 1 }]
            }))
        })
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/default/banks/alpha%20bank/llm-requests/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "buckets": [{ "time": format!("{today_key}T00:00:00Z"), "total": 5, "statuses": { "success": 4, "error": 1 }, "tokens": { "input": 100, "output": 50, "total": 150 } }]
        })))
        .mount(&server)
        .await;

    let beta_today = today_key.clone();
    let beta_attempts = Arc::new(AtomicUsize::new(0));
    let beta_attempts_clone = beta_attempts.clone();
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/beta/stats/memories-timeseries"))
        .respond_with(move |_: &wiremock::Request| {
            let n = beta_attempts_clone.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                ResponseTemplate::new(500)
            } else {
                ResponseTemplate::new(200).set_body_json(json!({
                    "buckets": [{ "time": format!("{beta_today}T00:00:00Z"), "world": 1, "experience": 0, "observation": 2 }]
                }))
            }
        })
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/beta/llm-requests/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "buckets": [] })))
        .mount(&server)
        .await;

    let module = HindsightModule::new(HindsightConfig {
        enabled: true,
        api_url: server.uri(),
        dashboard_url: "http://127.0.0.1:9999".to_string(),
        token_file: tok_path.to_string_lossy().to_string(),
        refresh_interval_sec: 30,
        show_queue_count: true,
        check_for_updates: false,
    });
    module.set_view_open(true).await;

    let snap1 = module.poll_once(true).await;
    assert_eq!(snap1.running.len(), 1);
    assert_eq!(snap1.running[0].label, "retain memories");
    assert_eq!(snap1.running[0].processed, 4);
    assert!(snap1.history.partial);
    assert_eq!(alpha_mem_calls.load(Ordering::SeqCst), 1);

    let snap2 = module.poll_once(true).await;
    // Alpha was cached from first run; Beta retried and succeeded!
    assert_eq!(alpha_mem_calls.load(Ordering::SeqCst), 1);
    assert_eq!(beta_attempts.load(Ordering::SeqCst), 2);
    assert!(!snap2.history.partial);
    assert_eq!(snap2.history.facts, 6);
    assert_eq!(snap2.history.observations, 3);
    assert_eq!(snap2.history.errors, 1);
    assert_eq!(module.tray_presentation().macos_title, "1");
}

#[tokio::test]
async fn rejects_oversized_body_and_compares_semver_releases() {
    assert!(is_newer_version("v0.10.0", "0.9.9"));
    assert!(is_newer_version("1.0.0", "0.9.9"));
    assert!(!is_newer_version("0.9.2", "0.9.2"));
    assert!(!is_newer_version("0.9.1", "0.9.2"));

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b'a'; 2 * 1024 * 1024 + 8]))
        .mount(&server)
        .await;

    let module = HindsightModule::new(HindsightConfig {
        api_url: server.uri(),
        check_for_updates: false,
        ..HindsightConfig::default()
    });
    let snap = module.poll_once(false).await;
    assert_eq!(snap.error_code, "too-large");
    assert!(!snap.reachable);
}

#[tokio::test]
async fn partial_bank_stats_forces_degraded_even_when_another_bank_is_busy() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "healthy",
            "database": "connected"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "api_version": "0.9.5"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "banks": [
                { "bank_id": "busy_bank", "name": "Busy" },
                { "bank_id": "broken_bank", "name": "Broken" }
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/busy_bank/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "pending_operations": 3,
            "failed_operations": 1
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/broken_bank/stats"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let module = HindsightModule::new(HindsightConfig {
        api_url: server.uri(),
        check_for_updates: false,
        ..HindsightConfig::default()
    });
    let snap = module.poll_once(false).await;
    assert!(!snap.totals.stats_complete);
    assert_eq!(snap.status, ServerStatus::Degraded);
    assert!(snap.is_alarming);
    assert!(snap.meta_text.contains("partial"));
    assert!(module.tray_presentation().tooltip.contains("partial"));
}

#[tokio::test]
async fn expired_60s_history_cache_preserves_succeeded_banks_during_partial_retry() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "healthy",
            "database": "connected"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "api_version": "0.9.5",
            "features": { "llm_trace": false }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "banks": [
                { "bank_id": "a", "name": "A" },
                { "bank_id": "b", "name": "B" }
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/a/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "total_nodes": 1 })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/b/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "total_nodes": 1 })))
        .mount(&server)
        .await;

    let today_key = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let a_calls = Arc::new(AtomicUsize::new(0));
    let a_calls_c = a_calls.clone();
    let t_a = today_key.clone();
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/a/stats/memories-timeseries"))
        .respond_with(move |_: &wiremock::Request| {
            a_calls_c.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_json(json!({
                "buckets": [{ "time": format!("{t_a}T00:00:00Z"), "world": 2, "experience": 0, "observation": 0 }]
            }))
        })
        .mount(&server)
        .await;

    // Bank B succeeds on poll 1 (t=0), fails on poll 2 (t=65s expiry), succeeds on poll 3 (t=70s retry)
    let b_calls = Arc::new(AtomicUsize::new(0));
    let b_calls_c = b_calls.clone();
    let t_b = today_key;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/b/stats/memories-timeseries"))
        .respond_with(move |_: &wiremock::Request| {
            let n = b_calls_c.fetch_add(1, Ordering::SeqCst);
            if n == 1 {
                ResponseTemplate::new(500)
            } else {
                ResponseTemplate::new(200).set_body_json(json!({
                    "buckets": [{ "time": format!("{t_b}T00:00:00Z"), "world": 3, "experience": 0, "observation": 0 }]
                }))
            }
        })
        .mount(&server)
        .await;

    let module = HindsightModule::new(HindsightConfig {
        api_url: server.uri(),
        check_for_updates: false,
        ..HindsightConfig::default()
    });
    module.set_view_open(true).await;

    let t0 = chrono::Utc::now();
    let s1 = module.poll_once_at(false, t0).await;
    assert!(!s1.history.partial);
    assert_eq!(a_calls.load(Ordering::SeqCst), 1);
    assert_eq!(b_calls.load(Ordering::SeqCst), 1);

    // At t0 + 65s, cache expires wholesale -> bank A fetched (2), bank B fails (2)
    let s2 = module.poll_once_at(false, t0 + chrono::Duration::seconds(65)).await;
    assert!(s2.history.partial);
    assert_eq!(a_calls.load(Ordering::SeqCst), 2);
    assert_eq!(b_calls.load(Ordering::SeqCst), 2);

    // At t0 + 70s, partial retry must keep bank A cached (still 2!) and only retry bank B (3)
    let s3 = module.poll_once_at(false, t0 + chrono::Duration::seconds(70)).await;
    assert!(!s3.history.partial);
    assert_eq!(a_calls.load(Ordering::SeqCst), 2);
    assert_eq!(b_calls.load(Ordering::SeqCst), 3);
    assert_eq!(s3.history.facts, 5);
}

#[tokio::test]
async fn non_ascii_history_timestamps_do_not_panic_and_partial_cache_expires_after_60s() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "status": "healthy",
            "database": "connected"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "api_version": "0.9.5",
            "features": { "llm_trace": true }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "banks": [
                { "bank_id": "a", "name": "A" },
                { "bank_id": "b", "name": "B" }
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/a/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "total_nodes": 1 })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/b/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "total_nodes": 1 })))
        .mount(&server)
        .await;

    let today_key = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let a_mem_calls = Arc::new(AtomicUsize::new(0));
    let a_mem_c = a_mem_calls.clone();
    let t_a = today_key.clone();
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/a/stats/memories-timeseries"))
        .respond_with(move |_: &wiremock::Request| {
            a_mem_c.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_json(json!({
                "buckets": [
                    { "time": "2026-12-\u{00e9}17T00:00:00Z", "world": 1, "experience": 0, "observation": 0 },
                    { "time": format!("{t_a}T00:00:00Z"), "world": 4, "experience": 0, "observation": 0 }
                ]
            }))
        })
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/a/llm-requests/stats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "buckets": [
                { "time": "12345678\u{2603}00", "total": 1, "statuses": {}, "tokens": { "input": 1, "output": 1, "total": 2 } }
            ]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/b/stats/memories-timeseries"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/default/banks/b/llm-requests/stats"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let module = HindsightModule::new(HindsightConfig {
        api_url: server.uri(),
        check_for_updates: false,
        ..HindsightConfig::default()
    });
    module.set_view_open(true).await;

    let t0 = chrono::Utc::now();
    let s1 = module.poll_once_at(false, t0).await;
    assert!(s1.history.partial);
    assert_eq!(a_mem_calls.load(Ordering::SeqCst), 1);

    // At t0 + 10s, bank A entry is fresh and remains cached
    let _ = module.poll_once_at(false, t0 + chrono::Duration::seconds(10)).await;
    assert_eq!(a_mem_calls.load(Ordering::SeqCst), 1);

    // At t0 + 65s, even though history_at stayed None due to bank B failing, bank A expires and refetches
    let _ = module.poll_once_at(false, t0 + chrono::Duration::seconds(65)).await;
    assert_eq!(a_mem_calls.load(Ordering::SeqCst), 2);
}
