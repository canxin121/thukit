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


fn assert_sdk_error_well_formed(name: &str, err: &thukit::sdk_api::SdkErrorDto) {
    assert!(!err.code.is_empty(), "{name}: error code must not be empty");
    assert!(!err.service.is_empty(), "{name}: service must not be empty");
    assert!(
        !err.diagnostic_id.is_empty(),
        "{name}: diagnostic_id must not be empty"
    );
}

#[test]
fn remaining_sync_preference_and_credential_helpers_contract() {
    use thukit::sdk_api::ExperiencePreferencesDto;

    let mut handle = memory_handle();
    let prefs = ExperiencePreferencesDto {
        compact: true,
        auto_refresh: false,
        preload: false,
        section_order: vec!["schedule".to_owned()],
        hidden_sections: vec![],
        pinned_services: vec![],
        dormitory: None,
        laundry_building: None,
    };
    let err = handle
        .save_experience_preferences(prefs)
        .expect_err("save_experience_preferences when signed out must require session");
    assert_eq!(err.code, "session_required");
    assert_sdk_error_well_formed("save_experience_preferences", &err);

    // Memory-only handle without credential store: forgetting credentials must either succeed cleanly or return structured error.
    if let Err(err) = handle.forget_saved_self_service_credentials("nonexistent-user".to_owned()) {
        assert_sdk_error_well_formed("forget_saved_self_service_credentials", &err);
    }
}

#[tokio::test]
async fn offline_contract_academic_learn() {

    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    // Learn domain
    checks.push((
        "learn_announcements",
        Box::pin(handle.learn_announcements("bad-course-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "learn_homework",
        Box::pin(handle.learn_homework("bad-course-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "learn_homework_detail",
        Box::pin(handle.learn_homework_detail("bad-hw-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "learn_files",
        Box::pin(handle.learn_files("bad-course-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "learn_file_categories",
        Box::pin(handle.learn_file_categories("bad-course-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "learn_discussions",
        Box::pin(handle.learn_discussions("bad-course-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "learn_save_file",
        Box::pin(handle.learn_save_file(
            "bad-file-ref".to_owned(),
            "/tmp/thukit_offline_dummy.bin".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "learn_mark_announcement_read",
        Box::pin(handle.learn_mark_announcement_read("c1".to_owned(), "a1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "learn_set_announcement_favorite",
        Box::pin(handle.learn_set_announcement_favorite("a1".to_owned(), true))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "learn_create_discussion_post",
        Box::pin(handle.learn_create_discussion_post(
            "c1".to_owned(),
            None,
            "title".to_owned(),
            "body".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "learn_reply_discussion",
        Box::pin(handle.learn_reply_discussion(
            "c1".to_owned(),
            "t1".to_owned(),
            None,
            "reply".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_registrar_assessment_graduate_yuketang() {
    use thukit::sdk_api::AssessmentAnswersDto;

    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    checks.push((
        "calendar_learn_terms",
        Box::pin(handle.calendar_learn_terms()).await.unwrap_err(),
    ));
    checks.push((
        "registrar_exam_course",
        Box::pin(handle.registrar_exam_course(
            "00000000".to_owned(),
            "0".to_owned(),
            "2025-2026-2".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "physical_exam_result",
        Box::pin(handle.physical_exam_result()).await.unwrap_err(),
    ));
    checks.push((
        "program_completion_result",
        Box::pin(handle.program_completion_result())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "assessment_list_result",
        Box::pin(handle.assessment_list_result()).await.unwrap_err(),
    ));
    checks.push((
        "assessment_form_result",
        Box::pin(handle.assessment_form_result("bad-form-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "assessment_submit",
        Box::pin(handle.assessment_submit(AssessmentAnswersDto {
            reference_id: "bad-form-ref".to_owned(),
            score: 5,
            comment: None,
            teachers: vec![],
            assistants: vec![],
        }))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "assessment_history_evaluations_json",
        Box::pin(handle.assessment_history_evaluations_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "course_score_result",
        Box::pin(handle.course_score_result("00000000".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "graduate_income_result",
        Box::pin(handle.graduate_income_result("2026-01".to_owned(), "2026-12".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "graduate_progress_overview_json",
        Box::pin(handle.graduate_progress_overview_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "graduate_english_transcript_json",
        Box::pin(handle.graduate_english_transcript_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "self_print_applications_json",
        Box::pin(handle.self_print_applications_json("transcript".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "download_self_print_transcript_pdf",
        Box::pin(handle.download_self_print_transcript_pdf("sq-bad".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_course_selection_and_yuketang() {
    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    // Course selection: invalid stage must be rejected as invalid_input
    let cs_err = Box::pin(handle.course_selection_selected_courses_json(
        "invalid_stage".to_owned(),
        "2025-2026-2".to_owned(),
    ))
    .await
    .unwrap_err();
    assert_eq!(cs_err.code, "invalid_input");
    checks.push(("course_selection_selected_courses_json", cs_err));

    let cs_wish_err = Box::pin(handle.course_selection_wish_list_json(
        "invalid_stage".to_owned(),
        "2025-2026-2".to_owned(),
    ))
    .await
    .unwrap_err();
    assert_eq!(cs_wish_err.code, "invalid_input");
    checks.push(("course_selection_wish_list_json", cs_wish_err));

    let cs_cat_err = Box::pin(handle.course_selection_search_catalog_json(
        "invalid_stage".to_owned(),
        "2025-2026-2".to_owned(),
        None,
        None,
        None,
        None,
        None,
        Some(1),
    ))
    .await
    .unwrap_err();
    assert_eq!(cs_cat_err.code, "invalid_input");
    checks.push(("course_selection_search_catalog_json", cs_cat_err));

    // Yuketang
    checks.push((
        "yuketang_user_info_json",
        Box::pin(handle.yuketang_user_info_json()).await.unwrap_err(),
    ));
    checks.push((
        "yuketang_courses_json",
        Box::pin(handle.yuketang_courses_json()).await.unwrap_err(),
    ));
    checks.push((
        "yuketang_learn_logs_json",
        Box::pin(handle.yuketang_learn_logs_json(1, 0, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "yuketang_card_detail_json",
        Box::pin(handle.yuketang_card_detail_json(1, 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "yuketang_presentation_json",
        Box::pin(handle.yuketang_presentation_json(1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "yuketang_replay_info_json",
        Box::pin(handle.yuketang_replay_info_json(1))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_library_classroom_reserves() {
    use thukit::sdk_api::LibraryDayDto;

    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    // Library seats / rooms
    checks.push((
        "library_floors",
        Box::pin(handle.library_floors("bad-lib-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_sections",
        Box::pin(handle.library_sections("bad-floor-ref".to_owned(), LibraryDayDto::Today))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_time_windows",
        Box::pin(handle.library_time_windows("bad-sec-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_seats",
        Box::pin(handle.library_seats("bad-win-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_sockets",
        Box::pin(handle.library_sockets("bad-avail-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_reserve",
        Box::pin(handle.library_reserve("bad-win-ref".to_owned(), "bad-seat-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_cancel",
        Box::pin(handle.library_cancel("bad-res-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_room_catalog_result",
        Box::pin(handle.library_room_catalog_result())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_room_records_result",
        Box::pin(handle.library_room_records_result(
            "2026-01-01".to_owned(),
            "2026-01-02".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "library_room_book",
        Box::pin(handle.library_room_book(
            1,
            1,
            vec![],
            "2026-12-20 09:00".to_owned(),
            "2026-12-20 10:00".to_owned(),
            "study".to_owned(),
            None,
            None,
            0,
            0,
            0,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "library_room_cancel_reservation",
        Box::pin(handle.library_room_cancel_reservation("bad-uuid".to_owned(), None))
            .await
            .unwrap_err(),
    ));

    // Classroom & Reserves
    checks.push((
        "classroom_buildings",
        Box::pin(handle.classroom_buildings()).await.unwrap_err(),
    ));
    checks.push((
        "classroom_availability",
        Box::pin(handle.classroom_availability("bad-bldg-ref".to_owned(), Some(1)))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "reserves_search_result",
        Box::pin(handle.reserves_search_result("physics".to_owned(), 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "reserves_detail_result",
        Box::pin(handle.reserves_detail_result("bad-book-ref".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_teaching_study_room() {

    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    // Teaching study room
    checks.push((
        "teaching_study_room_scenes_json",
        Box::pin(handle.teaching_study_room_scenes_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "teaching_study_room_choose_sites_json",
        Box::pin(handle.teaching_study_room_choose_sites_json("scene-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "teaching_study_room_availability_json",
        Box::pin(handle.teaching_study_room_availability_json(
            "scene-1".to_owned(),
            "2026-12-20".to_owned(),
            1,
            10,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "teaching_study_room_my_reservations_json",
        Box::pin(handle.teaching_study_room_my_reservations_json(1, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "teaching_study_room_history_reservations_json",
        Box::pin(handle.teaching_study_room_history_reservations_json(
            "2026".to_owned(),
            "2026-01-01".to_owned(),
            "2026-12-31".to_owned(),
            1,
            10,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "teaching_study_room_add_reserve_json",
        Box::pin(handle.teaching_study_room_add_reserve_json(
            "scene-1".to_owned(),
            "site-1".to_owned(),
            "2026-12-20".to_owned(),
            "09:00".to_owned(),
            "10:00".to_owned(),
            "study".to_owned(),
            vec![],
            None,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "teaching_study_room_cancel_reserve_json",
        Box::pin(handle.teaching_study_room_cancel_reserve_json("res-1".to_owned(), None))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_discover_lib() {
    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    // Discover Lib (authenticated user endpoints)
    checks.push((
        "discover_lib_loans_json",
        Box::pin(handle.discover_lib_loans_json(0, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "discover_lib_loan_history_json",
        Box::pin(handle.discover_lib_loan_history_json(0, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "discover_lib_requests_json",
        Box::pin(handle.discover_lib_requests_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "discover_lib_fines_json",
        Box::pin(handle.discover_lib_fines_json())
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_sports() {
    use thukit::sdk_api::VenueReserveTimeRangeDto;

    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    // Sports
    checks.push((
        "sports_resources_result",
        Box::pin(handle.sports_resources_result(
            "3998000".to_owned(),
            "4045681".to_owned(),
            "2026-12-20".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "sports_records_result",
        Box::pin(handle.sports_records_result()).await.unwrap_err(),
    ));
    checks.push((
        "sports_captcha",
        Box::pin(handle.sports_captcha()).await.unwrap_err(),
    ));
    checks.push((
        "sports_cancel_reservation",
        Box::pin(handle.sports_cancel_reservation("bad-res-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "sports_venue_period_availability_json",
        Box::pin(handle.sports_venue_period_availability_json(
            "scene-1".to_owned(),
            "site-1".to_owned(),
            "1".to_owned(),
            "2026-12-20".to_owned(),
            "2026-12-20".to_owned(),
            "09:00".to_owned(),
            "10:00".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "sports_venue_history_records_json",
        Box::pin(handle.sports_venue_history_records_json(
            "2026".to_owned(),
            "2026-01-01".to_owned(),
            "2026-12-31".to_owned(),
            1,
            10,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "sports_venue_add_reserve",
        Box::pin(handle.sports_venue_add_reserve(
            "scene-1".to_owned(),
            None,
            "site-1".to_owned(),
            None,
            "1".to_owned(),
            vec![],
            vec![VenueReserveTimeRangeDto {
                start_time: "09:00".to_owned(),
                end_time: "10:00".to_owned(),
            }],
            None,
            None,
            None,
            None,
            None,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "sports_venue_cancel_reserve",
        Box::pin(handle.sports_venue_cancel_reserve("res-1".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_finance_card_electricity_invoice_cloud_mail() {
    use thukit::sdk_api::{BankLedgerDto, CampusCardTransactionTypeDto};

    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    // Campus card & electricity
    checks.push((
        "campus_card_transactions",
        Box::pin(handle.campus_card_transactions(
            "2026-12-01".to_owned(),
            "2026-12-15".to_owned(),
            CampusCardTransactionTypeDto::Any,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "campus_card_submit_password",
        Box::pin(handle.campus_card_submit_password("000000".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "campus_card_report_loss",
        Box::pin(handle.campus_card_report_loss("000000".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "campus_card_cancel_loss",
        Box::pin(handle.campus_card_cancel_loss("000000".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "campus_card_change_transaction_password",
        Box::pin(
            handle.campus_card_change_transaction_password("000000".to_owned(), "111111".to_owned()),
        )
        .await
        .unwrap_err(),
    ));
    checks.push((
        "campus_card_modify_spending_limit",
        Box::pin(handle.campus_card_modify_spending_limit("000000".to_owned(), 5000, 10000))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "campus_card_top_up_from_bank",
        Box::pin(handle.campus_card_top_up_from_bank(1000))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "electricity_payment_history",
        Box::pin(handle.electricity_payment_history())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "electricity_reset_home_password",
        Box::pin(handle.electricity_reset_home_password("123456".to_owned()))
            .await
            .unwrap_err(),
    ));

    // Bank & Invoice
    checks.push((
        "bank_payment_ledger_result",
        Box::pin(handle.bank_payment_ledger_result(BankLedgerDto::Main))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "bank_tuition_payment_info_json",
        Box::pin(handle.bank_tuition_payment_info_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "bank_account_info_json",
        Box::pin(handle.bank_account_info_json()).await.unwrap_err(),
    ));
    checks.push((
        "bank_dorm_fee_info_json",
        Box::pin(handle.bank_dorm_fee_info_json()).await.unwrap_err(),
    ));
    checks.push((
        "bank_stipend_aid_query_json",
        Box::pin(handle.bank_stipend_aid_query_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "bank_graduate_income_summary_json",
        Box::pin(handle.bank_graduate_income_summary_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "bank_medical_insurance_info_json",
        Box::pin(handle.bank_medical_insurance_info_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "invoice_list_result",
        Box::pin(handle.invoice_list_result(1)).await.unwrap_err(),
    ));
    checks.push((
        "invoice_document_result",
        Box::pin(handle.invoice_document_result("bad-inv-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "invoice_list_detailed_json",
        Box::pin(handle.invoice_list_detailed_json(1))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_cloud() {
    let mut handle = memory_handle();
    // Cloud: auth_mode="token" with missing auth_token must fail offline with invalid_input
    let bad_mode = Some("token".to_owned());
    let cloud_checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = vec![
        (
            "cloud_server_info_json",
            Box::pin(handle.cloud_server_info_json(bad_mode.clone(), None))
                .await
                .unwrap_err(),
        ),
        (
            "cloud_repos_json",
            Box::pin(handle.cloud_repos_json(bad_mode.clone(), None))
                .await
                .unwrap_err(),
        ),
        (
            "cloud_list_dir_json",
            Box::pin(handle.cloud_list_dir_json(
                "repo-1".to_owned(),
                "/".to_owned(),
                bad_mode.clone(),
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_search_files_json",
            Box::pin(handle.cloud_search_files_json(
                "notes".to_owned(),
                None,
                Some(1),
                Some(10),
                bad_mode.clone(),
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_download_link",
            Box::pin(handle.cloud_download_link(
                "repo-1".to_owned(),
                "/a.txt".to_owned(),
                false,
                bad_mode.clone(),
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_share_links_json",
            Box::pin(handle.cloud_share_links_json(None, None, bad_mode.clone(), None))
                .await
                .unwrap_err(),
        ),
        (
            "cloud_create_dir_json",
            Box::pin(handle.cloud_create_dir_json(
                "repo-1".to_owned(),
                "/new".to_owned(),
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_delete_dir_json",
            Box::pin(handle.cloud_delete_dir_json(
                "repo-1".to_owned(),
                "/old".to_owned(),
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_delete_file_json",
            Box::pin(handle.cloud_delete_file_json(
                "repo-1".to_owned(),
                "/a.txt".to_owned(),
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_rename_entry_json",
            Box::pin(handle.cloud_rename_entry_json(
                "repo-1".to_owned(),
                "/a.txt".to_owned(),
                "b.txt".to_owned(),
                false,
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_get_upload_link",
            Box::pin(handle.cloud_get_upload_link(
                "repo-1".to_owned(),
                "/".to_owned(),
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_upload_file_bytes_json",
            Box::pin(handle.cloud_upload_file_bytes_json(
                "https://cloud.tsinghua.edu.cn/upload".to_owned(),
                "/".to_owned(),
                "a.txt".to_owned(),
                vec![1, 2, 3],
                false,
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_create_share_link_json",
            Box::pin(handle.cloud_create_share_link_json(
                "repo-1".to_owned(),
                "/a.txt".to_owned(),
                None,
                None,
                None,
                None,
                None,
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_delete_share_link_json",
            Box::pin(handle.cloud_delete_share_link_json(
                "tok".to_owned(),
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_inspect_sync_diff_json",
            Box::pin(handle.cloud_inspect_sync_diff_json(
                "/tmp/thukit_nonexistent_sync".to_owned(),
                None,
                bad_mode.clone(),
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_push_sync_json",
            Box::pin(handle.cloud_push_sync_json(
                "/tmp/thukit_nonexistent_sync".to_owned(),
                None,
                vec![],
                bad_mode.clone(),
                None,
                None,
            ))
            .await
            .unwrap_err(),
        ),
        (
            "cloud_pull_sync_json",
            Box::pin(handle.cloud_pull_sync_json(
                "/tmp/thukit_nonexistent_sync".to_owned(),
                None,
                vec![],
                bad_mode,
                None,
            ))
            .await
            .unwrap_err(),
        ),
    ];
    for (name, err) in &cloud_checks {
        assert_eq!(err.code, "invalid_input", "{name}: expected invalid_input");
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_mail() {
    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    // Mail (empty sid without signed-in session must fail closed offline)
    checks.push((
        "mail_folders_json",
        Box::pin(handle.mail_folders_json(String::new()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "mail_messages_json",
        Box::pin(handle.mail_messages_json(String::new(), 1, 0, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "mail_read_message_json",
        Box::pin(handle.mail_read_message_json(String::new(), "mid-1".to_owned(), false))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "mail_compose_and_send_json",
        Box::pin(handle.mail_compose_and_send_json(
            String::new(),
            None,
            vec!["a@example.com".to_owned()],
            vec![],
            vec![],
            "subj".to_owned(),
            "body".to_owned(),
            false,
            None,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "mail_save_draft_json",
        Box::pin(handle.mail_save_draft_json(
            String::new(),
            None,
            vec![],
            vec![],
            vec![],
            "subj".to_owned(),
            "body".to_owned(),
            false,
            None,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "mail_mark_read_json",
        Box::pin(handle.mail_mark_read_json(String::new(), vec!["mid-1".to_owned()], true))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "mail_mark_flagged_json",
        Box::pin(handle.mail_mark_flagged_json(String::new(), vec!["mid-1".to_owned()], true))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "mail_move_messages_json",
        Box::pin(handle.mail_move_messages_json(String::new(), vec!["mid-1".to_owned()], 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "mail_delete_messages_json",
        Box::pin(handle.mail_delete_messages_json(String::new(), vec!["mid-1".to_owned()], false))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_auth_and_self_service() {
    use thukit::sdk_api::SecondFactorMethodDto;

    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    // Auth / Self-Service / Service Hall / News
    let reval_status = Box::pin(handle.identity_revalidate_restored_session())
        .await
        .expect("identity_revalidate_restored_session when signed out must return SignedOut status");
    assert_eq!(reval_status.identity.state, AccountStateDto::SignedOut);
    checks.push((
        "send_identity_code",
        Box::pin(handle.send_identity_code(SecondFactorMethodDto::Sms))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "submit_identity_code",
        Box::pin(handle.submit_identity_code(SecondFactorMethodDto::Sms, "123456".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "self_service_account",
        Box::pin(handle.self_service_account()).await.unwrap_err(),
    ));
    checks.push((
        "self_service_online_devices",
        Box::pin(handle.self_service_online_devices())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "self_service_usage",
        Box::pin(handle.self_service_usage()).await.unwrap_err(),
    ));
    checks.push((
        "self_service_disconnect_device",
        Box::pin(handle.self_service_disconnect_device("bad-dev-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "start_saved_self_service_login",
        Box::pin(handle.start_saved_self_service_login("nobody".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "refresh_self_service_captcha",
        Box::pin(handle.refresh_self_service_captcha())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "submit_self_service_captcha",
        Box::pin(handle.submit_self_service_captcha("abcd".to_owned(), None))
            .await
            .unwrap_err(),
    ));
    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_service_hall_and_news() {
    use thukit::sdk_api::{ServiceHallReadPolicyDto, ServiceHallTaskViewDto};

    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    checks.push((
        "service_hall_pending",
        Box::pin(handle.service_hall_pending(ServiceHallReadPolicyDto::CacheOnly))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "service_hall_services",
        Box::pin(handle.service_hall_services(ServiceHallReadPolicyDto::CacheOnly))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "service_hall_tasks",
        Box::pin(handle.service_hall_tasks(
            ServiceHallTaskViewDto::Completed,
            ServiceHallReadPolicyDto::CacheOnly,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "service_hall_phase_details",
        Box::pin(handle.service_hall_phase_details(
            "bad-task-ref".to_owned(),
            ServiceHallReadPolicyDto::CacheOnly,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "news_articles",
        Box::pin(handle.news_articles(1, 10, None, None, ReadPolicyDto::CacheOnly))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "news_search",
        Box::pin(handle.news_search(1, "清华".to_owned(), None, false, ReadPolicyDto::CacheOnly))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "news_article",
        Box::pin(handle.news_article("bad-art-ref".to_owned(), ReadPolicyDto::CacheOnly))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "news_favorites",
        Box::pin(handle.news_favorites()).await.unwrap_err(),
    ));
    checks.push((
        "news_subscriptions",
        Box::pin(handle.news_subscriptions()).await.unwrap_err(),
    ));
    checks.push((
        "news_subscription_articles",
        Box::pin(handle.news_subscription_articles("bad-sub-ref".to_owned(), 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "news_add_favorite",
        Box::pin(handle.news_add_favorite("bad-art-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "news_remove_favorite",
        Box::pin(handle.news_remove_favorite("bad-art-ref".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "news_add_subscription",
        Box::pin(handle.news_add_subscription(None, None, Some("kw".to_owned())))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "news_remove_subscription",
        Box::pin(handle.news_remove_subscription("bad-sub-ref".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part1() {
    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    // Hall invalid channel parameter validation
    let hall_err = Box::pin(handle.hall_recent_events_json("not_a_channel".to_owned(), 5))
        .await
        .unwrap_err();
    assert_eq!(hall_err.code, "invalid_input");
    checks.push(("hall_recent_events_json", hall_err));

    // Info portal read/write/preference/zhjw endpoints (unauthenticated must fail closed offline)
    checks.push((
        "info_portal_messages_json",
        Box::pin(handle.info_portal_messages_json(false, 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_message_detail_json",
        Box::pin(handle.info_portal_message_detail_json("msg-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "mark_info_portal_message_read",
        Box::pin(handle.mark_info_portal_message_read("msg-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_workbench_apps_json",
        Box::pin(handle.info_workbench_apps_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_login_logs_json",
        Box::pin(handle.info_login_logs_json()).await.unwrap_err(),
    ));
    checks.push((
        "info_events_json",
        Box::pin(handle.info_events_json(None, None, 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_event_filters_json",
        Box::pin(handle.info_event_filters_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_event_detail_json",
        Box::pin(handle.info_event_detail_json("ev-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "set_info_event_favorite",
        Box::pin(handle.set_info_event_favorite("ev-1".to_owned(), true))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_favorite_events_json",
        Box::pin(handle.info_favorite_events_json(false, 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_app_filters_json",
        Box::pin(handle.info_portal_app_filters_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_apps_all_json",
        Box::pin(handle.info_portal_apps_all_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "set_info_portal_app_favorite",
        Box::pin(handle.set_info_portal_app_favorite("app-1".to_owned(), true))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_search_suggestions_json",
        Box::pin(handle.info_search_suggestions_json(Some("清华".to_owned())))
            .await
            .unwrap_err(),
    ));
    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part2() {
    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    checks.push((
        "info_workbench_todos_more_json",
        Box::pin(handle.info_workbench_todos_more_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_workbench_todos_done_json",
        Box::pin(handle.info_workbench_todos_done_json(1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_workbench_favorite_departments_json",
        Box::pin(handle.info_workbench_favorite_departments_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "clear_info_workbench_todo_cache",
        Box::pin(handle.clear_info_workbench_todo_cache())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "update_info_workbench_favorite_sort",
        Box::pin(handle.update_info_workbench_favorite_sort(vec!["id1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_events_month_calendar_json",
        Box::pin(handle.info_events_month_calendar_json(2026, 12))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_events_day_json",
        Box::pin(handle.info_events_day_json("2026-12-16".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_subscribed_events_json",
        Box::pin(handle.info_subscribed_events_json(false, 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_event_subscription_rules_json",
        Box::pin(handle.info_event_subscription_rules_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "add_info_event_subscription_json",
        Box::pin(handle.add_info_event_subscription_json(None, None, Some("学术".to_owned())))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "delete_info_event_subscription",
        Box::pin(handle.delete_info_event_subscription("rule-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "set_info_event_like",
        Box::pin(handle.set_info_event_like("ev-1".to_owned(), true))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "set_info_portal_app_like",
        Box::pin(handle.set_info_portal_app_like("app-1".to_owned(), true))
            .await
            .unwrap_err(),
    ));
    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part3a() {
    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    checks.push((
        "info_portal_apps_json",
        Box::pin(handle.info_portal_apps_json(None, None, None, 1, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_suggested_apps_json",
        Box::pin(handle.info_portal_suggested_apps_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_self_favorite_app_ids",
        Box::pin(handle.info_portal_self_favorite_app_ids())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_unified_search_counts_json",
        Box::pin(handle.info_unified_search_counts_json("清华".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_unified_search_json",
        Box::pin(handle.info_unified_search_json("清华".to_owned(), 1, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_service_items_json",
        Box::pin(handle.info_department_service_items_json("100".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "search_info_department_service_items_json",
        Box::pin(handle.search_info_department_service_items_json("证明".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_list_json",
        Box::pin(handle.info_service_hall_list_json(1, 10, None, None, None, None, None, None))
            .await
            .unwrap_err(),
    ));
    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part3b() {
    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    checks.push((
        "info_service_hall_init_codes_json",
        Box::pin(handle.info_service_hall_init_codes_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_common_list_json",
        Box::pin(handle.info_service_hall_common_list_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_favorites_list_json",
        Box::pin(handle.info_service_hall_favorites_list_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_directory_json",
        Box::pin(handle.info_department_directory_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "campus_headlines_json",
        Box::pin(handle.campus_headlines_json()).await.unwrap_err(),
    ));
    checks.push((
        "student_news_channels_json",
        Box::pin(handle.student_news_channels_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "set_info_news_like",
        Box::pin(handle.set_info_news_like("xx-1".to_owned(), true))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_official_school_calendar_json",
        Box::pin(handle.info_official_school_calendar_json())
            .await
            .unwrap_err(),
    ));
    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part4_zhjw_and_prefs() {
    let mut handle = memory_handle();
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();
    checks.push((
        "info_all_completed_grades_json",
        Box::pin(handle.info_all_completed_grades_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_student_status_info_json",
        Box::pin(handle.info_student_status_info_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_student_photo_bytes",
        Box::pin(handle.info_student_photo_bytes())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_open_office_hours_json",
        Box::pin(handle.info_open_office_hours_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_cet_ticket_info_json",
        Box::pin(handle.info_cet_ticket_info_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_major_training_plan_json",
        Box::pin(handle.info_major_training_plan_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_thesis_review_status_json",
        Box::pin(handle.info_thesis_review_status_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_thesis_defense_info_json",
        Box::pin(handle.info_thesis_defense_info_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_graduation_pre_apply_status_json",
        Box::pin(handle.info_graduation_pre_apply_status_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_graduation_clearance_status_json",
        Box::pin(handle.info_graduation_clearance_status_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_set_profile_preference",
        Box::pin(handle.info_set_profile_preference("lang".to_owned(), "zh".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_set_portal_language",
        Box::pin(handle.info_set_portal_language("zh".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "resolve_info_app_redirect_url",
        Box::pin(handle.resolve_info_app_redirect_url("app-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "download_info_news_attachment",
        Box::pin(handle.download_info_news_attachment("file-1".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_well_formed(name, err);
    }
}


static OFFLINE_PROXY_INIT: std::sync::Once = std::sync::Once::new();

fn ensure_offline_unreachable_proxy() {
    OFFLINE_PROXY_INIT.call_once(|| {
        // Bind an ephemeral loopback port and immediately drop it so any accidental
        // outbound HTTP/HTTPS request fails locally with ECONNREFUSED instead of
        // reaching external networks.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .map(|addr| addr.port())
            .unwrap_or(9);
        let proxy_url = format!("http://127.0.0.1:{port}");
        // SAFETY: initialized once for offline contract tests before constructing
        // offline ClientHandle instances; no concurrent env mutations occur.
        unsafe {
            std::env::set_var("HTTP_PROXY", &proxy_url);
            std::env::set_var("HTTPS_PROXY", &proxy_url);
            std::env::set_var("ALL_PROXY", &proxy_url);
            std::env::set_var("http_proxy", &proxy_url);
            std::env::set_var("https_proxy", &proxy_url);
            std::env::set_var("all_proxy", &proxy_url);
        }
    });
}

struct OfflineTempHandle {
    handle: ClientHandle,
    dir: std::path::PathBuf,
}

impl OfflineTempHandle {
    fn new(tag: &str) -> Self {
        ensure_offline_unreachable_proxy();
        let dir = std::env::temp_dir().join(format!(
            "thukit_sdk_offline_{}_{}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create isolated offline temp dir");
        let root = dir.to_string_lossy().into_owned();
        let handle = ClientHandle::new(
            Some(root.clone()),
            Some(root.clone()),
            Some(format!("cred-{tag}")),
            Some(root.clone()),
            Some(format!("prof-{tag}")),
            Some(root),
            Some(format!("sess-{tag}")),
        )
        .expect("isolated offline ClientHandle should construct cleanly");
        Self { handle, dir }
    }
}

impl Drop for OfflineTempHandle {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn assert_sdk_error_sanitized(name: &str, err: &thukit::sdk_api::SdkErrorDto) {
    assert_sdk_error_well_formed(name, err);
    let rendered = format!("{err}").to_ascii_lowercase();
    assert!(!rendered.is_empty(), "{name}: error display must not be empty");
    for forbidden in ["cookie", "password", "token", "secret", "bearer"] {
        assert!(
            !rendered.contains(forbidden),
            "{name}: error display must not leak sensitive word `{forbidden}`: {rendered}"
        );
    }
}

#[tokio::test]
async fn offline_contract_auth_network_calendar_and_utils() {
    use thukit::sdk_api::{LoginStageDto, SchoolCalendarLanguageDto, SchoolCalendarSemesterDto};

    let mut env = OfflineTempHandle::new("auth_net_cal_util");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "news_catalog",
        Box::pin(handle.news_catalog()).await.unwrap_err(),
    ));
    checks.push((
        "calendar_school_image",
        Box::pin(handle.calendar_school_image(
            None,
            SchoolCalendarSemesterDto::Unknown,
            SchoolCalendarLanguageDto::Chinese,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "network_portal_observation",
        Box::pin(handle.network_portal_observation())
            .await
            .unwrap_err(),
    ));

    let profile = handle
        .save_network_profile(
            "OfflineDorm".to_owned(),
            "offline_user".to_owned(),
            NetworkAccessMethodDto::Portal,
            None,
        )
        .expect("save_network_profile must succeed in isolated temp dir");
    let prepared = handle
        .prepare_network_profile_fill(profile.id)
        .expect("prepare_network_profile_fill must succeed");
    checks.push((
        "network_connect_portal",
        Box::pin(handle.network_connect_portal(&prepared, None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "network_disconnect_portal",
        Box::pin(handle.network_disconnect_portal())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "login_identity",
        Box::pin(handle.login_identity(
            "".to_owned(),
            "".to_owned(),
            LoginStageDto::Auto,
            false,
            false,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "start_self_service_login",
        Box::pin(handle.start_self_service_login("".to_owned(), "".to_owned(), false))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "laundry_buildings",
        Box::pin(handle.laundry_buildings("invalid-provider".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "laundry_rooms",
        Box::pin(handle.laundry_rooms("invalid-provider".to_owned(), "".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "water_user",
        Box::pin(handle.water_user("".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part5_dept_and_news() {
    let mut env = OfflineTempHandle::new("info_p5");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "department_guide_units_json",
        Box::pin(handle.department_guide_units_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "department_phonebook_json",
        Box::pin(handle.department_phonebook_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_home_news_json",
        Box::pin(handle.info_home_news_json("ch-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_is_like",
        Box::pin(handle.info_news_is_like("xx-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_search_history_json",
        Box::pin(handle.info_portal_search_history_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_filter_tree_json",
        Box::pin(handle.info_portal_filter_tree_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_ai_translate_json",
        Box::pin(handle.info_news_ai_translate_json("xx-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_departments_json",
        Box::pin(handle.info_news_departments_json("lm-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_subcategories_json",
        Box::pin(handle.info_news_subcategories_json("lm-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_banner_json",
        Box::pin(handle.info_news_banner_json(None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_media_json",
        Box::pin(handle.info_news_media_json(vec!["xx-1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_event_week_calendar_json",
        Box::pin(handle.info_event_week_calendar_json("2026-01-01".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part6_events_and_apps() {
    let mut env = OfflineTempHandle::new("info_p6");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "info_event_media_json",
        Box::pin(handle.info_event_media_json(vec!["ev-1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_favorite_events_by_day_json",
        Box::pin(handle.info_favorite_events_by_day_json("2026-01-01".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_favorite_events_by_month_json",
        Box::pin(handle.info_favorite_events_by_month_json("2026-01".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_recommended_apps_json",
        Box::pin(handle.info_recommended_apps_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_hot_apps_json",
        Box::pin(handle.info_hot_apps_json()).await.unwrap_err(),
    ));
    checks.push((
        "info_dept_hot_apps_json",
        Box::pin(handle.info_dept_hot_apps_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_record_search_history_json",
        Box::pin(handle.info_record_search_history_json("test".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_search_tips_json",
        Box::pin(handle.info_service_search_tips_json("test".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_departments_json",
        Box::pin(handle.info_service_departments_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_notices_json",
        Box::pin(handle.info_service_hall_notices_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_common_services_list_json",
        Box::pin(handle.info_common_services_list_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_info_json",
        Box::pin(handle.info_department_info_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_rotations_json",
        Box::pin(handle.info_department_rotations_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part7_dept_and_service_hall() {
    let mut env = OfflineTempHandle::new("info_p7");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "info_department_columns_json",
        Box::pin(handle.info_department_columns_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_is_favorite",
        Box::pin(handle.info_department_is_favorite("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_add_department_favorite_json",
        Box::pin(handle.info_add_department_favorite_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_remove_department_favorite_json",
        Box::pin(handle.info_remove_department_favorite_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_degree_application_checklist_json",
        Box::pin(handle.info_degree_application_checklist_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_detail_json",
        Box::pin(handle.info_service_hall_detail_json("sx-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_search_json",
        Box::pin(handle.info_service_hall_search_json("test".to_owned(), 1, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_set_favorite",
        Box::pin(handle.info_service_hall_set_favorite("sx-1".to_owned(), true))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_download_file",
        Box::pin(handle.info_service_hall_download_file("wj-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_department_name",
        Box::pin(handle.info_service_department_name("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_edit_subscribe_condition",
        Box::pin(handle.info_edit_subscribe_condition(
            "rule-1".to_owned(),
            "mod-1".to_owned(),
            "kw".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_ic_card_picture_bytes",
        Box::pin(handle.info_ic_card_picture_bytes())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_favorite_apps_grouped_json",
        Box::pin(handle.info_favorite_apps_grouped_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_event_is_like",
        Box::pin(handle.info_event_is_like("ev-1".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part8_media_and_search() {
    let mut env = OfflineTempHandle::new("info_p8");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "info_event_ai_translate",
        Box::pin(handle.info_event_ai_translate("ev-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_event_summaries_json",
        Box::pin(handle.info_event_summaries_json(vec!["ev-1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_subcategory_children_json",
        Box::pin(handle.info_news_subcategory_children_json("p-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_focus_status_json",
        Box::pin(handle.info_news_focus_status_json(vec!["xx-1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_top_status_json",
        Box::pin(handle.info_news_top_status_json(vec!["xx-1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_news_summaries_json",
        Box::pin(handle.info_news_summaries_json(vec!["xx-1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_app_subcategories_json",
        Box::pin(handle.info_portal_app_subcategories_json("cat-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_app_departments_by_category_json",
        Box::pin(handle.info_portal_app_departments_by_category_json("cat-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_app_menu_list_json",
        Box::pin(handle.info_portal_app_menu_list_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_search_personal_apps_json",
        Box::pin(handle.info_search_personal_apps_json("test".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_search_personal_favorite_departments_json",
        Box::pin(handle.info_search_personal_favorite_departments_json("test".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_unified_search_counts_filtered_json",
        Box::pin(handle.info_unified_search_counts_filtered_json(
            "test".to_owned(),
            None,
            None,
            None,
            None,
            None,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_xjg_departments_json",
        Box::pin(handle.info_xjg_departments_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_xjg_department_directory_json",
        Box::pin(handle.info_xjg_department_directory_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part9_xjg_and_portal_apps() {
    let mut env = OfflineTempHandle::new("info_p9");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "info_search_xjg_services_json",
        Box::pin(handle.info_search_xjg_services_json("test".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_graduate_personal_plan_json",
        Box::pin(handle.info_graduate_personal_plan_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_portal_app_size",
        Box::pin(handle.info_portal_app_size(
            vec![],
            vec![],
            vec![],
            None,
            None,
            1,
            Some(10),
            None,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_portal_app_detail_info_json",
        Box::pin(handle.info_portal_app_detail_info_json("app-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    match Box::pin(handle.info_check_portal_login()).await {
        Ok(logged_in) => assert!(
            !logged_in,
            "info_check_portal_login must report false when signed out"
        ),
        Err(err) => checks.push(("info_check_portal_login", err)),
    }
    checks.push((
        "info_common_apps_by_category_json",
        Box::pin(handle.info_common_apps_by_category_json("cat-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_submit_feedback",
        Box::pin(handle.info_service_hall_submit_feedback(
            "sx-1".to_owned(),
            "5".to_owned(),
            None,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_service_hall_record_detail_log",
        Box::pin(handle.info_service_hall_record_detail_log("sx-1".to_owned(), None, None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_events_month_flat_json",
        Box::pin(handle.info_events_month_flat_json("2026-01".to_owned(), None, None, None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_subscribe_event_types_json",
        Box::pin(handle.info_subscribe_event_types_json(None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_subscribe_event_units_json",
        Box::pin(handle.info_subscribe_event_units_json(None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_event_hot_tags",
        Box::pin(handle.info_event_hot_tags(None))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part10_events_and_workbench() {
    let mut env = OfflineTempHandle::new("info_p10");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "info_edit_event_subscription_json",
        Box::pin(handle.info_edit_event_subscription_json(
            "dy-1".to_owned(),
            None,
            None,
            Some("kw".to_owned()),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_student_main_columns_json",
        Box::pin(handle.info_student_main_columns_json(vec!["lm-1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_student_right_sections_json",
        Box::pin(handle.info_student_right_sections_json("lm-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_subscribe_departments_by_column_json",
        Box::pin(handle.info_subscribe_departments_by_column_json("lm-1".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_subscribe_columns_by_department_json",
        Box::pin(handle.info_subscribe_columns_by_department_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_submit_ai_translate_feedback",
        Box::pin(handle.info_submit_ai_translate_feedback(
            "yw-1".to_owned(),
            "ok".to_owned(),
            None,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_workbench_favorite_news_preview_json",
        Box::pin(handle.info_workbench_favorite_news_preview_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_workbench_subscribed_news_preview_json",
        Box::pin(handle.info_workbench_subscribed_news_preview_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_workbench_subscribed_events_preview_json",
        Box::pin(handle.info_workbench_subscribed_events_preview_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_search_all_sum_size_json",
        Box::pin(handle.info_search_all_sum_size_json(
            "test".to_owned(),
            false,
            None,
            false,
            None,
            None,
            1,
        ))
        .await
        .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_info_portal_part11_facets_and_dept_pages() {
    let mut env = OfflineTempHandle::new("info_p11");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "info_search_facets_personal_types_json",
        Box::pin(handle.info_search_facets_personal_types_json(
            "test".to_owned(),
            false,
            None,
            false,
            None,
            None,
            1,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_search_facets_personal_departments_json",
        Box::pin(handle.info_search_facets_personal_departments_json(
            "test".to_owned(),
            false,
            None,
            false,
            None,
            None,
            1,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_set_homepage_preference",
        Box::pin(handle.info_set_homepage_preference("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_resolve_department_route_json",
        Box::pin(handle.info_resolve_department_route_json("001".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_sidebar_links_json",
        Box::pin(handle.info_department_sidebar_links_json(vec!["xx-1".to_owned()]))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_column_articles_json",
        Box::pin(handle.info_department_column_articles_json(
            "001".to_owned(),
            "lm-1".to_owned(),
            "news".to_owned(),
            "001".to_owned(),
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "info_department_news_page_json",
        Box::pin(handle.info_department_news_page_json("001".to_owned(), None, 1, 10, None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "info_department_apps_page_json",
        Box::pin(handle.info_department_apps_page_json("001".to_owned(), 1))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_public_phonebook_hospital_and_thos() {
    let mut env = OfflineTempHandle::new("pub_phone_hosp");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "phonebook_top_units_json",
        Box::pin(handle.phonebook_top_units_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "phonebook_sub_units_json",
        Box::pin(handle.phonebook_sub_units_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "phonebook_search_by_alias_json",
        Box::pin(handle.phonebook_search_by_alias_json("".to_owned(), None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "phonebook_list_by_unit_json",
        Box::pin(handle.phonebook_list_by_unit_json("".to_owned(), None, None))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "hospital_search_medicines_json",
        Box::pin(handle.hospital_search_medicines_json(
            "".to_owned(),
            "invalid-category".to_owned(),
            1,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "search_thos_services",
        Box::pin(handle.search_thos_services(
            None, None, None, None, None, None, false, false,
        ))
        .await
        .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_public_ecollection() {
    let env = OfflineTempHandle::new("pub_ecollection");
    let handle = &env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "ecollection_list_journals_json",
        Box::pin(handle.ecollection_list_journals_json(None, None, None, 1, 10))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "ecollection_journal_subjects_json",
        Box::pin(handle.ecollection_journal_subjects_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "ecollection_journal_topbar_json",
        Box::pin(handle.ecollection_journal_topbar_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "ecollection_select_databases_by_letter_json",
        Box::pin(handle.ecollection_select_databases_by_letter_json(
            None, None, None, None, 1, 10,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "ecollection_view_database_desc_json",
        Box::pin(handle.ecollection_view_database_desc_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "ecollection_database_types_json",
        Box::pin(handle.ecollection_database_types_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "ecollection_database_subjects_json",
        Box::pin(handle.ecollection_database_subjects_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "ecollection_database_tools_json",
        Box::pin(handle.ecollection_database_tools_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "ecollection_database_count_json",
        Box::pin(handle.ecollection_database_count_json("".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_public_logistics() {
    let env = OfflineTempHandle::new("pub_logistics");
    let handle = &env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "logistics_portal_urls_json",
        Box::pin(handle.logistics_portal_urls_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_portal_notices_json",
        Box::pin(handle.logistics_portal_notices_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_login_json",
        Box::pin(handle.logistics_login_json("".to_owned(), "".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_list_repairs_json",
        Box::pin(handle.logistics_list_repairs_json("".to_owned(), Some(1), Some(10)))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_list_repair_orders_json",
        Box::pin(handle.logistics_list_repair_orders_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_repair_detail_json",
        Box::pin(handle.logistics_repair_detail_json("".to_owned(), "".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_list_restaurants_json",
        Box::pin(handle.logistics_list_restaurants_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_dining_rules_json",
        Box::pin(handle.logistics_dining_rules_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_dining_order_num_json",
        Box::pin(handle.logistics_dining_order_num_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_list_dining_orders_json",
        Box::pin(handle.logistics_list_dining_orders_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_list_hotels_json",
        Box::pin(handle.logistics_list_hotels_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "logistics_list_hotel_orders_json",
        Box::pin(handle.logistics_list_hotel_orders_json("".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_public_bus_hall_and_career() {
    let mut env = OfflineTempHandle::new("pub_bus_hall_career");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "campus_bus_live_info_json",
        Box::pin(handle.campus_bus_live_info_json())
            .await
            .unwrap_err(),
    ));
    let fallback_json = Box::pin(handle.campus_bus_live_or_fallback_json())
        .await
        .expect("campus_bus_live_or_fallback_json must fall back cleanly when offline");
    assert!(
        !fallback_json.trim().is_empty(),
        "campus_bus_live_or_fallback_json fallback payload must be non-empty"
    );
    let _: serde_json::Value = serde_json::from_str(&fallback_json)
        .expect("campus_bus_live_or_fallback_json must return valid JSON");

    checks.push((
        "hall_calendar_json",
        Box::pin(handle.hall_calendar_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "hall_schedule_json",
        Box::pin(handle.hall_schedule_json(1)).await.unwrap_err(),
    ));
    checks.push((
        "hall_event_detail_json",
        Box::pin(handle.hall_event_detail_json(0))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "career_today_fairs_json",
        Box::pin(handle.career_today_fairs_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "career_day_events_json",
        Box::pin(handle.career_day_events_json("".to_owned()))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "career_job_posts_json",
        Box::pin(handle.career_job_posts_json(None, None, None, None, None, 1))
            .await
            .unwrap_err(),
    ));
    checks.push((
        "career_job_post_tabs_json",
        Box::pin(handle.career_job_post_tabs_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "career_job_post_detail_json",
        Box::pin(handle.career_job_post_detail_json("".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn offline_contract_public_extras_library_and_discover() {
    let mut env = OfflineTempHandle::new("pub_extras_lib");
    let handle = &mut env.handle;
    let mut checks: Vec<(&str, thukit::sdk_api::SdkErrorDto)> = Vec::new();

    checks.push((
        "campus_extras_off_campus_eresources_json",
        Box::pin(handle.campus_extras_off_campus_eresources_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "campus_extras_regulations_index_json",
        Box::pin(handle.campus_extras_regulations_index_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "campus_extras_teaching_building_rooms_overview_json",
        Box::pin(handle.campus_extras_teaching_building_rooms_overview_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "campus_extras_archive_destination_overview_json",
        Box::pin(handle.campus_extras_archive_destination_overview_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_traffic_snapshot_json",
        Box::pin(handle.library_traffic_snapshot_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_traffic_seat_overview_json",
        Box::pin(handle.library_traffic_seat_overview_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "library_traffic_inside_count",
        Box::pin(handle.library_traffic_inside_count())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "discover_lib_scopes_json",
        Box::pin(handle.discover_lib_scopes_json())
            .await
            .unwrap_err(),
    ));
    checks.push((
        "discover_lib_search_json",
        Box::pin(handle.discover_lib_search_json(
            "".to_owned(),
            "".to_owned(),
            "".to_owned(),
            "".to_owned(),
            0,
            10,
        ))
        .await
        .unwrap_err(),
    ));
    checks.push((
        "discover_lib_counters_json",
        Box::pin(handle.discover_lib_counters_json("zh".to_owned()))
            .await
            .unwrap_err(),
    ));

    for (name, err) in &checks {
        assert_sdk_error_sanitized(name, err);
    }
}

#[tokio::test]
async fn sdk_api_student_capabilities_contract() {
    let mut handle = memory_handle();

    // 1. student_identity_snapshot_json (pure, offline -> unknown)
    let snap_raw = handle.student_identity_snapshot_json();
    let snap: serde_json::Value =
        serde_json::from_str(&snap_raw).expect("valid student_identity_snapshot_json");
    assert_eq!(snap["kind"], "unknown");
    assert_eq!(snap["source"], "unknown");

    // 2. resolve_student_identity_json (signed out -> gracefully returns unknown)
    let resolved_raw = Box::pin(handle.resolve_student_identity_json())
        .await
        .expect("resolve_student_identity_json should not error when signed out");
    let resolved: serde_json::Value =
        serde_json::from_str(&resolved_raw).expect("valid resolve_student_identity_json");
    assert_eq!(resolved["kind"], "unknown");

    // 3. api_capabilities_json (all & domain-filtered)
    let all_raw = handle.api_capabilities_json(None);
    let all: Vec<serde_json::Value> =
        serde_json::from_str(&all_raw).expect("valid api_capabilities_json");
    assert_eq!(all.len(), 49);

    let thesis_raw = handle.api_capabilities_json(Some("thesis".to_owned()));
    let thesis: Vec<serde_json::Value> =
        serde_json::from_str(&thesis_raw).expect("valid filtered api_capabilities_json");
    assert_eq!(thesis.len(), 2);

    // 4. check_api_availability_json
    let status_raw = handle.check_api_availability_json("physical_exam_result".to_owned());
    let status: serde_json::Value =
        serde_json::from_str(&status_raw).expect("valid check_api_availability_json");
    assert_eq!(status["id"], "physical_exam_result");
    assert_eq!(status["audience"], "undergraduate_only");
    assert_eq!(status["available"], true);
    assert_eq!(status["reason"], "student_kind_unknown");
}
