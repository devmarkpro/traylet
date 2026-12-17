use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::TempDir;
use traylet_core::config::{
    canonical_lock_path, resolve_config_path_with_env, AppConfig, ConfigError, ConfigStore,
};
use traylet_core::net::{
    build_safe_http_client, clean_token, fetch_bounded_bytes, is_canonical_loopback_host,
    is_safe_external_url, normalize_base_url, token_allowed_for_url, FetchError,
};
use traylet_core::schema::{
    validate_module_table, ConfigField, ConfigSchema, ConfigSection, FieldKind, FieldValue,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[test]
fn load_missing_file_returns_none() {
    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let loaded = ConfigStore::load(&cfg_path).unwrap();
    assert!(loaded.is_none());
}

#[test]
fn save_atomic_preserves_unknown_keys_and_forbids_start_at_login() {
    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("traylet").join("config.toml");
    fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();
    let seed = r#"
version = 1
custom_top_level = "keep-me"

[general]
idle_teardown_secs = 60
future_general_flag = true

[modules.workhours]
enabled = true
api_url = "http://localhost:5600"
future_module_note = "preserve-me"

[modules.future_mod]
enabled = false
endpoint = "http://127.0.0.1:7777"
"#;
    fs::write(&cfg_path, seed).unwrap();

    let mut cfg = ConfigStore::load(&cfg_path).unwrap().unwrap();
    assert_eq!(cfg.general.idle_teardown_secs, 60);
    cfg.general.idle_teardown_secs = 30;
    ConfigStore::save_atomic(&cfg_path, &cfg).unwrap();

    let saved = fs::read_to_string(&cfg_path).unwrap();
    assert!(saved.contains("custom_top_level = \"keep-me\""));
    assert!(saved.contains("future_general_flag = true"));
    assert!(saved.contains("future_module_note = \"preserve-me\""));
    assert!(saved.contains("[modules.future_mod]"));
    assert!(saved.contains("idle_teardown_secs = 30"));
    assert!(!saved.contains("start_at_login"));
}

#[test]
fn load_corrupt_toml_returns_error_without_modifying_file() {
    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let bad = "version = [unclosed";
    fs::write(&cfg_path, bad).unwrap();

    let err = ConfigStore::load(&cfg_path).unwrap_err();
    assert!(matches!(err, ConfigError::Parse(_)));
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), bad);
}

#[test]
fn idle_teardown_clamps_to_15_300_and_defaults_to_45() {
    let default_cfg = AppConfig::default();
    assert_eq!(default_cfg.general.idle_teardown_secs, 45);

    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("config.toml");
    fs::write(
        &cfg_path,
        "version = 1\n[general]\nidle_teardown_secs = 2\n",
    )
    .unwrap();
    let low = ConfigStore::load(&cfg_path).unwrap().unwrap();
    assert_eq!(low.general.idle_teardown_secs, 15);

    fs::write(
        &cfg_path,
        "version = 1\n[general]\nidle_teardown_secs = 9999\n",
    )
    .unwrap();
    let high = ConfigStore::load(&cfg_path).unwrap().unwrap();
    assert_eq!(high.general.idle_teardown_secs, 300);
}

#[test]
fn resolve_config_path_respects_cli_then_env_then_xdg() {
    let cli = Path::new("/tmp/custom-cli.toml");
    assert_eq!(
        resolve_config_path_with_env(Some(cli), Some("/tmp/env.toml"), Some("/tmp/xdg")),
        cli
    );
    assert_eq!(
        resolve_config_path_with_env(None, Some("/tmp/env.toml"), Some("/tmp/xdg")),
        Path::new("/tmp/env.toml")
    );
    #[cfg(not(target_os = "windows"))]
    assert_eq!(
        resolve_config_path_with_env(None, None, Some("/tmp/xdg")),
        Path::new("/tmp/xdg/traylet/config.toml")
    );
}

#[test]
fn loopback_host_validation_rejects_lookalikes() {
    assert!(is_canonical_loopback_host("localhost"));
    assert!(is_canonical_loopback_host("LOCALHOST"));
    assert!(is_canonical_loopback_host("::1"));
    assert!(is_canonical_loopback_host("[::1]"));
    assert!(is_canonical_loopback_host("127.0.0.1"));
    assert!(is_canonical_loopback_host("127.255.0.1"));
    assert!(!is_canonical_loopback_host("127.example.com"));
    assert!(!is_canonical_loopback_host("127.0.0.01"));
    assert!(!is_canonical_loopback_host("127.0.0.256"));
    assert!(!is_canonical_loopback_host("localhost."));
    assert!(!is_canonical_loopback_host("127.0.0.1."));
    assert!(!is_canonical_loopback_host("10.0.0.5"));
    assert!(!is_canonical_loopback_host(""));
}

#[test]
fn url_normalization_and_token_rules_work() {
    assert_eq!(
        normalize_base_url("  http://127.0.0.1:8888/  "),
        "http://127.0.0.1:8888"
    );
    assert_eq!(normalize_base_url("ftp://127.0.0.1:8888"), "");
    assert_eq!(normalize_base_url("http://user:pass@localhost:8888"), "");
    assert_eq!(normalize_base_url("http://localhost:8888?x=1"), "");

    assert!(token_allowed_for_url("https://api.example.com"));
    assert!(token_allowed_for_url("http://127.0.0.1:8888"));
    assert!(token_allowed_for_url("http://localhost:8888"));
    assert!(!token_allowed_for_url("http://127.example.com:8888"));
    assert!(!token_allowed_for_url("http://10.0.0.5:8888"));

    assert_eq!(clean_token("  Bearer abc123\nsecond line"), "abc123");
    assert_eq!(clean_token("bearer   tok_xyz  "), "tok_xyz");
    assert_eq!(clean_token("bad token with spaces"), "");
    assert_eq!(clean_token(&"a".repeat(4097)), "");
}

#[tokio::test]
async fn safe_http_client_refuses_off_origin_redirect_and_caps_2_mib() {
    let server_a = MockServer::start().await;
    let server_b = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/redirect"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{}/target", server_b.uri())),
        )
        .mount(&server_a)
        .await;

    Mock::given(method("GET"))
        .and(path("/huge"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b'x'; 2 * 1024 * 1024 + 1]))
        .mount(&server_a)
        .await;

    let client = build_safe_http_client().unwrap();

    let redir_err = fetch_bounded_bytes(
        &client,
        reqwest::Method::GET,
        &format!("{}/redirect", server_a.uri()),
        Some("secret-token"),
        "application/json",
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(redir_err, FetchError::Redirected));

    let huge_err = fetch_bounded_bytes(
        &client,
        reqwest::Method::GET,
        &format!("{}/huge", server_a.uri()),
        None,
        "application/json",
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(huge_err, FetchError::TooLarge));
}

#[test]
fn schema_validation_enforces_int_bounds_and_url_format() {
    let schema = ConfigSchema {
        sections: vec![ConfigSection {
            id: "general".into(),
            title: "General".into(),
            description: None,
            fields: vec![
                ConfigField {
                    key: "daily_goal_hours".into(),
                    label: "Daily Goal".into(),
                    description: None,
                    kind: FieldKind::Int {
                        min: 1,
                        max: 16,
                        unit: Some("hours".into()),
                    },
                    default: FieldValue::Int(8),
                    required: true,
                    placeholder: None,
                },
                ConfigField {
                    key: "api_url".into(),
                    label: "API URL".into(),
                    description: None,
                    kind: FieldKind::Url { allow_empty: false },
                    default: FieldValue::String("http://localhost:5600".into()),
                    required: true,
                    placeholder: None,
                },
            ],
        }],
    };

    let mut bad_table = toml::map::Map::new();
    bad_table.insert("daily_goal_hours".into(), toml::Value::Integer(24));
    bad_table.insert("api_url".into(), toml::Value::String("not-a-url".into()));
    let errs = validate_module_table(&schema, &bad_table);
    assert_eq!(errs.len(), 2);

    let mut good_table = toml::map::Map::new();
    good_table.insert("daily_goal_hours".into(), toml::Value::Integer(8));
    good_table.insert(
        "api_url".into(),
        toml::Value::String("http://localhost:5600".into()),
    );
    let ok_errs = validate_module_table(&schema, &good_table);
    assert!(ok_errs.is_empty());

    let _unused: BTreeMap<String, String> = BTreeMap::new();
}

#[test]
fn canonical_lock_path_matches_before_and_after_file_creation() {
    let dir = TempDir::new().unwrap();
    let nested = dir.path().join("sub").join("nested").join("config.toml");
    let before = canonical_lock_path(&nested);
    fs::create_dir_all(nested.parent().unwrap()).unwrap();
    fs::write(&nested, "version = 1\n").unwrap();
    let after = canonical_lock_path(&nested);
    assert_eq!(before, after);

    // Dot segments also normalize consistently
    let dotted = dir.path().join("sub").join(".").join("nested").join("config.toml");
    assert_eq!(canonical_lock_path(&dotted), after);
}

#[test]
fn safe_external_url_allows_only_http_and_https() {
    assert!(is_safe_external_url("http://127.0.0.1:9999/banks/test"));
    assert!(is_safe_external_url("https://github.com/hindsightai/hindsight/releases"));
    assert!(!is_safe_external_url("file:///etc/passwd"));
    assert!(!is_safe_external_url("javascript:alert(1)"));
    assert!(!is_safe_external_url("ms-msdt:/id"));
    assert!(!is_safe_external_url("not a url"));
}

#[test]
fn inline_tables_preserve_unknown_keys_on_save() {
    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("config.toml");
    let seed = r#"
version = 1
general = { idle_teardown_secs = 60, custom_general = "keep-inline" }
modules = { workhours = { enabled = true, api_url = "http://localhost:5600", custom_wh = 99 } }
"#;
    fs::write(&cfg_path, seed).unwrap();

    let mut cfg = ConfigStore::load(&cfg_path).unwrap().unwrap();
    cfg.general.idle_teardown_secs = 35;
    ConfigStore::save_atomic(&cfg_path, &cfg).unwrap();

    let saved = fs::read_to_string(&cfg_path).unwrap();
    assert!(saved.contains("custom_general = \"keep-inline\""));
    assert!(saved.contains("custom_wh = 99"));
    assert!(saved.contains("idle_teardown_secs = 35"));
}

#[cfg(unix)]
#[test]
fn save_atomic_preserves_symlink_target() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("real-config.toml");
    let link = dir.path().join("config.toml");
    fs::write(&target, "version = 1\n[general]\nidle_teardown_secs = 45\n").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let mut cfg = ConfigStore::load(&link).unwrap().unwrap();
    cfg.general.idle_teardown_secs = 90;
    ConfigStore::save_atomic(&link, &cfg).unwrap();

    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    let target_text = fs::read_to_string(&target).unwrap();
    assert!(target_text.contains("idle_teardown_secs = 90"));
}
