use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Mutex},
};

use thukit_engine::telemetry::{
    EngineLogLevel, EngineLogRecord, LogConfig, LogSession, attach_app_log_sink,
    detach_app_log_sink, is_app_log_sink_attached, is_sensitive_log_key, normalize_log_target,
    scrub_log_value, set_app_log_level,
};

static GLOBAL_LOG_TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn telemetry_redaction_key_denylist_and_value_scrubber() {
    for key in [
        "password",
        "PASSWD",
        "client_secret",
        "access_token",
        "cookie",
        "Set_Cookie",
        "Authorization",
        "cas_ticket",
        "csrf_token",
        "session_id",
        "JSESSIONID",
        "response_body",
        "raw_html",
        "username",
        "user_phone",
        "id_card",
        "card_no",
    ] {
        assert!(
            is_sensitive_log_key(key),
            "expected key `{key}` to be classified as sensitive"
        );
    }

    for safe_key in [
        "operation",
        "service",
        "duration_ms",
        "http_status",
        "cookie_updated",
        "csrf_present",
        "ticket_present",
        "session_recovery_us",
        "body_read_us",
        "binary_body_bytes",
    ] {
        assert!(
            !is_sensitive_log_key(safe_key),
            "expected metadata key `{safe_key}` to remain non-sensitive"
        );
    }

    assert_eq!(
        scrub_log_value("https://id.tsinghua.edu.cn/login?ticket=ST-123&next=/home#top"),
        "https://id.tsinghua.edu.cn/login?[REDACTED]#top"
    );
    assert_eq!(
        scrub_log_value("GET /api/user?foo=bar&baz=1 ok"),
        "GET /api/user?[REDACTED] ok"
    );
    assert_eq!(
        scrub_log_value("auth header Bearer eyJhbGciOiJIUzI1NiJ9.secret.sig done"),
        "auth header Bearer [REDACTED] done"
    );
    assert_eq!(
        scrub_log_value("Cookie: JSESSIONID=abc123; sid=xyz\nnext-line"),
        "Cookie: [REDACTED]\nnext-line"
    );
    assert_eq!(
        scrub_log_value("Set-Cookie: session=topsecret; HttpOnly"),
        "Set-Cookie: [REDACTED]"
    );

    let long_utf8 = "清".repeat(600);
    let scrubbed = scrub_log_value(&long_utf8);
    assert!(scrubbed.chars().count() <= 512);
    assert!(scrubbed.ends_with("..."));

    assert_eq!(
        normalize_log_target("thukit_engine::service_cache"),
        "thukit::service_cache"
    );
    assert_eq!(normalize_log_target("thukit::http"), "thukit::http");
    assert_eq!(normalize_log_target("hyper::client"), "hyper::client");
}

#[test]
fn telemetry_sink_swap_monotonic_seq_redaction_and_filtering() {
    let _guard = GLOBAL_LOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let sink_a_records: Arc<Mutex<Vec<EngineLogRecord>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_a_clone = Arc::clone(&sink_a_records);
    attach_app_log_sink(
        EngineLogLevel::Info,
        Box::new(move |record| {
            sink_a_clone.lock().unwrap().push(record);
        }),
    );
    assert!(is_app_log_sink_attached());
    set_app_log_level(EngineLogLevel::Info, Some(HashMap::new()));

    // First-party INFO should pass; DEBUG should be filtered at INFO.
    tracing::info!(
        target: "thukit_engine::service_cache",
        password = "super-secret-password",
        cookie = "JSESSIONID=abc",
        ticket = "ST-999",
        url = "https://learn.tsinghua.edu.cn/home?ticket=ST-999&uid=42",
        "auth check Bearer tok_abc123"
    );
    tracing::debug!(target: "thukit::http", event = "should_be_filtered_at_info");
    // Noisy third-party crate should be filtered by default.
    tracing::warn!(target: "reqwest::connect", "noisy reqwest warning");
    tracing::warn!(target: "hyper::proto::h1", "noisy hyper warning");

    let a_first = sink_a_records.lock().unwrap().clone();
    assert_eq!(a_first.len(), 1, "expected exactly 1 record on sink A");
    let rec = &a_first[0];
    assert_eq!(rec.source, "rust");
    assert_eq!(rec.target, "thukit::service_cache");
    assert_eq!(rec.level, EngineLogLevel::Info);
    assert!(rec.timestamp_ms > 0);
    assert!(rec.message.contains("Bearer [REDACTED]"));
    assert!(!rec.message.contains("tok_abc123"));
    let fields_json = rec.fields_json.as_deref().expect("fields_json present");
    assert!(!fields_json.contains("super-secret-password"));
    assert!(!fields_json.contains("JSESSIONID=abc"));
    assert!(!fields_json.contains("ST-999"));
    assert!(fields_json.contains("?[REDACTED]"));

    // Hot-swap to Sink B (simulates Flutter hot-restart): zero duplication!
    let sink_b_records: Arc<Mutex<Vec<EngineLogRecord>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_b_clone = Arc::clone(&sink_b_records);
    attach_app_log_sink(
        EngineLogLevel::Info,
        Box::new(move |record| {
            sink_b_clone.lock().unwrap().push(record);
        }),
    );

    tracing::warn!(target: "thukit::api", event = "after_swap", outcome = "ok");

    assert_eq!(
        sink_a_records.lock().unwrap().len(),
        1,
        "old sink A must not receive records after swap"
    );
    let b_after_swap = sink_b_records.lock().unwrap().clone();
    assert_eq!(b_after_swap.len(), 1, "new sink B must receive exactly 1 record");
    assert!(
        b_after_swap[0].seq > a_first[0].seq,
        "seq must be strictly monotonic across sink swaps"
    );

    // Dynamic module overrides: enable DEBUG for `http` and `hyper`, keep default INFO.
    let mut overrides = HashMap::new();
    overrides.insert("http".to_owned(), EngineLogLevel::Debug);
    overrides.insert("hyper".to_owned(), EngineLogLevel::Debug);
    set_app_log_level(EngineLogLevel::Info, Some(overrides));

    tracing::debug!(target: "thukit::http", event = "http_debug_allowed");
    tracing::debug!(target: "thukit::api", event = "api_debug_still_filtered");
    tracing::debug!(target: "hyper::client", "hyper_override_allowed");
    tracing::warn!(target: "rustls::conn", "rustls_still_filtered");

    let b_all = sink_b_records.lock().unwrap().clone();
    assert_eq!(b_all.len(), 3, "expected 2 additional records with overrides");
    assert_eq!(b_all[1].target, "thukit::http");
    assert_eq!(b_all[1].level, EngineLogLevel::Debug);
    assert_eq!(b_all[2].target, "hyper::client");
    assert_eq!(b_all[2].level, EngineLogLevel::Debug);
    assert!(b_all[0].seq < b_all[1].seq && b_all[1].seq < b_all[2].seq);

    // Reset overrides and detach cleanly.
    set_app_log_level(EngineLogLevel::Info, Some(HashMap::new()));
    detach_app_log_sink();
    assert!(!is_app_log_sink_attached());
}

#[test]
fn telemetry_standalone_log_session_writes_only_events_jsonl() {
    let tmp_root = std::env::temp_dir().join(format!(
        "thukit-telemetry-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let mut session = LogSession::start(&tmp_root, LogConfig::parse("info", false).unwrap())
        .expect("start standalone LogSession");

    tracing::dispatcher::with_default(&session.dispatch, || {
        tracing::info!(target: "thukit::api", event = "cli_info_event");
        tracing::warn!(
            target: "thukit_engine::transport",
            password = "cli-secret-password",
            "cli warning with query https://example.com/a?token=xyz"
        );
    });
    session.flush();

    let events_file = session.directory.join("events.000001.jsonl");
    let errors_file = session.directory.join("errors.000001.jsonl");
    assert!(events_file.exists(), "events.000001.jsonl must exist");
    assert!(
        !errors_file.exists(),
        "errors.000001.jsonl must not be created (zero duplication)"
    );

    let content = fs::read_to_string(&events_file).expect("read events.000001.jsonl");
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(lines.len(), 2, "expected 2 JSONL lines (info + warn)");
    assert!(!content.contains("cli-secret-password"));
    assert!(!content.contains("token=xyz"));
    assert!(content.contains("?[REDACTED]"));

    let _ = fs::remove_dir_all(&tmp_root);
}
