//! Offline contract tests for `thukit::sdk_api` (`ClientHandle`, pure helpers,
//! parameter boundary validation, unauthenticated error-code mapping, and JSON contracts).

use std::collections::BTreeSet;
use thukit::sdk_api::{
    canonical_webview_entries, canonical_webview_url, info_service_hall_detail_url,
    laundry_providers, laundry_statuses, suggest_identity_login_stage, thos_service_webview_url,
    water_brands, AccountStateDto, ClientHandle, NetworkAccessMethodDto,
    ReadPolicyDto, SelfServiceLoginPhaseDto,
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

#[test]
fn url_helpers_and_pure_option_catalogs() {
    let entries = canonical_webview_entries();
    let first_key = entries[0].key.clone();
    let resolved = canonical_webview_url(first_key).expect("known webview key must resolve");
    assert!(resolved.starts_with("http://") || resolved.starts_with("https://"));
    assert!(canonical_webview_url("nonexistent_flow_key_xyz".to_owned()).is_none());

    let thos_url = thos_service_webview_url("svc123".to_owned()).expect("valid THOS service id");
    assert!(thos_url.starts_with("https://"));
    assert!(thos_url.contains("svc123"));
    assert_eq!(
        thos_service_webview_url("   ".to_owned()).unwrap_err().code,
        "invalid_input"
    );

    let hall_url = info_service_hall_detail_url("sx999".to_owned()).expect("valid sxid");
    assert!(hall_url.starts_with("https://"));
    assert!(hall_url.contains("sx999"));
    assert_eq!(
        info_service_hall_detail_url("".to_owned()).unwrap_err().code,
        "invalid_input"
    );

    let statuses = laundry_statuses();
    assert!(!statuses.is_empty(), "laundry_statuses must be non-empty");
    assert!(statuses.iter().all(|s| !s.key.trim().is_empty() && !s.label.trim().is_empty()));

    let handle = memory_handle();
    let labels = handle.water_brand_labels();
    assert_eq!(labels.len(), water_brands().len());

    assert!(suggest_identity_login_stage("".to_owned()).is_none());
    assert!(suggest_identity_login_stage("   ".to_owned()).is_none());
    let _stage = suggest_identity_login_stage("2024000001".to_owned());
}

#[test]
fn ics_export_helpers_contract() {
    let mut handle = memory_handle();

    let err = handle
        .export_info_event_ics("{not valid json".to_owned())
        .unwrap_err();
    assert_eq!(err.code, "invalid_input");

    let err = handle
        .learn_build_ics_calendar("TestCal".to_owned(), "not-json".to_owned())
        .unwrap_err();
    assert_eq!(err.code, "invalid_input");

    let ics = handle
        .learn_build_ics_calendar("ThuKit Test".to_owned(), "[]".to_owned())
        .expect("empty learn ICS events JSON must build VCALENDAR");
    assert!(ics.contains("BEGIN:VCALENDAR"));
    assert!(ics.contains("END:VCALENDAR"));
    assert!(ics.contains("ThuKit Test"));
}

#[test]
fn offline_experience_preferences_and_network_profiles_roundtrip() {
    let tmp = std::env::temp_dir().join(format!(
        "thukit_sdk_contract_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    let root = tmp.to_string_lossy().into_owned();

    let mut handle = ClientHandle::new(
        Some(root.clone()),
        Some(root.clone()),
        Some("contract-cred".to_owned()),
        Some(root.clone()),
        Some("contract-prof".to_owned()),
        None,
        None,
    )
    .expect("ClientHandle with isolated temp roots must initialize");

    let pref_err = handle
        .load_experience_preferences()
        .expect_err("load_experience_preferences when signed out must require session");
    assert_eq!(pref_err.code, "session_required");

    assert!(handle.network_profiles().is_empty());
    let created = handle
        .save_network_profile(
            "Dorm".to_owned(),
            "alice".to_owned(),
            NetworkAccessMethodDto::Portal,
            Some("test-pw-only".to_owned()),
        )
        .expect("save_network_profile must succeed");
    assert_eq!(created.label, "Dorm");
    assert_eq!(created.method, NetworkAccessMethodDto::Portal);
    assert!(created.has_saved_password);

    let list = handle.network_profiles();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, created.id);

    let updated = handle
        .update_network_profile(
            created.id.clone(),
            "Lab".to_owned(),
            "alice2".to_owned(),
            NetworkAccessMethodDto::Portal,
            Some("updated-pw-only".to_owned()),
        )
        .expect("update_network_profile must succeed");
    assert_eq!(updated.label, "Lab");
    assert!(updated.has_saved_password);

    let fill = handle
        .prepare_network_profile_fill(created.id.clone())
        .expect("prepare_network_profile_fill must succeed");
    let fields = fill.form_fields();
    assert_eq!(fields.username, "alice2");
    assert!(handle.is_current_network_profile_fill(&fill));
    let pw_handle = handle
        .network_profile_password_for_fill(&fill)
        .expect("network_profile_password_for_fill must succeed")
        .expect("saved password handle must be present");
    assert_eq!(pw_handle.expose_for_form(), "updated-pw-only");

    assert!(handle
        .delete_network_profile(created.id)
        .expect("delete_network_profile must succeed"));
    assert!(handle.network_profiles().is_empty());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn signed_out_interaction_and_logout_state_contract() {
    let mut handle = memory_handle();
    assert!(handle
        .identity_interaction()
        .expect("identity_interaction must succeed")
        .is_none());
    assert!(handle.campus_card_pending_interaction().is_none());
    assert!(!handle.campus_card_cancel_password_challenge());
    assert_eq!(
        handle.self_service_login_phase(),
        SelfServiceLoginPhaseDto::RestartRequired
    );
    handle.cancel_self_service_login();
    let st1 = handle.logout_identity().expect("logout_identity must succeed");
    assert_eq!(st1.identity.state, AccountStateDto::SignedOut);
    let st2 = handle.logout_self_service();
    assert_eq!(st2.self_service.state, AccountStateDto::SignedOut);
    let st3 = handle.logout_all().expect("logout_all must succeed");
    assert_eq!(st3.identity.state, AccountStateDto::SignedOut);
    assert_eq!(st3.self_service.state, AccountStateDto::SignedOut);
}

#[tokio::test]
async fn unauthenticated_domain_methods_return_structured_sdk_errors() {
    let mut handle = memory_handle();

    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    checks.push((
        "registrar_grades",
        Box::pin(handle.registrar_grades()).await.unwrap_err(),
    ));
    checks.push((
        "registrar_semester_schedule",
        Box::pin(handle.registrar_semester_schedule())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "registrar_exams",
        Box::pin(handle.registrar_exams()).await.unwrap_err(),
    ));
    checks.push((
        "library_directory",
        Box::pin(handle.library_directory()).await.unwrap_err(),
    ));
    checks.push((
        "library_reservations",
        Box::pin(handle.library_reservations()).await.unwrap_err(),
    ));
    checks.push((
        "campus_card_account",
        Box::pin(handle.campus_card_account()).await.unwrap_err(),
    ));
    checks.push((
        "electricity_remainder",
        Box::pin(handle.electricity_remainder()).await.unwrap_err(),
    ));
    checks.push((
        "sports_venue_user_credit_json",
        Box::pin(handle.sports_venue_user_credit_json(1, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "bank_finance_comprehensive_summary_json",
        Box::pin(handle.bank_finance_comprehensive_summary_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_count_json",
        Box::pin(handle.info_service_hall_count_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_template_json",
        Box::pin(handle.info_department_template_json("100".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "classroom_my_applications_json",
        Box::pin(handle.classroom_my_applications_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "mail_user_attrs_json",
        Box::pin(handle.mail_user_attrs_json("".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in checks {
        assert!(!err.code.is_empty(), "{name}: error code must not be empty");
        assert!(!err.service.is_empty(), "{name}: service must not be empty");
        assert!(
            !err.diagnostic_id.is_empty(),
            "{name}: diagnostic_id must not be empty"
        );
    }
}

#[tokio::test]
async fn write_and_high_risk_sdk_methods_fail_closed_offline() {
    let mut handle = memory_handle();

    let err = handle
        .library_set_socket_state("bad-avail-ref".to_owned(), "bad-seat-ref".to_owned(), true)
        .await
        .expect_err("library_set_socket_state without valid ref/session must fail closed");
    assert!(
        matches!(
            err.code.as_str(),
            "context_mismatch" | "invalid_input" | "auth_required" | "session_required"
        ),
        "unexpected library_set_socket_state code: {}",
        err.code
    );

    let err = handle
        .sports_make_order("bad-slot-ref".to_owned(), "1234".to_owned())
        .await
        .expect_err("sports_make_order without valid ref/session must fail closed");
    assert!(!err.code.is_empty());

    let err = handle
        .sports_update_phone("not-a-phone".to_owned())
        .await
        .expect_err("sports_update_phone with invalid phone must fail closed");
    assert!(
        matches!(
            err.code.as_str(),
            "invalid_input" | "auth_required" | "session_required"
        ),
        "unexpected sports_update_phone code: {}",
        err.code
    );
}
