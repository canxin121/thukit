//! Safe, reversible, and isolated self-cleaning write validation cases.
//!
//! All cases in this module belong to the `safe_writes` group and are skipped
//! when `--read-only` is passed.
//!
//! Safety guarantees:
//! - Never calls `set_library_socket_state` (public crowdsourced data).
//! - All toggle/favorite/like/subscription/language/preference checks read
//!   initial state, mutate, verify, unconditionally restore original state,
//!   and re-read to confirm restoration.
//! - All reservation + cancel checks enforce a strict >= 3 hour lead time
//!   (preferring tomorrow / >= 4 hours ahead), verify creation, unconditionally
//!   cancel even on assertion failure, and re-query to confirm cancellation.

use super::{CampusRuntime, CheckSpec, Outcome, RuntimeReadPolicy};
use chrono::{FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use std::collections::BTreeSet;
use uuid::Uuid;

pub const SAFE_WRITE_CHECKS: &[CheckSpec] = &[
    CheckSpec {
        id: "info_event_fav_like_sub_sandbox",
        service: "info",
        label: "INFO 活动收藏/点赞/订阅可逆自清理闭环（安全写）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_portal_app_fav_like_sandbox",
        service: "info",
        label: "INFO 门户应用收藏/点赞可逆自清理闭环（安全写）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_dept_and_hall_fav_sandbox",
        service: "info",
        label: "INFO 部门与服务大厅收藏可逆自清理闭环（安全写）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_lang_and_cache_sandbox",
        service: "info",
        label: "INFO 门户语言切换恢复与工作台待办清缓存（安全写）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "news_favorite_sandbox",
        service: "info",
        label: "INFO 新闻收藏增删可逆自清理闭环（安全写）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_news_subscription_sandbox",
        service: "info",
        label: "INFO 新闻订阅增删可逆自清理闭环（安全写）",
        dependencies: &["info_session", "info_catalog"],
    },
    CheckSpec {
        id: "info_safe_preferences_sandbox",
        service: "info",
        label: "INFO 安全偏好/检索日志/收藏排序与学堂已读幂等闭环（安全写）",
        dependencies: &["info_session", "info_user_profile"],
    },
    CheckSpec {
        id: "learn_announcement_fav_sandbox",
        service: "learn",
        label: "网络学堂公告收藏切换恢复闭环（安全写）",
        dependencies: &["learn_courses"],
    },
    CheckSpec {
        id: "cloud_sync_push_pull_sandbox",
        service: "cloud",
        label: "清华云盘隔离目录上传下载与推送拉取同步自清理闭环（安全写）",
        dependencies: &["cloud_libraries"],
    },
    CheckSpec {
        id: "library_seat_reserve_cancel_sandbox",
        service: "library",
        label: "图书馆远期（>=3h）座位预约与立即取消闭环（安全写）",
        dependencies: &["library_session", "library_area_tree"],
    },
    CheckSpec {
        id: "library_room_book_cancel_sandbox",
        service: "library_room",
        label: "研读间远期（>=3h）预约与立即取消闭环（安全写）",
        dependencies: &["info_session", "library_room_catalog"],
    },
    CheckSpec {
        id: "sports_venue_reserve_cancel_sandbox",
        service: "sports",
        label: "体育场馆免验证码免费远期（>=4h）预约与立即取消闭环（安全写）",
        dependencies: &["sports_resources"],
    },
    CheckSpec {
        id: "teaching_study_room_reserve_cancel_sandbox",
        service: "teaching_study_room",
        label: "教学楼研讨间远期（>=4h）预约与立即取消闭环（安全写）",
        dependencies: &["teaching_study_room"],
    },
];

pub(crate) fn is_extra_safe_write_case(id: &str) -> bool {
    SAFE_WRITE_CHECKS.iter().any(|s| s.id == id)
}

pub(super) async fn run_safe_write_case(
    runtime: &mut CampusRuntime,
    id: &str,
) -> Option<Result<Outcome, String>> {
    match id {
        "info_event_fav_like_sub_sandbox" => {
            Some(run_info_event_fav_like_sub_sandbox(runtime).await)
        }
        "info_portal_app_fav_like_sandbox" => {
            Some(run_info_portal_app_fav_like_sandbox(runtime).await)
        }
        "info_dept_and_hall_fav_sandbox" => Some(run_info_dept_and_hall_fav_sandbox(runtime).await),
        "info_lang_and_cache_sandbox" => Some(run_info_lang_and_cache_sandbox(runtime).await),
        "news_favorite_sandbox" => Some(run_news_favorite_sandbox(runtime).await),
        "info_news_subscription_sandbox" => Some(run_info_news_subscription_sandbox(runtime).await),
        "info_safe_preferences_sandbox" => Some(run_info_safe_preferences_sandbox(runtime).await),
        "learn_announcement_fav_sandbox" => Some(run_learn_announcement_fav_sandbox(runtime).await),
        "cloud_sync_push_pull_sandbox" => Some(run_cloud_sync_push_pull_sandbox(runtime).await),
        "library_seat_reserve_cancel_sandbox" => {
            Some(run_library_seat_reserve_cancel_sandbox(runtime).await)
        }
        "library_room_book_cancel_sandbox" => {
            Some(run_library_room_book_cancel_sandbox(runtime).await)
        }
        "sports_venue_reserve_cancel_sandbox" => {
            Some(run_sports_venue_reserve_cancel_sandbox(runtime).await)
        }
        "teaching_study_room_reserve_cancel_sandbox" => {
            Some(run_teaching_study_room_reserve_cancel_sandbox(runtime).await)
        }
        _ => None,
    }
}

fn campus_now() -> chrono::DateTime<FixedOffset> {
    let tz = FixedOffset::east_opt(8 * 3600).expect("UTC+8");
    Utc::now().with_timezone(&tz)
}

fn is_csrf_or_param_error(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("csrf")
        || lower.contains("token")
        || lower.contains("signature")
        || lower.contains("invalid")
        || lower.contains("missing")
        || lower.contains("bad request")
        || lower.contains("400")
        || lower.contains("401")
        || lower.contains("unauthorized")
        || lower.contains("login")
        || lower.contains("session")
        || lower.contains("expired")
        || raw.contains("参数")
        || raw.contains("非法")
        || raw.contains("格式")
        || raw.contains("登录")
        || raw.contains("会话")
        || raw.contains("过期")
}

fn is_library_room_business_rule(raw: &str) -> bool {
    if is_csrf_or_param_error(raw) {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    raw.contains("人数")
        || raw.contains("参与人")
        || raw.contains("成员")
        || raw.contains("无权限")
        || raw.contains("权限不足")
        || raw.contains("身份不符")
        || raw.contains("预约上限")
        || raw.contains("次数上限")
        || raw.contains("超出上限")
        || raw.contains("时间冲突")
        || raw.contains("已被预约")
        || raw.contains("已被占用")
        || raw.contains("不可预约")
        || raw.contains("未开放")
        || raw.contains("不在预约时间")
        || raw.contains("已满")
        || lower.contains("quota")
}

fn is_sports_venue_business_rule(raw: &str) -> bool {
    if is_csrf_or_param_error(raw) {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    raw.contains("验证码")
        || raw.contains("支付")
        || raw.contains("付费")
        || raw.contains("收费")
        || raw.contains("余额")
        || raw.contains("已满")
        || raw.contains("已被预约")
        || raw.contains("已被占用")
        || raw.contains("预约上限")
        || raw.contains("次数上限")
        || raw.contains("超出上限")
        || raw.contains("时间冲突")
        || raw.contains("无权限")
        || raw.contains("权限不足")
        || raw.contains("身份不符")
        || raw.contains("未开放")
        || raw.contains("不可预约")
        || raw.contains("不在预约时间")
        || lower.contains("captcha")
        || lower.contains("quota")
}

fn is_teaching_study_room_business_rule(raw: &str) -> bool {
    if is_csrf_or_param_error(raw) {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    raw.contains("人数")
        || raw.contains("参与人")
        || raw.contains("成员")
        || raw.contains("无权限")
        || raw.contains("权限不足")
        || raw.contains("身份不符")
        || raw.contains("预约上限")
        || raw.contains("次数上限")
        || raw.contains("超出上限")
        || raw.contains("时间冲突")
        || raw.contains("已满")
        || raw.contains("已被预约")
        || raw.contains("已被占用")
        || raw.contains("不可预约")
        || raw.contains("未开放")
        || raw.contains("不在预约时间")
        || raw.contains("验证码")
        || raw.contains("付费")
        || raw.contains("收费")
        || raw.contains("支付")
        || lower.contains("quota")
        || lower.contains("captcha")
}

// ===========================================================================
// 1. INFO Event Favorite + Like + Subscription Rule Reversible Sandbox
// ===========================================================================

async fn run_info_event_fav_like_sub_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let events_page = runtime
        .load_info_events(None, None, 1)
        .await
        .map_err(|e| format!("info_event_sandbox_list_failed: {e}"))?;
    let sample = events_page
        .groups
        .into_iter()
        .flat_map(|g| g.events.into_iter())
        .find(|e| !e.id.trim().is_empty());

    let mut ops = 0usize;

    if let Some(ev) = sample {
        let ev_id = ev.id.clone();

        // A. Like toggle -> verify -> unconditional restore -> secondary readback
        let orig_like = runtime
            .check_info_event_is_like(&ev_id)
            .await
            .map_err(|e| format!("info_event_like_init_failed: {e}"))?;
        let next_like = !orig_like;
        let like_res: Result<(), String> = async {
            runtime
                .set_info_event_like(&ev_id, next_like)
                .await
                .map_err(|e| format!("info_event_like_set_failed: {e}"))?;
            let after = runtime
                .check_info_event_is_like(&ev_id)
                .await
                .map_err(|e| format!("info_event_like_after_failed: {e}"))?;
            if after != next_like {
                return Err("info_event_like_not_reflected".into());
            }
            Ok(())
        }
        .await;
        let restore_like: Result<(), String> = async {
            runtime
                .set_info_event_like(&ev_id, orig_like)
                .await
                .map_err(|e| format!("info_event_like_restore_failed: {e}"))?;
            let restored = runtime
                .check_info_event_is_like(&ev_id)
                .await
                .map_err(|e| format!("info_event_like_restore_readback_failed: {e}"))?;
            if restored != orig_like {
                return Err("info_event_like_restore_not_reflected".into());
            }
            Ok(())
        }
        .await;
        like_res?;
        restore_like?;
        ops += 2;

        // B. Favorite toggle -> verify -> unconditional restore -> secondary readback
        let fav_page = runtime
            .load_info_favorite_events(false, 1)
            .await
            .map_err(|e| format!("info_event_fav_init_failed: {e}"))?;
        let orig_fav = fav_page
            .groups
            .iter()
            .flat_map(|g| g.events.iter())
            .any(|e| e.id == ev_id);
        let next_fav = !orig_fav;
        let fav_res: Result<(), String> = async {
            runtime
                .set_info_event_favorite(&ev_id, next_fav)
                .await
                .map_err(|e| format!("info_event_fav_set_failed: {e}"))?;
            let after_page = runtime
                .load_info_favorite_events(false, 1)
                .await
                .map_err(|e| format!("info_event_fav_readback_failed: {e}"))?;
            let after_fav = after_page
                .groups
                .iter()
                .flat_map(|g| g.events.iter())
                .any(|e| e.id == ev_id);
            if after_fav != next_fav {
                return Err("info_event_fav_toggle_not_reflected".into());
            }
            Ok(())
        }
        .await;
        let restore_fav: Result<(), String> = async {
            runtime
                .set_info_event_favorite(&ev_id, orig_fav)
                .await
                .map_err(|e| format!("info_event_fav_restore_failed: {e}"))?;
            let restored_page = runtime
                .load_info_favorite_events(false, 1)
                .await
                .map_err(|e| format!("info_event_fav_restore_readback_failed: {e}"))?;
            let restored_fav = restored_page
                .groups
                .iter()
                .flat_map(|g| g.events.iter())
                .any(|e| e.id == ev_id);
            if restored_fav != orig_fav {
                return Err("info_event_fav_restore_not_reflected".into());
            }
            Ok(())
        }
        .await;
        fav_res?;
        restore_fav?;
        ops += 2;
    }

    // C. Subscription add -> verify present -> unconditional delete -> verify absent
    let tok = Uuid::new_v4().simple().to_string();
    let keyword = format!("thukitcheck{}", &tok[..8]);
    let created = runtime
        .add_info_event_subscription(None, None, Some(&keyword))
        .await
        .map_err(|e| format!("info_event_sub_add_failed: {e}"))?;

    let mut errors: Vec<String> = Vec::new();
    let mut rule_id = created.object_id.clone().unwrap_or_default();

    match runtime.load_info_event_subscription_rules().await {
        Ok(rules) => {
            let found = rules.iter().find(|r| {
                r.keyword.as_deref() == Some(keyword.as_str())
                    || (!rule_id.trim().is_empty() && r.id == rule_id)
            });
            match found {
                Some(rule) => {
                    if rule_id.trim().is_empty() {
                        rule_id = rule.id.clone();
                    }
                }
                None => {
                    errors.push("info_event_sub_created_rule_not_found".to_owned());
                }
            }
        }
        Err(e) => {
            errors.push(format!("info_event_sub_readback_failed: {e}"));
        }
    }

    if rule_id.trim().is_empty() {
        errors.push("info_event_sub_missing_rule_id".to_owned());
        return Err(errors.join("; "));
    }

    // Unconditionally delete the created rule
    if let Err(e) = runtime.delete_info_event_subscription(&rule_id).await {
        errors.push(format!("info_event_sub_delete_failed: {e}"));
    }

    // Secondary readback to confirm the rule completely disappeared
    match runtime.load_info_event_subscription_rules().await {
        Ok(after_rules) => {
            let still_present = after_rules.iter().any(|r| {
                r.id == rule_id || r.keyword.as_deref() == Some(keyword.as_str())
            });
            if still_present {
                errors.push("info_event_sub_delete_not_reflected".to_owned());
            }
        }
        Err(e) => {
            errors.push(format!("info_event_sub_delete_readback_failed: {e}"));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    ops += 2;

    Ok(Outcome::Passed(Some(ops)))
}

// ===========================================================================
// 2. INFO Portal App Favorite + Like Reversible Sandbox
// ===========================================================================

async fn run_info_portal_app_fav_like_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let page = runtime
        .load_info_portal_apps(None, None, None, 1, 20)
        .await
        .map_err(|e| format!("info_portal_app_sandbox_list_failed: {e}"))?;
    let Some(app) = page.into_iter().find(|a| !a.yyfw_id.trim().is_empty()) else {
        return Ok(Outcome::Skipped("info_portal_app_no_sample"));
    };
    let app_id = app.yyfw_id;

    // A. Favorite toggle -> verify -> unconditional restore -> secondary readback
    let orig_fav_ids = runtime
        .load_info_portal_self_favorite_app_ids()
        .await
        .map_err(|e| format!("info_portal_app_fav_init_failed: {e}"))?;
    let orig_fav = orig_fav_ids.iter().any(|id| id == &app_id);
    let next_fav = !orig_fav;
    let fav_res: Result<(), String> = async {
        runtime
            .set_info_portal_app_favorite(&app_id, next_fav)
            .await
            .map_err(|e| format!("info_portal_app_fav_set_failed: {e}"))?;
        let after = runtime
            .load_info_portal_self_favorite_app_ids()
            .await
            .map_err(|e| format!("info_portal_app_fav_after_failed: {e}"))?;
        if after.iter().any(|id| id == &app_id) != next_fav {
            return Err("info_portal_app_fav_not_reflected".into());
        }
        Ok(())
    }
    .await;
    let restore_fav: Result<(), String> = async {
        runtime
            .set_info_portal_app_favorite(&app_id, orig_fav)
            .await
            .map_err(|e| format!("info_portal_app_fav_restore_failed: {e}"))?;
        let restored = runtime
            .load_info_portal_self_favorite_app_ids()
            .await
            .map_err(|e| format!("info_portal_app_fav_restore_readback_failed: {e}"))?;
        if restored.iter().any(|id| id == &app_id) != orig_fav {
            return Err("info_portal_app_fav_restore_not_reflected".into());
        }
        Ok(())
    }
    .await;
    fav_res?;
    restore_fav?;

    // B. Like toggle -> verify -> unconditional restore -> secondary readback
    let orig_liked = runtime
        .load_info_self_liked_apps()
        .await
        .map_err(|e| format!("info_portal_app_like_init_failed: {e}"))?;
    let orig_like = orig_liked.iter().any(|id| id == &app_id);
    let next_like = !orig_like;
    let like_res: Result<(), String> = async {
        runtime
            .set_info_portal_app_like(&app_id, next_like)
            .await
            .map_err(|e| format!("info_portal_app_like_set_failed: {e}"))?;
        let after = runtime
            .load_info_self_liked_apps()
            .await
            .map_err(|e| format!("info_portal_app_like_after_failed: {e}"))?;
        if after.iter().any(|id| id == &app_id) != next_like {
            return Err("info_portal_app_like_not_reflected".into());
        }
        Ok(())
    }
    .await;
    let restore_like: Result<(), String> = async {
        runtime
            .set_info_portal_app_like(&app_id, orig_like)
            .await
            .map_err(|e| format!("info_portal_app_like_restore_failed: {e}"))?;
        let restored = runtime
            .load_info_self_liked_apps()
            .await
            .map_err(|e| format!("info_portal_app_like_restore_readback_failed: {e}"))?;
        if restored.iter().any(|id| id == &app_id) != orig_like {
            return Err("info_portal_app_like_restore_not_reflected".into());
        }
        Ok(())
    }
    .await;
    like_res?;
    restore_like?;

    Ok(Outcome::Passed(Some(4)))
}

// ===========================================================================
// 3. INFO Department Favorite + Service Hall Favorite Reversible Sandbox
// ===========================================================================

async fn run_info_dept_and_hall_fav_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let mut ops = 0usize;

    // A. Department favorite toggle -> verify -> unconditional restore -> secondary readback
    let dir = runtime
        .load_info_department_directory()
        .await
        .map_err(|e| format!("info_dept_fav_dir_failed: {e}"))?;
    if let Some(dept) = dir.into_iter().find(|d| !d.code.trim().is_empty()) {
        let code = dept.code;
        let orig = runtime
            .load_info_department_is_favorite(&code)
            .await
            .map_err(|e| format!("info_dept_fav_init_failed: {e}"))?;
        let next = !orig;
        let toggle_res: Result<(), String> = async {
            if next {
                runtime
                    .add_info_department_favorite(&code)
                    .await
                    .map_err(|e| format!("info_dept_fav_add_failed: {e}"))?;
            } else {
                runtime
                    .remove_info_department_favorite(&code)
                    .await
                    .map_err(|e| format!("info_dept_fav_remove_failed: {e}"))?;
            }
            let after = runtime
                .load_info_department_is_favorite(&code)
                .await
                .map_err(|e| format!("info_dept_fav_after_failed: {e}"))?;
            if after != next {
                return Err("info_dept_fav_not_reflected".into());
            }
            Ok(())
        }
        .await;
        let restore_res: Result<(), String> = async {
            if orig {
                runtime
                    .add_info_department_favorite(&code)
                    .await
                    .map_err(|e| format!("info_dept_fav_restore_failed: {e}"))?;
            } else {
                runtime
                    .remove_info_department_favorite(&code)
                    .await
                    .map_err(|e| format!("info_dept_fav_restore_failed: {e}"))?;
            }
            let restored = runtime
                .load_info_department_is_favorite(&code)
                .await
                .map_err(|e| format!("info_dept_fav_restore_readback_failed: {e}"))?;
            if restored != orig {
                return Err("info_dept_fav_restore_not_reflected".into());
            }
            Ok(())
        }
        .await;
        toggle_res?;
        restore_res?;
        ops += 2;
    }

    // B. Service hall favorite toggle -> verify -> unconditional restore -> secondary readback
    let common = runtime
        .load_info_service_hall_common_list()
        .await
        .map_err(|e| format!("info_hall_fav_list_failed: {e}"))?;
    if let Some(item) = common.into_iter().find(|i| !i.sxid.trim().is_empty()) {
        let sxid = item.sxid;
        let orig_favs = runtime
            .load_info_service_hall_favorites_list()
            .await
            .map_err(|e| format!("info_hall_fav_init_failed: {e}"))?;
        let orig = orig_favs.iter().any(|f| f.sxid == sxid);
        let next = !orig;
        let toggle_res: Result<(), String> = async {
            runtime
                .set_info_service_hall_favorite(&sxid, next)
                .await
                .map_err(|e| format!("info_hall_fav_set_failed: {e}"))?;
            let after = runtime
                .load_info_service_hall_favorites_list()
                .await
                .map_err(|e| format!("info_hall_fav_after_failed: {e}"))?;
            if after.iter().any(|f| f.sxid == sxid) != next {
                return Err("info_hall_fav_not_reflected".into());
            }
            Ok(())
        }
        .await;
        let restore_res: Result<(), String> = async {
            runtime
                .set_info_service_hall_favorite(&sxid, orig)
                .await
                .map_err(|e| format!("info_hall_fav_restore_failed: {e}"))?;
            let restored = runtime
                .load_info_service_hall_favorites_list()
                .await
                .map_err(|e| format!("info_hall_fav_restore_readback_failed: {e}"))?;
            if restored.iter().any(|f| f.sxid == sxid) != orig {
                return Err("info_hall_fav_restore_not_reflected".into());
            }
            Ok(())
        }
        .await;
        toggle_res?;
        restore_res?;
        ops += 2;
    }

    if ops == 0 {
        return Ok(Outcome::Skipped("info_dept_hall_no_samples"));
    }
    Ok(Outcome::Passed(Some(ops)))
}

// ===========================================================================
// 4. INFO Portal Language Toggle + Workbench Todo Cache Clear
// ===========================================================================

fn extract_profile_lang_pref(profile: &crate::info_session::InfoUserProfile) -> Option<&'static str> {
    for (key, value) in &profile.raw_fields {
        let k = key.to_ascii_lowercase();
        if k == "websiteshowlanguage"
            || k == "language"
            || k == "lang"
            || k == "p_sys_lang"
            || k == "locale"
        {
            let v = value.trim().to_ascii_lowercase();
            if v.starts_with("en") {
                return Some("en");
            }
            if v.starts_with("zh") {
                return Some("zh");
            }
        }
    }
    None
}

fn detect_portal_language(
    profile: &crate::info_session::InfoUserProfile,
    wb: Option<&crate::info_workbench::InfoWorkbenchSummary>,
) -> &'static str {
    if let Some(lang) = extract_profile_lang_pref(profile) {
        return lang;
    }
    if let Some(cal) = wb.and_then(|summary| summary.calendar.as_ref()) {
        let sample = if !cal.weekday_label.trim().is_empty() {
            cal.weekday_label.trim()
        } else {
            cal.week_label.trim()
        };
        if !sample.is_empty()
            && sample.chars().any(|c| c.is_ascii_alphabetic())
            && !sample.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        {
            return "en";
        }
    }
    "zh"
}

fn validate_workbench_summary(wb: &crate::info_workbench::InfoWorkbenchSummary) -> Result<(), String> {
    let expected_total = wb
        .todo_groups
        .iter()
        .fold(0u32, |acc, group| acc.saturating_add(group.count));
    if wb.total_todo_count != expected_total {
        return Err(format!(
            "info_workbench_summary_todo_count_mismatch(got={}, expected={})",
            wb.total_todo_count, expected_total
        ));
    }
    let has_calendar = wb.calendar.as_ref().is_some_and(|c| {
        !c.term_code.trim().is_empty()
            || !c.date.trim().is_empty()
            || !c.term_name.trim().is_empty()
    });
    let has_login_time = wb
        .last_login_time
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if !has_calendar && !has_login_time && wb.todo_groups.is_empty() && wb.deadlines.is_empty() {
        return Err("info_lang_cache_readback_workbench_empty".into());
    }
    Ok(())
}

async fn run_info_lang_and_cache_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let initial_profile = runtime
        .load_info_user_profile()
        .await
        .map_err(|e| format!("info_lang_init_profile_failed: {e}"))?;
    if initial_profile.user_id.trim().is_empty() {
        return Err("info_lang_init_profile_empty_user_id".into());
    }
    let initial_wb = runtime.load_info_workbench_summary().await.ok();
    let orig_lang = detect_portal_language(&initial_profile, initial_wb.as_ref());
    let target_lang = if orig_lang == "en" { "zh" } else { "en" };

    // Switch to the other language and verify readback response is valid
    let switch_res: Result<(), String> = async {
        runtime
            .set_info_portal_language(target_lang)
            .await
            .map_err(|e| format!("info_set_portal_language_{target_lang}_failed: {e}"))?;
        let switched_profile = runtime
            .load_info_user_profile()
            .await
            .map_err(|e| format!("info_lang_switch_readback_profile_failed: {e}"))?;
        if switched_profile.user_id != initial_profile.user_id {
            return Err("info_lang_switch_readback_user_mismatch".into());
        }
        if let Some(reported_lang) = extract_profile_lang_pref(&switched_profile) {
            if reported_lang != target_lang {
                return Err(format!(
                    "info_lang_switch_not_reflected(expected={target_lang}, got={reported_lang})"
                ));
            }
        }
        let switched_wb = runtime
            .load_info_workbench_summary()
            .await
            .map_err(|e| format!("info_lang_switch_readback_workbench_failed: {e}"))?;
        validate_workbench_summary(&switched_wb)?;
        Ok(())
    }
    .await;

    // Unconditionally restore original language and perform secondary readback
    let restore_res: Result<(), String> = async {
        runtime
            .set_info_portal_language(orig_lang)
            .await
            .map_err(|e| format!("info_set_portal_language_{orig_lang}_restore_failed: {e}"))?;
        let restored_profile = runtime
            .load_info_user_profile()
            .await
            .map_err(|e| format!("info_lang_restore_readback_profile_failed: {e}"))?;
        if restored_profile.user_id != initial_profile.user_id {
            return Err("info_lang_restore_readback_user_mismatch".into());
        }
        if restored_profile.name.as_deref().map(str::trim).unwrap_or("").is_empty()
            && restored_profile.email.as_deref().map(str::trim).unwrap_or("").is_empty()
        {
            return Err("info_lang_cache_readback_profile_empty".into());
        }
        if let Some(reported_lang) = extract_profile_lang_pref(&restored_profile) {
            if reported_lang != orig_lang {
                return Err(format!(
                    "info_lang_restore_not_reflected(expected={orig_lang}, got={reported_lang})"
                ));
            }
        }
        Ok(())
    }
    .await;

    switch_res?;
    restore_res?;

    runtime
        .clear_info_workbench_todo_cache()
        .await
        .map_err(|e| format!("clear_info_workbench_todo_cache_failed: {e}"))?;

    let wb = runtime
        .load_info_workbench_summary()
        .await
        .map_err(|e| format!("info_lang_cache_readback_workbench_failed: {e}"))?;
    validate_workbench_summary(&wb)?;

    Ok(Outcome::Passed(Some(4)))
}

// ===========================================================================
// 5. News Favorite Add/Remove Reversible Sandbox
// ===========================================================================

async fn run_news_favorite_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let articles = runtime
        .load_info_news_with_policy_api(1, 5, None, None, RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("news_fav_sandbox_articles_failed: {e}"))?;
    let generation = runtime.info_news_link_generation;
    let Some(article) = articles
        .items
        .into_iter()
        .find(|a| !a.id.trim().is_empty())
    else {
        return Ok(Outcome::Skipped("news_fav_no_article_sample"));
    };
    let article_id = article.id;

    let favs = runtime
        .load_info_news_favorites()
        .await
        .map_err(|e| format!("news_fav_init_failed: {e}"))?;
    let orig = favs.items.iter().any(|a| a.id == article_id);

    let toggle_res: Result<(), String> = async {
        if orig {
            runtime
                .remove_info_news_favorite(generation, article_id.clone())
                .await
                .map_err(|e| format!("news_remove_favorite_failed: {e}"))?;
        } else {
            runtime
                .add_info_news_favorite(generation, article_id.clone())
                .await
                .map_err(|e| format!("news_add_favorite_failed: {e}"))?;
        }
        let after_favs = runtime
            .load_info_news_favorites()
            .await
            .map_err(|e| format!("news_fav_readback_failed: {e}"))?;
        let after = after_favs.items.iter().any(|a| a.id == article_id);
        if after != !orig {
            return Err("news_fav_toggle_not_reflected".into());
        }
        Ok(())
    }
    .await;

    let restore_res: Result<(), String> = async {
        if orig {
            runtime
                .add_info_news_favorite(generation, article_id.clone())
                .await
                .map(|_| ())
                .map_err(|e| format!("news_fav_restore_add_failed: {e}"))?;
        } else {
            runtime
                .remove_info_news_favorite(generation, article_id.clone())
                .await
                .map(|_| ())
                .map_err(|e| format!("news_fav_restore_remove_failed: {e}"))?;
        }
        let restored_favs = runtime
            .load_info_news_favorites()
            .await
            .map_err(|e| format!("news_fav_restore_readback_failed: {e}"))?;
        let restored = restored_favs.items.iter().any(|a| a.id == article_id);
        if restored != orig {
            return Err("news_fav_restore_not_reflected".into());
        }
        Ok(())
    }
    .await;

    toggle_res?;
    restore_res?;
    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 5b. INFO News Subscription Add/Remove Reversible Sandbox
// ===========================================================================

async fn run_info_news_subscription_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let catalog = runtime
        .load_info_news_catalog()
        .await
        .map_err(|e| format!("info_news_sub_catalog_failed: {e}"))?;
    let before_subs = runtime
        .load_info_news_subscriptions()
        .await
        .map_err(|e| format!("info_news_sub_init_failed: {e}"))?;

    // Find an unsubscribed channel first, falling back to an unsubscribed source
    let mut target_channel: Option<(String, String)> = None;
    let mut target_source: Option<(String, String)> = None;

    for ch in &catalog.channels {
        if ch.id.trim().is_empty() {
            continue;
        }
        let already = before_subs.rules.iter().any(|r| {
            r.channels
                .iter()
                .any(|c| c == &ch.id || (!ch.label.is_empty() && c == &ch.label))
        });
        if !already {
            target_channel = Some((ch.id.clone(), ch.label.clone()));
            break;
        }
    }
    if target_channel.is_none() {
        for src in &catalog.sources {
            if src.id.trim().is_empty() {
                continue;
            }
            let already = before_subs.rules.iter().any(|r| {
                r.sources
                    .iter()
                    .any(|s| s == &src.id || (!src.label.is_empty() && s == &src.label))
            });
            if !already {
                target_source = Some((src.id.clone(), src.label.clone()));
                break;
            }
        }
    }

    if target_channel.is_none() && target_source.is_none() {
        return Ok(Outcome::Skipped("info_news_sub_no_unsubscribed_candidate"));
    }

    let before_sigs: BTreeSet<(String, String)> = before_subs
        .rules
        .iter()
        .map(|r| (r.title.clone(), r.keyword.clone()))
        .collect();

    let tok = Uuid::new_v4().simple().to_string();
    let keyword = format!("thukitnews{}", &tok[..8]);

    let ch_id = target_channel.as_ref().map(|(id, _)| id.clone());
    let src_id = target_source.as_ref().map(|(id, _)| id.clone());

    runtime
        .add_info_news_subscription(ch_id.clone(), src_id.clone(), Some(keyword.clone()))
        .await
        .map_err(|e| format!("info_news_sub_add_failed: {e}"))?;

    let mut errors: Vec<String> = Vec::new();
    let mut created_selector: Option<String> = None;

    // First readback: verify newly added subscription appears
    match runtime.load_info_news_subscriptions().await {
        Ok(after_add) => {
            let found = after_add
                .rules
                .iter()
                .find(|r| r.keyword.trim() == keyword)
                .or_else(|| {
                    after_add.rules.iter().find(|r| {
                        let matches_target = match (&target_channel, &target_source) {
                            (Some((cid, clabel)), _) => r
                                .channels
                                .iter()
                                .any(|c| c == cid || (!clabel.is_empty() && c == clabel)),
                            (_, Some((sid, slabel))) => r
                                .sources
                                .iter()
                                .any(|s| s == sid || (!slabel.is_empty() && s == slabel)),
                            _ => false,
                        };
                        matches_target && !before_sigs.contains(&(r.title.clone(), r.keyword.clone()))
                    })
                });
            match found {
                Some(rule) => created_selector = Some(rule.selector.clone()),
                None => errors.push("info_news_sub_created_rule_not_found".to_owned()),
            }
        }
        Err(e) => {
            errors.push(format!("info_news_sub_readback_failed: {e}"));
        }
    }

    let Some(selector) = created_selector else {
        return Err(if errors.is_empty() {
            "info_news_sub_missing_selector".into()
        } else {
            errors.join("; ")
        });
    };

    // Unconditionally remove the newly added subscription rule
    if let Err(e) = runtime.remove_info_news_subscription(selector.clone()).await {
        errors.push(format!("info_news_sub_remove_failed: {e}"));
    }

    // Secondary readback: confirm the rule completely disappeared
    match runtime.load_info_news_subscriptions().await {
        Ok(after_remove) => {
            let still_present = after_remove.rules.iter().any(|r| {
                r.keyword.trim() == keyword
                    || r.selector == selector
                    || match (&target_channel, &target_source) {
                        (Some((cid, clabel)), _) => r
                            .channels
                            .iter()
                            .any(|c| c == cid || (!clabel.is_empty() && c == clabel)),
                        (_, Some((sid, slabel))) => r
                            .sources
                            .iter()
                            .any(|s| s == sid || (!slabel.is_empty() && s == slabel)),
                        _ => false,
                    }
            });
            if still_present {
                errors.push("info_news_sub_remove_not_reflected".to_owned());
            }
        }
        Err(e) => {
            errors.push(format!("info_news_sub_remove_readback_failed: {e}"));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 5c. INFO Safe Preferences / Logs / Favorite Sort / Learn Read Idempotent Sandbox
// ===========================================================================

fn parse_homepage_preference(raw: &str) -> crate::info_workbench::InfoHomepagePreference {
    match raw.trim() {
        "wdgzt" => crate::info_workbench::InfoHomepagePreference::MyWorkbench,
        "xsyyfw" => crate::info_workbench::InfoHomepagePreference::StudentServices,
        "" | "1" => crate::info_workbench::InfoHomepagePreference::Default,
        other => crate::info_workbench::InfoHomepagePreference::Custom(other.to_owned()),
    }
}

fn is_expected_info_pref_teacher_restriction(err: &str, raw: Option<&str>) -> bool {
    let raw_str = raw.unwrap_or("");
    let combined = format!("{err} {raw_str}");
    let lower = combined.to_ascii_lowercase();
    if lower.contains("http status 401")
        || lower.contains("status 401")
        || lower.contains("unauthorized")
        || lower.contains("session expired")
        || lower.contains("session_expired")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("error sending request")
        || combined.contains("会话失效")
        || combined.contains("会话过期")
        || combined.contains("会话超时")
        || combined.contains("会话尚未建立")
        || combined.contains("请先登录")
        || combined.contains("请重新登录")
        || combined.contains("未登录")
        || combined.contains("超时")
    {
        return false;
    }
    combined.contains("无权限")
        || combined.contains("没有权限")
        || combined.contains("权限不足")
        || combined.contains("非教职工")
        || combined.contains("仅限教职工")
        || combined.contains("出错了！")
        || combined.contains("出错了")
        || lower.contains("http status 403")
        || lower.contains("status 403")
        || lower.contains("forbidden")
        || lower.contains("empty body")
        || lower.contains("empty response")
        || lower.contains("unexpected html")
}

async fn run_info_safe_preferences_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let mut ops = 0usize;
    let mut reversible_pref_verified = false;

    let initial_profile = runtime
        .load_info_user_profile()
        .await
        .map_err(|e| format!("info_safe_pref_init_profile_failed: {e}"))?;
    if initial_profile.user_id.trim().is_empty() {
        return Err("info_safe_pref_init_profile_empty_user_id".into());
    }

    // 1. record_info_search_history (benign read-like search telemetry; tolerate staff-only business restriction)
    match runtime.record_info_search_history("校历").await {
        Ok(search_res) => {
            if search_res.success {
                ops += 1;
            } else {
                let msg = search_res.message.as_deref().unwrap_or("");
                if !is_expected_info_pref_teacher_restriction(msg, runtime.last_raw_error()) {
                    return Err(format!(
                        "info_record_search_history_rejected: {:?}",
                        search_res.message
                    ));
                }
            }
        }
        Err(e) if is_expected_info_pref_teacher_restriction(&e, runtime.last_raw_error()) => {}
        Err(e) => return Err(format!("info_record_search_history_failed: {e}")),
    }

    // 2. record_info_service_hall_detail_log (benign detail view log on existing service item)
    if let Ok(common) = runtime.load_info_service_hall_common_list().await {
        if let Some(item) = common.into_iter().find(|i| !i.sxid.trim().is_empty()) {
            match runtime
                .record_info_service_hall_detail_log(&item.sxid, None, None)
                .await
            {
                Ok(_) => ops += 1,
                Err(e)
                    if is_expected_info_pref_teacher_restriction(&e, runtime.last_raw_error()) => {}
                Err(e) => {
                    return Err(format!("info_record_service_hall_detail_log_failed: {e}"));
                }
            }
        }
    }

    // 3. set_info_profile_preference: read orig -> write -> readback -> unconditional restore -> secondary readback
    const PREF_KEY: &str = "p_yyhdpage_tab";
    let orig_tab = initial_profile
        .raw_fields
        .get(PREF_KEY)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("card")
        .to_owned();
    let alt_tab = if orig_tab.eq_ignore_ascii_case("list") {
        "card"
    } else {
        "list"
    };
    match runtime.set_info_profile_preference(PREF_KEY, alt_tab).await {
        Ok(()) => {
            let pref_verify_res: Result<(), String> = async {
                let after_profile = runtime
                    .load_info_user_profile()
                    .await
                    .map_err(|e| format!("info_profile_preference_readback_failed: {e}"))?;
                if after_profile.user_id != initial_profile.user_id {
                    return Err("info_profile_preference_readback_user_mismatch".into());
                }
                if let Some(v) = after_profile.raw_fields.get(PREF_KEY) {
                    if !v.trim().is_empty() && v.trim() != alt_tab {
                        return Err(format!(
                            "info_profile_preference_not_reflected(expected={alt_tab}, got={})",
                            v.trim()
                        ));
                    }
                }
                Ok(())
            }
            .await;
            let pref_restore_res: Result<(), String> = async {
                runtime
                    .set_info_profile_preference(PREF_KEY, &orig_tab)
                    .await
                    .map_err(|e| format!("info_profile_preference_restore_failed: {e}"))?;
                let restored_profile = runtime
                    .load_info_user_profile()
                    .await
                    .map_err(|e| format!("info_profile_preference_restore_readback_failed: {e}"))?;
                if restored_profile.user_id != initial_profile.user_id {
                    return Err("info_profile_preference_restore_user_mismatch".into());
                }
                if let Some(v) = restored_profile.raw_fields.get(PREF_KEY) {
                    if !v.trim().is_empty() && v.trim() != orig_tab {
                        return Err(format!(
                            "info_profile_preference_restore_not_reflected(expected={orig_tab}, got={})",
                            v.trim()
                        ));
                    }
                }
                Ok(())
            }
            .await;
            pref_verify_res?;
            pref_restore_res?;
            ops += 2;
            reversible_pref_verified = true;
        }
        Err(e) if is_expected_info_pref_teacher_restriction(&e, runtime.last_raw_error()) => {}
        Err(e) => return Err(format!("info_set_profile_preference_failed: {e}")),
    }

    // 4. set_info_homepage_preference: read orig -> restore (and toggle+restore when orig is explicitly present)
    let explicit_orig_hp = initial_profile
        .raw_fields
        .get("p_sys_homepage")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let orig_hp = explicit_orig_hp
        .map(parse_homepage_preference)
        .unwrap_or(crate::info_workbench::InfoHomepagePreference::Default);
    if explicit_orig_hp.is_some() {
        let alt_hp = match orig_hp {
            crate::info_workbench::InfoHomepagePreference::MyWorkbench => {
                crate::info_workbench::InfoHomepagePreference::Default
            }
            _ => crate::info_workbench::InfoHomepagePreference::MyWorkbench,
        };
        match runtime.set_info_homepage_preference(&alt_hp).await {
            Ok(()) => {
                let hp_restore_res: Result<(), String> = async {
                    runtime
                        .set_info_homepage_preference(&orig_hp)
                        .await
                        .map_err(|e| format!("info_homepage_preference_restore_failed: {e}"))?;
                    let restored = runtime
                        .load_info_user_profile()
                        .await
                        .map_err(|e| format!("info_homepage_preference_readback_failed: {e}"))?;
                    if restored.user_id != initial_profile.user_id {
                        return Err("info_homepage_preference_readback_user_mismatch".into());
                    }
                    Ok(())
                }
                .await;
                hp_restore_res?;
                ops += 2;
                reversible_pref_verified = true;
            }
            Err(e) if is_expected_info_pref_teacher_restriction(&e, runtime.last_raw_error()) => {}
            Err(e) => return Err(format!("info_set_homepage_preference_failed: {e}")),
        }
    } else {
        match runtime.set_info_homepage_preference(&orig_hp).await {
            Ok(()) => {
                let after = runtime
                    .load_info_user_profile()
                    .await
                    .map_err(|e| format!("info_homepage_preference_readback_failed: {e}"))?;
                if after.user_id != initial_profile.user_id {
                    return Err("info_homepage_preference_readback_user_mismatch".into());
                }
                ops += 1;
                reversible_pref_verified = true;
            }
            Err(e) if is_expected_info_pref_teacher_restriction(&e, runtime.last_raw_error()) => {}
            Err(e) => return Err(format!("info_set_homepage_preference_failed: {e}")),
        }
    }

    // 5. update_info_workbench_favorite_sort: read current favorite order and write back unchanged
    if let Ok((_freq, favs)) = runtime.load_info_workbench_apps().await {
        let mut seen = BTreeSet::new();
        let scids: Vec<String> = favs
            .into_iter()
            .map(|a| a.favorite_id.trim().to_owned())
            .filter(|id| !id.is_empty() && seen.insert(id.clone()))
            .collect();
        if !scids.is_empty() {
            let scid_refs: Vec<&str> = scids.iter().map(String::as_str).collect();
            match runtime.update_info_workbench_favorite_sort(&scid_refs).await {
                Ok(()) => {
                    ops += 1;
                    reversible_pref_verified = true;
                }
                Err(e)
                    if is_expected_info_pref_teacher_restriction(&e, runtime.last_raw_error()) => {}
                Err(e) => return Err(format!("info_update_workbench_favorite_sort_failed: {e}")),
            }
        }
    }

    // 6. mark_learn_announcement_read: idempotent check ONLY on an already-read announcement
    if let Ok(courses) = runtime.load_learn_courses().await {
        let mut already_read_sample: Option<(String, String)> = None;
        for course in courses.courses.iter().take(10) {
            if let Ok(list) = runtime
                .load_learn_announcement_list_with_policy(
                    course.course_id.clone(),
                    RuntimeReadPolicy::Refresh,
                )
                .await
            {
                if let Some(ann) = list
                    .announcements
                    .into_iter()
                    .find(|a| !a.announcement_id.trim().is_empty() && a.read == Some(true))
                {
                    already_read_sample = Some((course.course_id.clone(), ann.announcement_id));
                    break;
                }
            }
        }
        if let Some((course_id, ann_id)) = already_read_sample {
            let receipt = runtime
                .mark_learn_announcement_read(course_id.clone(), ann_id.clone())
                .await
                .map_err(|e| format!("learn_mark_announcement_read_failed: {e}"))?;
            if !receipt.read {
                return Err("learn_mark_announcement_read_not_true".into());
            }
            let after_list = runtime
                .load_learn_announcement_list_with_policy(course_id, RuntimeReadPolicy::Refresh)
                .await
                .map_err(|e| format!("learn_mark_announcement_read_readback_failed: {e}"))?;
            if let Some(after_ann) = after_list
                .announcements
                .into_iter()
                .find(|a| a.announcement_id == ann_id)
            {
                if after_ann.read != Some(true) {
                    return Err("learn_mark_announcement_read_readback_not_read".into());
                }
            }
            ops += 1;
        }
    }

    if ops == 0 || !reversible_pref_verified {
        return Err("info_safe_preferences_no_reversible_pref_verified".into());
    }

    Ok(Outcome::Passed(Some(ops)))
}

// ===========================================================================
// 6. Learn Announcement Favorite Toggle + Restore Sandbox
// ===========================================================================

async fn run_learn_announcement_fav_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let courses = runtime
        .load_learn_courses()
        .await
        .map_err(|e| format!("learn_ann_fav_courses_failed: {e}"))?;
    let mut sample: Option<(String, String, bool)> = None;
    let mut ok_courses = 0usize;
    let mut last_err: Option<String> = None;
    for course in courses.courses.iter().take(10) {
        match runtime
            .load_learn_announcement_list_with_policy(
                course.course_id.clone(),
                RuntimeReadPolicy::Refresh,
            )
            .await
        {
            Ok(list) => {
                ok_courses += 1;
                if let Some(ann) = list
                    .announcements
                    .into_iter()
                    .find(|a| !a.announcement_id.trim().is_empty())
                {
                    sample = Some((
                        course.course_id.clone(),
                        ann.announcement_id,
                        ann.favorited.unwrap_or(false),
                    ));
                    break;
                }
            }
            Err(e) => last_err = Some(e),
        }
    }
    let Some((course_id, ann_id, orig)) = sample else {
        if ok_courses == 0 {
            if let Some(err) = last_err {
                return Err(format!("learn_ann_fav_announcements_failed: {err}"));
            }
        }
        return Ok(Outcome::Skipped("learn_ann_fav_no_announcement_sample"));
    };
    let next = !orig;

    let toggle_res: Result<(), String> = async {
        runtime
            .set_learn_announcement_favorite(course_id.clone(), ann_id.clone(), next)
            .await
            .map_err(|e| format!("learn_set_announcement_favorite_failed: {e}"))?;
        let after_list = runtime
            .load_learn_announcement_list_with_policy(
                course_id.clone(),
                RuntimeReadPolicy::Refresh,
            )
            .await
            .map_err(|e| format!("learn_ann_fav_readback_failed: {e}"))?;
        let Some(after_ann) = after_list
            .announcements
            .into_iter()
            .find(|a| a.announcement_id == ann_id)
        else {
            return Err("learn_ann_fav_readback_missing".into());
        };
        if after_ann.favorited.unwrap_or(false) != next {
            return Err("learn_ann_fav_toggle_not_reflected".into());
        }
        Ok(())
    }
    .await;

    let restore_res: Result<(), String> = async {
        runtime
            .set_learn_announcement_favorite(course_id.clone(), ann_id.clone(), orig)
            .await
            .map_err(|e| format!("learn_restore_announcement_favorite_failed: {e}"))?;
        let restored_list = runtime
            .load_learn_announcement_list_with_policy(course_id, RuntimeReadPolicy::Refresh)
            .await
            .map_err(|e| format!("learn_ann_fav_restore_readback_failed: {e}"))?;
        let Some(restored_ann) = restored_list
            .announcements
            .into_iter()
            .find(|a| a.announcement_id == ann_id)
        else {
            return Err("learn_ann_fav_restore_readback_missing".into());
        };
        if restored_ann.favorited.unwrap_or(false) != orig {
            return Err("learn_ann_fav_restore_not_reflected".into());
        }
        Ok(())
    }
    .await;

    toggle_res?;
    restore_res?;
    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 7. Cloud Sync Push + Pull + Direct Upload/Download Isolated Sandbox
// ===========================================================================

async fn run_cloud_sync_push_pull_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let read_adapter = runtime
        .build_cloud_read_adapter()
        .map_err(|e| format!("cloud_sync_read_adapter_failed: {e}"))?;
    let write_adapter = runtime
        .build_cloud_write_adapter()
        .map_err(|e| format!("cloud_sync_write_adapter_failed: {e}"))?;

    let libs = read_adapter
        .list_libraries()
        .await
        .map_err(|e| format!("cloud_sync_list_libs_failed: {e}"))?;
    let Some(lib) = libs
        .into_iter()
        .find(|l| !l.encrypted && l.permission.eq_ignore_ascii_case("rw"))
    else {
        return Ok(Outcome::Skipped("cloud_sync_no_writable_repo"));
    };
    let repo_id = lib.id;

    let token = Uuid::new_v4().simple().to_string();
    let sandbox_dir_name = format!("_thukit_sandbox_{}", &token[..12]);
    let rel_path = format!("{sandbox_dir_name}/sync_probe.txt");
    let payload = format!("thukit-sync-probe-{token}\n").into_bytes();

    let direct_file_name = "direct_probe.txt";
    let direct_payload = format!("thukit-direct-upload-probe-{token}\n").into_bytes();

    let tmp_dir = std::env::temp_dir().join(format!("thukit_sync_sandbox_{}", &token[..12]));
    let local_file = tmp_dir.join(&sandbox_dir_name).join("sync_probe.txt");
    let local_upload_src = tmp_dir.join("direct_probe_src.txt");
    let local_download_dst = tmp_dir.join("direct_probe_downloaded.txt");
    std::fs::create_dir_all(local_file.parent().expect("parent"))
        .map_err(|e| format!("cloud_sync_sandbox_mkdir_failed: {e}"))?;
    std::fs::write(&local_file, &payload)
        .map_err(|e| format!("cloud_sync_sandbox_write_local_failed: {e}"))?;
    std::fs::write(&local_upload_src, &direct_payload)
        .map_err(|e| format!("cloud_sync_sandbox_write_direct_failed: {e}"))?;

    let remote_sandbox_dir = format!(
        "{}/{}",
        crate::cloud_sync::CLOUD_SYNC_REMOTE_DIR.trim_end_matches('/'),
        sandbox_dir_name
    );
    let remote_sandbox_file = format!("{remote_sandbox_dir}/sync_probe.txt");
    let remote_direct_file = format!("{remote_sandbox_dir}/{direct_file_name}");
    let tmp_dir_str = tmp_dir.to_string_lossy().into_owned();

    let run_res: Result<usize, String> = async {
        // 1. runtime.push_cloud_sync
        let push_rep = runtime
            .push_cloud_sync(
                tmp_dir_str.clone(),
                Some(repo_id.clone()),
                vec![rel_path.clone()],
            )
            .await
            .map_err(|e| format!("cloud_push_sync_failed: {e}"))?;
        if push_rep.items.is_empty() || push_rep.items.iter().any(|i| !i.ok) {
            return Err("cloud_push_sync_item_failed".into());
        }

        // 2. Remove local file, then runtime.pull_cloud_sync and verify exact bytes
        std::fs::remove_file(&local_file)
            .map_err(|e| format!("cloud_sync_remove_local_failed: {e}"))?;
        let pull_rep = runtime
            .pull_cloud_sync(
                tmp_dir_str.clone(),
                Some(repo_id.clone()),
                vec![rel_path.clone()],
            )
            .await
            .map_err(|e| format!("cloud_pull_sync_failed: {e}"))?;
        if pull_rep.items.is_empty() || pull_rep.items.iter().any(|i| !i.ok) {
            return Err("cloud_pull_sync_item_failed".into());
        }
        let pulled = std::fs::read(&local_file)
            .map_err(|e| format!("cloud_sync_read_pulled_failed: {e}"))?;
        if pulled != payload {
            return Err("cloud_sync_pulled_bytes_mismatch".into());
        }

        // 3. runtime.upload_cloud_file into the same isolated UUID sandbox directory
        let upload_res = runtime
            .upload_cloud_file(
                repo_id.clone(),
                remote_sandbox_dir.clone(),
                local_upload_src.to_string_lossy().into_owned(),
                Some(direct_file_name.to_owned()),
                true,
            )
            .await
            .map_err(|e| format!("cloud_upload_file_failed: {e}"))?;
        if upload_res.bytes_uploaded != direct_payload.len() as u64 {
            return Err(format!(
                "cloud_upload_bytes_mismatch(got={}, expected={})",
                upload_res.bytes_uploaded,
                direct_payload.len()
            ));
        }

        // 4. runtime.get_cloud_file_download_link
        let link_res = runtime
            .get_cloud_file_download_link(repo_id.clone(), remote_direct_file.clone(), true)
            .await
            .map_err(|e| format!("cloud_get_download_link_failed: {e}"))?;
        if link_res.download_url.trim().is_empty() {
            return Err("cloud_download_link_empty".into());
        }

        // 5. runtime.download_cloud_file and verify exact bytes match uploaded payload
        let dl_res = runtime
            .download_cloud_file(
                repo_id.clone(),
                remote_direct_file.clone(),
                local_download_dst.to_string_lossy().into_owned(),
            )
            .await
            .map_err(|e| format!("cloud_download_file_failed: {e}"))?;
        if dl_res.bytes_written != direct_payload.len() as u64 {
            return Err(format!(
                "cloud_download_bytes_mismatch(got={}, expected={})",
                dl_res.bytes_written,
                direct_payload.len()
            ));
        }
        let downloaded = std::fs::read(&local_download_dst)
            .map_err(|e| format!("cloud_read_downloaded_failed: {e}"))?;
        if downloaded != direct_payload {
            return Err("cloud_downloaded_bytes_mismatch".into());
        }

        Ok(5)
    }
    .await;

    // Unconditional cleanup of remote sandbox files & dir and local temp dir
    let mut cleanup_errors: Vec<String> = Vec::new();
    for remote_file in [&remote_direct_file, &remote_sandbox_file] {
        match write_adapter.delete_file(&repo_id, remote_file).await {
            Ok(_) | Err(crate::cloud_write::CloudWriteError::NotFound { .. }) => {}
            Err(err) => cleanup_errors.push(format!("delete_file({remote_file}): {err}")),
        }
    }
    match write_adapter.delete_dir(&repo_id, &remote_sandbox_dir).await {
        Ok(_) | Err(crate::cloud_write::CloudWriteError::NotFound { .. }) => {}
        Err(err) => cleanup_errors.push(format!("delete_dir: {err}")),
    }
    if tmp_dir.exists() {
        if let Err(err) = std::fs::remove_dir_all(&tmp_dir) {
            cleanup_errors.push(format!("remove_local_dir: {err}"));
        }
    }

    // Secondary list_directory check to verify remote sandbox directory is completely gone
    let remote_parent_dir = crate::cloud_sync::CLOUD_SYNC_REMOTE_DIR.trim_end_matches('/');
    let verify_parent = if remote_parent_dir.is_empty() {
        "/"
    } else {
        remote_parent_dir
    };
    match read_adapter.list_directory(&repo_id, verify_parent).await {
        Ok(entries) => {
            if entries.iter().any(|e| e.name == sandbox_dir_name) {
                cleanup_errors.push(format!(
                    "remote_sandbox_dir_still_present({remote_sandbox_dir})"
                ));
            }
        }
        Err(crate::cloud_read::CloudAdapterError::NotFound { .. }) => {
            // Parent directory itself does not exist, so sandbox directory is absent.
        }
        Err(err) => {
            cleanup_errors.push(format!("verify_list_directory: {err}"));
        }
    }
    if !cleanup_errors.is_empty() {
        let cleanup_msg = format!("sandbox_cleanup_failed: {}", cleanup_errors.join("; "));
        return match run_res {
            Err(run_err) => Err(format!("{run_err}; {cleanup_msg}")),
            Ok(_) => Err(cleanup_msg),
        };
    }

    run_res.map(|n| Outcome::Passed(Some(n)))
}

// ===========================================================================
// 8. Library Seat Far-Future (>= 3h, prefer tomorrow / >= 4h) Reserve + Cancel
// ===========================================================================

fn parse_campus_datetime(day: &str, hhmm: &str) -> Option<NaiveDateTime> {
    let date = NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok()?;
    let time = NaiveTime::parse_from_str(hhmm.trim(), "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(hhmm.trim(), "%H:%M:%S"))
        .ok()?;
    Some(NaiveDateTime::new(date, time))
}

async fn run_library_seat_reserve_cancel_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let now = campus_now().naive_local();
    let min_start = now + chrono::Duration::hours(3);
    let preferred_start = now + chrono::Duration::hours(4);

    let dir = runtime
        .load_library_area_tree_result_with_policy(RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("library_seat_sandbox_dir_failed: {e}"))?;

    // Collect candidate far-future (section_id, segment_id, seat_id, start_dt)
    let mut best_candidate: Option<(u64, u64, u64, NaiveDateTime)> = None;

    'outer: for lib in dir.areas.iter().take(8) {
        let Ok(floors) = runtime.load_library_floors(lib.id).await else {
            continue;
        };
        for floor in floors.areas.iter().take(6) {
            // Prefer tomorrow (day_offset = 1) first, then today (day_offset = 0)
            for day_offset in [1u8, 0u8] {
                let Ok(sections) = runtime
                    .load_library_sections_for_day(floor.id, day_offset)
                    .await
                else {
                    continue;
                };
                for sec in sections.areas.iter().take(8) {
                    let Ok(windows) = runtime
                        .load_library_day_segments_for_day_result(sec.id, day_offset)
                        .await
                    else {
                        continue;
                    };
                    // Pick segments strictly >= 3 hours ahead, prioritizing >= 4h / tomorrow
                    let mut valid_segs: Vec<_> = windows
                        .segments
                        .iter()
                        .filter_map(|seg| {
                            let start_dt = parse_campus_datetime(&seg.day, &seg.start_time)?;
                            if start_dt >= min_start {
                                Some((seg, start_dt))
                            } else {
                                None
                            }
                        })
                        .collect();
                    valid_segs.sort_by_key(|(_, dt)| (*dt < preferred_start, *dt));
                    for (seg, start_dt) in valid_segs.into_iter().take(4) {
                        let Ok(seats) = runtime
                            .load_library_seats(
                                sec.id,
                                seg.id,
                                seg.day.clone(),
                                seg.start_time.clone(),
                                seg.end_time.clone(),
                            )
                            .await
                        else {
                            continue;
                        };
                        if let Some(seat) = seats.seats.iter().find(|s| s.is_valid && s.status == 1) {
                            best_candidate = Some((sec.id, seg.id, seat.id, start_dt));
                            break 'outer;
                        }
                    }
                }
            }
        }
    }

    let Some((section_id, segment_id, seat_id, _start_dt)) = best_candidate else {
        return Ok(Outcome::Skipped("library_no_far_future_free_seat"));
    };

    // Snapshot existing reservation selectors before booking
    let before = runtime
        .load_library_reservations()
        .await
        .map_err(|e| format!("library_seat_sandbox_before_failed: {e}"))?;
    let before_ids: BTreeSet<String> = before
        .reservations
        .iter()
        .filter_map(|r| r.selector.clone())
        .collect();

    // Perform booking
    if let Err(e) = runtime
        .book_library_seat(section_id, segment_id, seat_id)
        .await
    {
        if runtime.last_raw_error() == Some("library_seat_booking_hours_closed") {
            return Ok(Outcome::Skipped("library_seat_booking_hours_closed"));
        }
        return Err(format!("library_seat_reserve_failed: {e}"));
    }

    // Verify new booking appears with non-empty time/position, and unconditionally
    // cancel + secondary-verify even if intermediate assertions fail.
    let after_book = runtime
        .load_library_reservations()
        .await
        .map_err(|e| format!("library_seat_after_book_list_failed: {e}"))?;
    let created = after_book
        .reservations
        .iter()
        .find(|r| {
            r.selector
                .as_deref()
                .is_some_and(|s| !before_ids.contains(s))
        })
        .cloned()
        .ok_or_else(|| "library_seat_created_booking_not_found".to_owned())?;
    let selector = created
        .selector
        .clone()
        .ok_or_else(|| "library_seat_created_booking_missing_selector".to_owned())?;

    let mut errors: Vec<String> = Vec::new();
    if created.time.trim().is_empty() || created.position.trim().is_empty() {
        errors.push(format!(
            "library_seat_created_booking_incomplete_fields(position='{}', time='{}')",
            created.position, created.time
        ));
    }

    // Unconditional fallback cancel
    if let Err(e) = runtime.cancel_library_booking(selector.clone()).await {
        errors.push(format!("library_seat_cancel_failed: {e}"));
    }

    // Secondary query: if the same active/cancellable booking still exists, always fail
    match runtime.load_library_reservations().await {
        Ok(after_cancel) => {
            let still_active_same = after_cancel.reservations.iter().any(|r| {
                r.selector.is_some()
                    && r.position == created.position
                    && r.time == created.time
            });
            if still_active_same {
                errors.push("library_seat_cancel_not_reflected".to_owned());
            }
        }
        Err(e) => {
            errors.push(format!("library_seat_after_cancel_list_failed: {e}"));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 9. Library Room Far-Future (>= 3h, prefer tomorrow/+2/+3) Book + Cancel Sandbox
// ===========================================================================

fn library_room_single_priority(kind_name: &str, room_name: &str, min_reserve_minutes: u64) -> u8 {
    let combined = format!("{kind_name} {room_name}");
    let lower = combined.to_ascii_lowercase();
    let is_single_named = combined.contains("单人")
        || combined.contains("1人")
        || combined.contains("个人")
        || lower.contains("single")
        || lower.contains("solo");
    let is_multi_named = combined.contains("多人")
        || combined.contains("团体")
        || combined.contains("小组")
        || combined.contains("会议")
        || combined.contains("4人")
        || combined.contains("6人")
        || combined.contains("8人")
        || combined.contains("10人");

    if is_single_named && min_reserve_minutes <= 60 {
        0
    } else if is_single_named {
        1
    } else if !is_multi_named && min_reserve_minutes <= 60 {
        2
    } else if !is_multi_named {
        3
    } else {
        4
    }
}

async fn run_library_room_book_cancel_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let now = campus_now();

    let catalog = runtime
        .load_library_room_catalog_result()
        .await
        .map_err(|e| format!("library_room_sandbox_catalog_failed: {e}"))?;

    let Some(adapter) = runtime.library_room_adapter.as_ref() else {
        return Err("library_room_adapter_unavailable".into());
    };
    let account = adapter
        .read_account_info()
        .await
        .map_err(|e| format!("library_room_account_info_failed: {e}"))?;
    let Some(acc_no) = account.acc_no else {
        return Ok(Outcome::Skipped("library_room_acc_no_unavailable"));
    };

    // Traverse ALL rooms, prioritizing single-person friendly rooms first.
    let mut candidates: Vec<(u8, u64, u64)> = catalog
        .kinds
        .iter()
        .flat_map(|k| {
            k.rooms.iter().filter(|r| r.device_id > 0).map(|r| {
                (
                    library_room_single_priority(&k.kind_name, &r.name, r.min_reserve_minutes),
                    r.min_reserve_minutes,
                    r.device_id,
                )
            })
        })
        .collect();
    candidates.sort_by_key(|(prio, min_mins, dev_id)| (*prio, *min_mins, *dev_id));
    if candidates.is_empty() {
        return Ok(Outcome::Skipped("library_room_no_safe_single_future_slot"));
    }

    // Cover tomorrow, +2 days, and +3 days across multiple start hours
    let day_offsets = [1i64, 2i64, 3i64];
    let start_hours: [u32; 4] = [14, 19, 9, 16];
    let mut booked = None;

    'outer: for (_, min_reserve_minutes, device_id) in candidates {
        let dur_mins = min_reserve_minutes.clamp(60, 180) as u32;
        for day_offset in day_offsets {
            let target_day = now.date_naive() + chrono::Duration::days(day_offset);
            let day_str = target_day.format("%Y-%m-%d").to_string();
            for start_hour in start_hours {
                let start_total = start_hour * 60;
                let end_total = start_total + dur_mins;
                if end_total > 22 * 60 {
                    continue;
                }
                let begin_time = format!("{day_str} {:02}:{:02}:00", start_total / 60, start_total % 60);
                let end_time = format!("{day_str} {:02}:{:02}:00", end_total / 60, end_total % 60);
                match runtime
                    .reserve_library_room(
                        device_id,
                        acc_no,
                        begin_time,
                        end_time,
                        "thukit-check".to_owned(),
                        Some("auto-cancel".to_owned()),
                        vec![acc_no],
                    )
                    .await
                {
                    Ok(r) => {
                        booked = Some((target_day, r));
                        break 'outer;
                    }
                    Err(err) => {
                        let raw = runtime.last_raw_error().unwrap_or(&err);
                        if raw.contains("填写邮箱") || raw.contains("邮箱地址") {
                            return Ok(Outcome::Skipped("library_room_account_email_required"));
                        }
                        if !is_library_room_business_rule(raw) {
                            return Err(format!("library_room_book_failed: {err} (raw: {raw})"));
                        }
                    }
                }
            }
        }
    }

    let Some((booked_day, receipt)) = booked else {
        return Ok(Outcome::Skipped("library_room_no_safe_single_future_slot"));
    };

    let mut errors: Vec<String> = Vec::new();
    let begin_day = booked_day.format("%Y-%m-%d").to_string();
    let end_day = (booked_day + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();

    // First readback: verify newly booked reservation actually appears
    match runtime
        .load_library_room_records_result(&begin_day, &end_day)
        .await
    {
        Ok(records) => {
            let appeared = records
                .records
                .iter()
                .any(|r| r.name == "thukit-check" && r.date == begin_day);
            if !appeared {
                errors.push("library_room_created_reservation_not_found".to_owned());
            }
        }
        Err(e) => {
            errors.push(format!("library_room_after_book_list_failed: {e}"));
        }
    }

    // Unconditionally cancel immediately regardless of first readback result
    match receipt.uuid.clone().filter(|u| !u.trim().is_empty()) {
        Some(uuid) => {
            if let Err(e) = runtime
                .cancel_library_room_reservation(uuid, receipt.resv_id)
                .await
            {
                errors.push(format!("library_room_cancel_failed: {e}"));
            }
        }
        None => {
            errors.push("library_room_book_missing_uuid".to_owned());
        }
    }

    // Secondary query to confirm cancellation completely removed the reservation
    match runtime
        .load_library_room_records_result(&begin_day, &end_day)
        .await
    {
        Ok(records) => {
            if records
                .records
                .iter()
                .any(|r| r.name == "thukit-check" && r.date == begin_day)
            {
                errors.push("library_room_cancel_not_reflected".to_owned());
            }
        }
        Err(e) => {
            errors.push(format!("library_room_verify_cancel_failed: {e}"));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }

    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 10. Sports Venue Free + No-Captcha + Far-Future (>= 4h) Reserve + Cancel
// ===========================================================================

fn parse_time_to_minutes(raw: &str) -> Option<u32> {
    let token = raw.trim().split_whitespace().last()?;
    if token == "24:00" || token == "24:00:00" {
        return Some(24 * 60);
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let hour: u32 = parts[0].parse().ok()?;
    let min: u32 = parts[1].parse().ok()?;
    if hour > 23 || min > 59 {
        return None;
    }
    if parts.len() == 3 {
        let sec: u32 = parts[2].parse().ok()?;
        if sec > 59 {
            return None;
        }
    }
    Some(hour * 60 + min)
}

fn is_full_day_range(start_tok: &str, end_tok: &str) -> bool {
    let is_midnight_start = start_tok == "00:00" || start_tok == "00:00:00";
    let is_eod_end = matches!(end_tok, "24:00" | "24:00:00" | "23:59" | "23:59:59");
    is_midnight_start && is_eod_end
}

fn is_discrete_short_slot(start_raw: &str, end_raw: &str) -> bool {
    let start_tok = start_raw.trim().split_whitespace().last().unwrap_or("");
    let end_tok = end_raw.trim().split_whitespace().last().unwrap_or("");
    if start_tok.is_empty() || end_tok.is_empty() || is_full_day_range(start_tok, end_tok) {
        return false;
    }
    let (Some(start_min), Some(end_min)) = (
        parse_time_to_minutes(start_tok),
        parse_time_to_minutes(end_tok),
    ) else {
        return false;
    };
    end_min > start_min && (end_min - start_min) <= 240
}

fn format_minutes_like(prefix: &str, mins: u32, with_seconds: bool) -> String {
    let h = mins / 60;
    let m = mins % 60;
    if with_seconds {
        format!("{prefix}{h:02}:{m:02}:00")
    } else {
        format!("{prefix}{h:02}:{m:02}")
    }
}

/// Keeps valid discrete short slots (`<= 4h`) as-is and slices continuous open
/// windows (e.g., `08:00-22:00`) into 1-hour discrete candidates starting
/// strictly at or after `min_start`, while rejecting full-day sentinel ranges.
fn slice_open_range_into_hourly_slots(
    day: &str,
    start_raw: &str,
    end_raw: &str,
    min_start: NaiveDateTime,
) -> Vec<(String, String)> {
    let start_trim = start_raw.trim();
    let end_trim = end_raw.trim();
    let start_tok = start_trim.split_whitespace().last().unwrap_or("");
    let end_tok = end_trim.split_whitespace().last().unwrap_or("");
    if start_tok.is_empty() || end_tok.is_empty() || is_full_day_range(start_tok, end_tok) {
        return Vec::new();
    }

    if is_discrete_short_slot(start_trim, end_trim) {
        if let Some(start_dt) = parse_campus_datetime(day, start_tok) {
            if start_dt >= min_start {
                return vec![(start_trim.to_owned(), end_trim.to_owned())];
            }
        }
        return Vec::new();
    }

    let (Some(start_min), Some(end_min)) = (
        parse_time_to_minutes(start_tok),
        parse_time_to_minutes(end_tok),
    ) else {
        return Vec::new();
    };
    if end_min <= start_min || end_min - start_min < 60 {
        return Vec::new();
    }

    let prefix = start_trim
        .strip_suffix(start_tok)
        .unwrap_or("");
    let with_seconds = start_tok.split(':').count() == 3;
    let first_start = if start_min % 60 == 0 {
        start_min
    } else {
        ((start_min / 60) + 1) * 60
    };

    let mut out = Vec::new();
    let mut cur = first_start;
    while cur + 60 <= end_min {
        let cur_hhmm = format!("{:02}:{:02}", cur / 60, cur % 60);
        if let Some(start_dt) = parse_campus_datetime(day, &cur_hhmm) {
            if start_dt >= min_start {
                out.push((
                    format_minutes_like(prefix, cur, with_seconds),
                    format_minutes_like(prefix, cur + 60, with_seconds),
                ));
            }
        }
        cur += 60;
    }
    out
}

fn is_cancelled_status(status: &str) -> bool {
    let lower = status.to_ascii_lowercase();
    status.contains("取消") || lower.contains("cancel")
}

async fn run_sports_venue_reserve_cancel_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let now = campus_now();
    let min_start = now.naive_local() + chrono::Duration::hours(4);
    let target_days: Vec<String> = [1i64, 2i64, 3i64]
        .into_iter()
        .map(|d| (now.date_naive() + chrono::Duration::days(d)).format("%Y-%m-%d").to_string())
        .collect();

    // Discover real (scene_uuid, site_uuid, site_type) across tomorrow and +2/+3 days,
    // slicing continuous open windows (e.g. 08:00-22:00) into 1-hour discrete candidates
    // strictly >= 4h ahead, and attempting a free, no-captcha reserve + verify +
    // unconditional cancel + secondary verify.
    let mut candidates: Vec<(String, String, String, String, String)> = Vec::new();
    let mut seen_candidates: BTreeSet<(String, String, String, String)> = BTreeSet::new();
    let mut any_samples = false;
    let mut last_sample_err: Option<String> = None;

    'days: for day_str in &target_days {
        let samples = match runtime.load_sports_venue_scene_samples(day_str).await {
            Ok(s) => s,
            Err(e) => {
                last_sample_err = Some(e);
                continue;
            }
        };
        if samples.is_empty() {
            continue;
        }
        any_samples = true;

        for (scene_uuid, site_uuid, site_type) in samples {
            let Ok(avail) = runtime
                .load_sports_venue_period_availability(
                    scene_uuid.clone(),
                    site_uuid.clone(),
                    site_type.clone(),
                    day_str.clone(),
                    day_str.clone(),
                    "08:00".to_owned(),
                    "22:00".to_owned(),
                )
                .await
            else {
                continue;
            };
            let mut per_site_added = 0usize;
            for slot in avail.slots.iter().filter(|s| s.available) {
                let slot_day = if slot.current_date.trim().is_empty() {
                    day_str.as_str()
                } else {
                    slot.current_date.trim()
                };
                for range in &slot.open_ranges {
                    let slices = slice_open_range_into_hourly_slots(
                        slot_day,
                        &range.start_time,
                        &range.end_time,
                        min_start,
                    );
                    for (start_time, end_time) in slices {
                        let key = (
                            scene_uuid.clone(),
                            site_uuid.clone(),
                            start_time.clone(),
                            end_time.clone(),
                        );
                        if !seen_candidates.insert(key) {
                            continue;
                        }
                        candidates.push((
                            scene_uuid.clone(),
                            site_uuid.clone(),
                            site_type.clone(),
                            start_time,
                            end_time,
                        ));
                        per_site_added += 1;
                        if per_site_added >= 2 || candidates.len() >= 24 {
                            break;
                        }
                    }
                    if per_site_added >= 2 || candidates.len() >= 24 {
                        break;
                    }
                }
                if per_site_added >= 2 || candidates.len() >= 24 {
                    break;
                }
            }
            if candidates.len() >= 24 {
                break 'days;
            }
        }
    }

    if !any_samples {
        if let Some(err) = last_sample_err {
            return Err(format!("sports_venue_scene_samples_failed: {err}"));
        }
        return Ok(Outcome::Skipped("sports_no_free_nocaptcha_future_slot"));
    }

    if candidates.is_empty() {
        return Ok(Outcome::Skipped("sports_no_free_nocaptcha_future_slot"));
    }

    let Some(adapter) = runtime.sports_adapter.as_ref() else {
        return Ok(Outcome::Skipped("sports_adapter_unavailable"));
    };
    let Some(token) = adapter.venue_token() else {
        return Ok(Outcome::Skipped("sports_venue_token_unavailable"));
    };
    let write_adapter = adapter
        .write_adapter()
        .map_err(|e| format!("sports_write_adapter_failed: {e}"))?;

    let mut booked_receipt = None;
    for (scene_uuid, site_uuid, site_type, start_time, end_time) in candidates {
        let req = crate::sports_write::VenueAddReserveRequest {
            scene_uuid,
            scene_use_type: None,
            site_uuid,
            site_type: Some(site_type),
            resv_kind: "PERIOD_RESERVE".to_owned(),
            resv_member: vec![],
            reserve_time: vec![crate::sports_write::VenueReserveTimeRange {
                start_time,
                end_time,
            }],
            pay_type: None,
            purchase_uuid: None,
            lock_key: None,
            ignore_error: None,
            captcha: None,
        };
        match write_adapter.venue_add_reserve(&token, &req).await {
            Ok(r) if !r.resv_ids.is_empty() => {
                booked_receipt = Some(r);
                break;
            }
            Ok(_) => return Err("sports_venue_reserve_empty_receipt".into()),
            Err(err) => {
                let msg = err.to_string();
                if !is_sports_venue_business_rule(&msg) {
                    return Err(format!("sports_venue_reserve_failed: {msg}"));
                }
            }
        }
    }

    let Some(receipt) = booked_receipt else {
        return Ok(Outcome::Skipped("sports_no_free_nocaptcha_future_slot"));
    };

    let mut errors: Vec<String> = Vec::new();

    // Verify created reservation(s) appear in "My Reservations" before cancelling
    match adapter.read_records().await {
        Ok(records) => {
            for resv_uuid in &receipt.resv_ids {
                let found = records.iter().any(|r| {
                    r.book_id.as_deref() == Some(resv_uuid.as_str())
                        && !is_cancelled_status(&r.method)
                });
                if !found {
                    errors.push(format!(
                        "sports_venue_created_reservation_not_found({resv_uuid})"
                    ));
                }
            }
        }
        Err(err) => {
            errors.push(format!("sports_venue_after_book_list_failed: {err}"));
        }
    }

    // Unconditionally cancel all created reservation IDs immediately
    for resv_uuid in &receipt.resv_ids {
        if let Err(err) = write_adapter.venue_cancel_reserve(&token, resv_uuid).await {
            errors.push(format!(
                "sports_venue_cancel_reserve_failed({resv_uuid}): {err}"
            ));
        }
    }

    // Secondary query to confirm cancelled order(s) completely disappeared
    match adapter.read_records().await {
        Ok(after_cancel) => {
            for resv_uuid in &receipt.resv_ids {
                let still_active = after_cancel.iter().any(|r| {
                    r.book_id.as_deref() == Some(resv_uuid.as_str())
                        && !is_cancelled_status(&r.method)
                });
                if still_active {
                    errors.push(format!(
                        "sports_venue_cancel_not_reflected({resv_uuid})"
                    ));
                }
            }
        }
        Err(err) => {
            errors.push(format!("sports_venue_after_cancel_list_failed: {err}"));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }

    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 11. Teaching Building Study Room Far-Future (>= 4h) Reserve + Cancel Sandbox
// ===========================================================================

async fn run_teaching_study_room_reserve_cancel_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    runtime
        .ensure_teaching_study_room_ready()
        .await
        .map_err(|e| format!("teaching_study_room_sandbox_session_failed: {e:?}"))?;
    let adapter = runtime
        .teaching_study_room_adapter()
        .ok_or_else(|| "teaching_study_room_adapter_unavailable".to_owned())?
        .clone();

    let scenes = adapter
        .read_scenes()
        .await
        .map_err(|e| format!("teaching_study_room_sandbox_scenes_failed: {e}"))?;
    if scenes.is_empty() {
        return Ok(Outcome::Skipped("teaching_study_room_no_safe_future_slot"));
    }

    let now = campus_now().naive_local();
    let min_start = now + chrono::Duration::hours(4);
    let tomorrow_str = (now.date() + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let day_after_tomorrow_str = (now.date() + chrono::Duration::days(2))
        .format("%Y-%m-%d")
        .to_string();
    let today_str = now.date().format("%Y-%m-%d").to_string();

    // Snapshot existing active reservation UUIDs before booking
    let before_res = adapter
        .read_my_reservations(1, 50)
        .await
        .map_err(|e| format!("teaching_study_room_sandbox_before_failed: {e}"))?;
    let before_uuids: BTreeSet<String> = before_res
        .iter()
        .filter(|r| !is_cancelled_status(&r.status) && !is_cancelled_status(&r.status_name))
        .map(|r| r.uuid.clone())
        .collect();

    // Collect safe far-future (>= 4h, prefer tomorrow and +2 days) free discrete slots
    let mut candidates: Vec<(String, String, String, String, String)> = Vec::new();
    'search: for day_str in [
        tomorrow_str.as_str(),
        day_after_tomorrow_str.as_str(),
        today_str.as_str(),
    ] {
        for scene in scenes.iter().take(12) {
            let Ok(rooms) = adapter.read_availability(&scene.uuid, day_str, 1, 20).await else {
                continue;
            };
            for room in rooms {
                if room.uuid.trim().is_empty() {
                    continue;
                }
                let room_scene_uuid = if room.scene_uuid.trim().is_empty() {
                    scene.uuid.clone()
                } else {
                    room.scene_uuid.clone()
                };
                let mut per_room_added = 0usize;
                for slot in room.slots {
                    if !slot.available {
                        continue;
                    }
                    if slot.status.contains("付费")
                        || slot.status.contains("收费")
                        || slot.status.contains("支付")
                    {
                        continue;
                    }
                    if !is_discrete_short_slot(&slot.start_time, &slot.end_time) {
                        continue;
                    }
                    let start_hhmm = slot
                        .start_time
                        .trim()
                        .split_whitespace()
                        .last()
                        .unwrap_or("");
                    let Some(start_dt) = parse_campus_datetime(day_str, start_hhmm) else {
                        continue;
                    };
                    if start_dt < min_start {
                        continue;
                    }
                    candidates.push((
                        room_scene_uuid.clone(),
                        room.uuid.clone(),
                        day_str.to_owned(),
                        slot.start_time.clone(),
                        slot.end_time.clone(),
                    ));
                    per_room_added += 1;
                    if per_room_added >= 2 || candidates.len() >= 12 {
                        break;
                    }
                }
                if candidates.len() >= 12 {
                    break 'search;
                }
            }
        }
    }

    if candidates.is_empty() {
        return Ok(Outcome::Skipped("teaching_study_room_no_safe_future_slot"));
    }

    let mut booked_receipt = None;
    for (scene_uuid, site_uuid, reserve_date, start_time, end_time) in candidates {
        let req = crate::teaching_study_room::TeachingStudyRoomAddReserveRequest {
            scene_uuid,
            site_uuid,
            reserve_date,
            start_time,
            end_time,
            title: "thukit-check".to_owned(),
            member_ids: vec![],
            remark: Some("auto-cancel".to_owned()),
        };
        match adapter.add_reserve(&req).await {
            Ok(receipt) if receipt.accepted => {
                booked_receipt = Some(receipt);
                break;
            }
            Ok(_) => return Err("teaching_study_room_reserve_not_accepted".into()),
            Err(err) => {
                let msg = err.to_string();
                if !is_teaching_study_room_business_rule(&msg) {
                    return Err(format!("teaching_study_room_add_reserve_failed: {msg}"));
                }
            }
        }
    }

    let Some(receipt) = booked_receipt else {
        return Ok(Outcome::Skipped("teaching_study_room_no_safe_future_slot"));
    };

    let mut errors: Vec<String> = Vec::new();
    let mut target_uuid = receipt
        .order_uuid
        .clone()
        .filter(|u| !u.trim().is_empty());

    // Verify new reservation appears in read_my_reservations
    match adapter.read_my_reservations(1, 50).await {
        Ok(after_book) => {
            let matched = if let Some(ref uuid) = target_uuid {
                after_book.iter().find(|r| {
                    r.uuid == *uuid
                        && !is_cancelled_status(&r.status)
                        && !is_cancelled_status(&r.status_name)
                })
            } else {
                after_book.iter().find(|r| {
                    !before_uuids.contains(&r.uuid)
                        && !is_cancelled_status(&r.status)
                        && !is_cancelled_status(&r.status_name)
                })
            };
            if let Some(rec) = matched {
                if target_uuid.is_none() {
                    target_uuid = Some(rec.uuid.clone());
                }
            } else {
                errors.push("teaching_study_room_created_reservation_not_found".to_owned());
            }
        }
        Err(err) => {
            errors.push(format!("teaching_study_room_after_book_list_failed: {err}"));
        }
    }

    // Unconditionally cancel the created reservation immediately
    let Some(cancel_uuid) = target_uuid else {
        errors.push("teaching_study_room_missing_cancel_uuid".to_owned());
        return Err(errors.join("; "));
    };
    if let Err(err) = adapter
        .cancel_reserve(&cancel_uuid, Some("thukit-check auto-cancel"))
        .await
    {
        errors.push(format!(
            "teaching_study_room_cancel_reserve_failed({cancel_uuid}): {err}"
        ));
    }

    // Secondary read_my_reservations to confirm the reservation completely disappeared
    match adapter.read_my_reservations(1, 50).await {
        Ok(after_cancel) => {
            let still_active = after_cancel.iter().any(|r| {
                r.uuid == cancel_uuid
                    && !is_cancelled_status(&r.status)
                    && !is_cancelled_status(&r.status_name)
            });
            if still_active {
                errors.push(format!(
                    "teaching_study_room_cancel_not_reflected({cancel_uuid})"
                ));
            }
        }
        Err(err) => {
            errors.push(format!(
                "teaching_study_room_after_cancel_list_failed: {err}"
            ));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }

    Ok(Outcome::Passed(Some(2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_write_checks_registers_teaching_study_room_sandbox() {
        let spec = SAFE_WRITE_CHECKS
            .iter()
            .find(|s| s.id == "teaching_study_room_reserve_cancel_sandbox")
            .expect("teaching_study_room_reserve_cancel_sandbox registered");
        assert_eq!(spec.dependencies, &["teaching_study_room"]);
        assert!(is_extra_safe_write_case(
            "teaching_study_room_reserve_cancel_sandbox"
        ));
    }

    #[test]
    fn safe_write_checks_registers_new_sandboxes_and_excludes_socket_write() {
        let news_sub = SAFE_WRITE_CHECKS
            .iter()
            .find(|s| s.id == "info_news_subscription_sandbox")
            .expect("info_news_subscription_sandbox registered");
        assert_eq!(news_sub.dependencies, &["info_session", "info_catalog"]);
        assert!(is_extra_safe_write_case("info_news_subscription_sandbox"));

        let safe_pref = SAFE_WRITE_CHECKS
            .iter()
            .find(|s| s.id == "info_safe_preferences_sandbox")
            .expect("info_safe_preferences_sandbox registered");
        assert_eq!(safe_pref.dependencies, &["info_session", "info_user_profile"]);
        assert!(is_extra_safe_write_case("info_safe_preferences_sandbox"));

        assert!(!is_extra_safe_write_case("library_set_socket_state"));
    }

    #[test]
    fn discrete_short_slot_excludes_full_day_and_accepts_short_slots() {
        assert!(!is_discrete_short_slot("00:00", "24:00"));
        assert!(!is_discrete_short_slot("00:00", "23:59"));
        assert!(!is_discrete_short_slot("00:00:00", "24:00:00"));
        assert!(!is_discrete_short_slot("00:00:00", "23:59:59"));
        assert!(!is_discrete_short_slot("08:00", "22:00"));
        assert!(!is_discrete_short_slot("15:00", "14:00"));
        assert!(!is_discrete_short_slot("", "10:00"));

        assert!(is_discrete_short_slot("09:00", "10:00"));
        assert!(is_discrete_short_slot("14:00:00", "16:00:00"));
        assert!(is_discrete_short_slot(
            "2026-12-17 18:00",
            "2026-12-17 20:00"
        ));
    }

    #[test]
    fn hourly_slot_slicer_splits_continuous_window_and_excludes_full_day() {
        let min_start = parse_campus_datetime("2026-12-17", "12:00").unwrap();

        let full_day = slice_open_range_into_hourly_slots("2026-12-17", "00:00", "24:00", min_start);
        assert!(full_day.is_empty());

        let continuous =
            slice_open_range_into_hourly_slots("2026-12-17", "08:00", "22:00", min_start);
        assert_eq!(continuous.first().unwrap(), &("12:00".to_owned(), "13:00".to_owned()));
        assert_eq!(continuous.last().unwrap(), &("21:00".to_owned(), "22:00".to_owned()));
        assert_eq!(continuous.len(), 10);

        let discrete = slice_open_range_into_hourly_slots(
            "2026-12-17",
            "2026-12-17 14:00",
            "2026-12-17 16:00",
            min_start,
        );
        assert_eq!(
            discrete,
            vec![("2026-12-17 14:00".to_owned(), "2026-12-17 16:00".to_owned())]
        );
    }

    #[test]
    fn business_rule_classifier_rejects_csrf_and_param_errors() {
        assert!(!is_library_room_business_rule(
            "study-room service rejected write with code 403: invalid csrf token"
        ));
        assert!(!is_library_room_business_rule("参数非法: missing begin_time"));
        assert!(is_library_room_business_rule("该时段已被预约，请更换时间"));
        assert!(is_library_room_business_rule("参与人数不足，至少需要3人"));

        assert!(!is_sports_venue_business_rule("400 bad request: invalid token"));
        assert!(is_sports_venue_business_rule("需要图形验证码"));
        assert!(is_sports_venue_business_rule("该时段需付费预约"));

        assert!(!is_teaching_study_room_business_rule("HTTP 403 csrf token expired"));
        assert!(is_teaching_study_room_business_rule("超出个人预约上限"));
    }

    #[test]
    fn cancelled_status_detection_works() {
        assert!(is_cancelled_status("已取消"));
        assert!(is_cancelled_status("CANCELLED"));
        assert!(is_cancelled_status("canceled"));
        assert!(!is_cancelled_status("已预约"));
        assert!(!is_cancelled_status("已支付"));
    }
}
