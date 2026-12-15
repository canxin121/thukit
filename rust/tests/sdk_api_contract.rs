//! Offline contract tests for `thukit::sdk_api` (`ClientHandle`, pure helpers,
//! parameter boundary validation, unauthenticated error-code mapping, and JSON contracts).

use std::collections::BTreeSet;
use thukit::sdk_api::{
    canonical_webview_entries, laundry_providers, water_brands, AccountStateDto, ClientHandle,
    ReadPolicyDto,
};

fn memory_handle() -> ClientHandle {
    ClientHandle::new(None, None, None, None, None, None, None)
        .expect("memory-only ClientHandle should construct cleanly")
}

#[test]
fn client_handle_constructor_rejects_mismatched_and_unsafe_paths() {
    let err = ClientHandle::new(
        None,
        None,
        None,
        Some("/tmp/thukit-profile-only".to_owned()),
        None,
        None,
        None,
    )
    .err()
    .expect("profile root without namespace must fail");
    assert_eq!(err.code, "invalid_input");
    assert!(!err.service.is_empty());
    assert!(!err.diagnostic_id.is_empty());

    let err = ClientHandle::new(
        None,
        Some("/tmp/thukit-cred-only".to_owned()),
        None,
        None,
        None,
        None,
        None,
    )
    .err()
    .expect("credential root without namespace must fail");
    assert_eq!(err.code, "invalid_input");

    let err = ClientHandle::new(
        None,
        None,
        None,
        None,
        None,
        Some("relative/session/dir".to_owned()),
        None,
    )
    .err()
    .expect("relative identity_session_root must fail");
    assert_eq!(err.code, "invalid_input");

    let err = ClientHandle::new(
        None,
        None,
        None,
        None,
        None,
        Some("/tmp/thukit/../escape".to_owned()),
        None,
    )
    .err()
    .expect("parent-dir identity_session_root must fail");
    assert_eq!(err.code, "invalid_input");

    let err = ClientHandle::new(
        None,
        None,
        None,
        None,
        None,
        None,
        Some("namespace-without-root".to_owned()),
    )
    .err()
    .expect("identity_session_namespace without root must fail");
    assert_eq!(err.code, "invalid_input");
}

#[test]
fn pure_catalog_helpers_satisfy_contract() {
    let entries = canonical_webview_entries();
    assert!(
        entries.len() >= 50,
        "expected canonical WebView catalog to be populated, got {}",
        entries.len()
    );
    let mut keys = BTreeSet::new();
    for entry in &entries {
        assert!(!entry.key.trim().is_empty(), "webview key must be non-empty");
        assert!(
            !entry.display_name.trim().is_empty(),
            "webview display_name must be non-empty"
        );
        assert!(
            entry.url.starts_with("http://") || entry.url.starts_with("https://"),
            "webview url must be http(s): {}",
            entry.url
        );
        assert!(
            keys.insert(entry.key.clone()),
            "duplicate webview entry key: {}",
            entry.key
        );
    }

    let laundry = laundry_providers();
    assert!(!laundry.is_empty(), "laundry_providers must be non-empty");
    let mut laundry_keys = BTreeSet::new();
    for item in &laundry {
        assert!(!item.key.trim().is_empty());
        assert!(!item.label.trim().is_empty());
        assert!(laundry_keys.insert(item.key.clone()));
    }

    let water = water_brands();
    assert!(!water.is_empty(), "water_brands must be non-empty");
    let mut water_keys = BTreeSet::new();
    for item in &water {
        assert!(!item.key.trim().is_empty());
        assert!(!item.label.trim().is_empty());
        assert!(water_keys.insert(item.key.clone()));
    }
}

#[test]
fn builtin_campus_bus_snapshot_json_contract() {
    let mut handle = memory_handle();
    let status = handle.auth_status();
    assert_eq!(status.identity.state, AccountStateDto::SignedOut);
    assert_eq!(status.self_service.state, AccountStateDto::SignedOut);

    let raw = handle
        .campus_bus_builtin_snapshot_json()
        .expect("builtin campus bus snapshot should serialize cleanly");
    let parsed: serde_json::Value =
        serde_json::from_str(&raw).expect("campus_bus_builtin_snapshot_json must be valid JSON");
    assert!(parsed.is_object(), "snapshot must be a JSON object");
    assert_eq!(parsed.get("is_fallback").and_then(|v| v.as_bool()), Some(true));
    let routes = parsed
        .get("routes")
        .and_then(|v| v.as_array())
        .expect("routes must be an array");
    assert!(!routes.is_empty(), "builtin snapshot must include routes");
    assert!(
        routes[0]
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false),
        "first route must have a non-empty name"
    );
}

#[tokio::test]
async fn unauthenticated_calls_map_to_stable_sdk_errors() {
    let mut handle = memory_handle();

    let err = handle
        .learn_courses()
        .await
        .expect_err("unauthenticated learn_courses must fail");
    assert_eq!(err.service, "learn");
    assert!(!err.code.is_empty());
    assert!(!err.diagnostic_id.is_empty());

    let err = handle
        .learn_homework_grades("nonexistent-course-ref".to_owned())
        .await
        .expect_err("invalid course_reference_id must fail");
    assert_eq!(err.service, "learn");
    assert!(
        matches!(
            err.code.as_str(),
            "context_mismatch" | "invalid_input" | "auth_required"
        ),
        "unexpected error code: {}",
        err.code
    );

    let err = handle
        .overview_day("not-a-date".to_owned(), ReadPolicyDto::CacheOnly)
        .await
        .expect_err("invalid date in overview_day must fail");
    assert_eq!(err.code, "invalid_input");

    let err = handle
        .overview_day("2026-12-15".to_owned(), ReadPolicyDto::CacheOnly)
        .await
        .expect_err("cache-only overview_day without session/cache must fail");
    assert!(
        matches!(err.code.as_str(), "auth_required" | "cache_miss"),
        "unexpected overview_day error code: {}",
        err.code
    );

    let err = handle
        .info_user_profile_json()
        .await
        .expect_err("unauthenticated info_user_profile_json must fail");
    assert!(
        matches!(err.service.as_str(), "info" | "news"),
        "unexpected service: {}",
        err.service
    );
    assert!(!err.code.is_empty());

    let err = handle
        .info_workbench_summary_json()
        .await
        .expect_err("unauthenticated info_workbench_summary_json must fail");
    assert!(
        matches!(err.service.as_str(), "info" | "news"),
        "unexpected service: {}",
        err.service
    );
    assert!(!err.code.is_empty());
}

#[tokio::test]
async fn sdk_api_parameter_boundary_validation() {
    let mut handle = memory_handle();

    let err = handle
        .info_event_attachment_url_json("   ".to_owned())
        .await
        .expect_err("blank wjid must be rejected");
    assert!(
        matches!(err.code.as_str(), "invalid_input" | "session_required" | "auth_required"),
        "unexpected code for blank wjid: {}",
        err.code
    );

    let err = handle
        .info_xjg_department_detail_json("".to_owned())
        .await
        .expect_err("empty dwbh must be rejected");
    assert!(
        matches!(err.code.as_str(), "invalid_input" | "session_required" | "auth_required"),
        "unexpected code for empty dwbh: {}",
        err.code
    );

    let err = handle
        .info_workbench_favorite_event_count("invalid_window".to_owned())
        .await
        .expect_err("invalid favorite event window must be rejected");
    assert_eq!(err.code, "invalid_input");

    let err = handle
        .info_service_hall_resolve_online_launch_json("".to_owned())
        .await
        .expect_err("empty yyfw_id must be rejected");
    assert!(
        matches!(err.code.as_str(), "invalid_input" | "session_required" | "auth_required"),
        "unexpected code for empty yyfw_id: {}",
        err.code
    );
}
