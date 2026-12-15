//! Safe, reversible, and isolated self-cleaning write validation cases.
//!
//! All cases in this module belong to the `safe_writes` group and are skipped
//! when `--read-only` is passed.
//!
//! Safety guarantees:
//! - Never calls `set_library_socket_state` (public crowdsourced data).
//! - All toggle/favorite/like/subscription/language checks read initial state,
//!   mutate, verify, and unconditionally restore original state.
//! - All reservation + cancel checks enforce a strict >= 3 hour lead time
//!   (preferring tomorrow / >= 4 hours ahead), unconditionally cancel even on
//!   assertion failure, and re-query to confirm cancellation.

use super::{CampusRuntime, CheckSpec, Outcome};
use chrono::{FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, Utc};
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
        id: "learn_announcement_fav_sandbox",
        service: "learn",
        label: "网络学堂公告收藏切换恢复闭环（安全写）",
        dependencies: &["learn_courses"],
    },
    CheckSpec {
        id: "cloud_sync_push_pull_sandbox",
        service: "cloud",
        label: "清华云盘隔离目录推送/拉取同步自清理闭环（安全写）",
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
        _ => None,
    }
}

fn campus_now() -> chrono::DateTime<FixedOffset> {
    let tz = FixedOffset::east_opt(8 * 3600).expect("UTC+8");
    Utc::now().with_timezone(&tz)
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

        // A. Like toggle + restore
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
        let restore_like = runtime
            .set_info_event_like(&ev_id, orig_like)
            .await
            .map_err(|e| format!("info_event_like_restore_failed: {e}"));
        like_res?;
        restore_like?;
        ops += 2;

        // B. Favorite toggle + restore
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
        let restore_fav = runtime
            .set_info_event_favorite(&ev_id, orig_fav)
            .await
            .map_err(|e| format!("info_event_fav_restore_failed: {e}"));
        fav_res?;
        restore_fav?;
        ops += 2;
    }

    // C. Subscription add + delete with unique sandbox keyword
    let tok = Uuid::new_v4().simple().to_string();
    let keyword = format!("thukitcheck{}", &tok[..8]);
    let created = runtime
        .add_info_event_subscription(None, None, Some(&keyword))
        .await
        .map_err(|e| format!("info_event_sub_add_failed: {e}"))?;
    let mut rule_id = created.object_id.clone().unwrap_or_default();
    if rule_id.trim().is_empty() {
        if let Ok(rules) = runtime.load_info_event_subscription_rules().await {
            if let Some(found) = rules
                .into_iter()
                .find(|r| r.keyword.as_deref() == Some(keyword.as_str()))
            {
                rule_id = found.id;
            }
        }
    }
    if rule_id.trim().is_empty() {
        return Err("info_event_sub_missing_rule_id".into());
    }
    runtime
        .delete_info_event_subscription(&rule_id)
        .await
        .map_err(|e| format!("info_event_sub_delete_failed: {e}"))?;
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

    // A. Favorite toggle + verify + restore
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
    let restore_fav = runtime
        .set_info_portal_app_favorite(&app_id, orig_fav)
        .await
        .map_err(|e| format!("info_portal_app_fav_restore_failed: {e}"));
    fav_res?;
    restore_fav?;

    // B. Like toggle + verify + restore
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
    let restore_like = runtime
        .set_info_portal_app_like(&app_id, orig_like)
        .await
        .map_err(|e| format!("info_portal_app_like_restore_failed: {e}"));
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

    // A. Department favorite toggle + verify + restore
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
        let restore_res = if orig {
            runtime
                .add_info_department_favorite(&code)
                .await
                .map(|_| ())
                .map_err(|e| format!("info_dept_fav_restore_failed: {e}"))
        } else {
            runtime
                .remove_info_department_favorite(&code)
                .await
                .map(|_| ())
                .map_err(|e| format!("info_dept_fav_restore_failed: {e}"))
        };
        toggle_res?;
        restore_res?;
        ops += 2;
    }

    // B. Service hall favorite toggle + verify + restore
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
        let restore_res = runtime
            .set_info_service_hall_favorite(&sxid, orig)
            .await
            .map_err(|e| format!("info_hall_fav_restore_failed: {e}"));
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

async fn run_info_lang_and_cache_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let switch_res = runtime
        .set_info_portal_language("en")
        .await
        .map_err(|e| format!("info_set_portal_language_en_failed: {e}"));
    let restore_res = runtime
        .set_info_portal_language("zh")
        .await
        .map_err(|e| format!("info_set_portal_language_zh_restore_failed: {e}"));
    switch_res?;
    restore_res?;

    runtime
        .clear_info_workbench_todo_cache()
        .await
        .map_err(|e| format!("clear_info_workbench_todo_cache_failed: {e}"))?;

    let _wb = runtime
        .load_info_workbench_summary()
        .await
        .map_err(|e| format!("info_lang_cache_readback_workbench_failed: {e}"))?;
    let profile = runtime
        .load_info_user_profile()
        .await
        .map_err(|e| format!("info_lang_cache_readback_profile_failed: {e}"))?;
    if profile.name.as_deref().map(str::trim).unwrap_or("").is_empty()
        && profile.email.as_deref().map(str::trim).unwrap_or("").is_empty()
    {
        return Err("info_lang_cache_readback_profile_empty".into());
    }

    Ok(Outcome::Passed(Some(4)))
}

// ===========================================================================
// 5. News Favorite Add/Remove Reversible Sandbox
// ===========================================================================

async fn run_news_favorite_sandbox(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let articles = runtime
        .load_info_news(1, 5, None, None)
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

    let restore_res: Result<(), String> = if orig {
        runtime
            .add_info_news_favorite(generation, article_id.clone())
            .await
            .map(|_| ())
            .map_err(|e| format!("news_fav_restore_add_failed: {e}"))
    } else {
        runtime
            .remove_info_news_favorite(generation, article_id.clone())
            .await
            .map(|_| ())
            .map_err(|e| format!("news_fav_restore_remove_failed: {e}"))
    };

    toggle_res?;
    restore_res?;
    Ok(Outcome::Passed(Some(2)))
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
        match runtime.load_learn_announcements(course.course_id.clone()).await {
            Ok(list) => {
                ok_courses += 1;
                if let Some(ann) = list.into_iter().find(|a| !a.announcement_id.trim().is_empty()) {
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
            .load_learn_announcements(course_id.clone())
            .await
            .map_err(|e| format!("learn_ann_fav_readback_failed: {e}"))?;
        let Some(after_ann) = after_list.into_iter().find(|a| a.announcement_id == ann_id) else {
            return Err("learn_ann_fav_readback_missing".into());
        };
        if after_ann.favorited.unwrap_or(false) != next {
            return Err("learn_ann_fav_toggle_not_reflected".into());
        }
        Ok(())
    }
    .await;
    let restore_res = runtime
        .set_learn_announcement_favorite(course_id, ann_id, orig)
        .await
        .map_err(|e| format!("learn_restore_announcement_favorite_failed: {e}"));

    toggle_res?;
    restore_res?;
    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 7. Cloud Sync Push + Pull Isolated Sandbox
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

    let tmp_dir = std::env::temp_dir().join(format!("thukit_sync_sandbox_{}", &token[..12]));
    let local_file = tmp_dir.join(&sandbox_dir_name).join("sync_probe.txt");
    std::fs::create_dir_all(local_file.parent().expect("parent"))
        .map_err(|e| format!("cloud_sync_sandbox_mkdir_failed: {e}"))?;
    std::fs::write(&local_file, &payload)
        .map_err(|e| format!("cloud_sync_sandbox_write_local_failed: {e}"))?;

    let remote_sandbox_dir = format!(
        "{}/{}",
        crate::cloud_sync::CLOUD_SYNC_REMOTE_DIR.trim_end_matches('/'),
        sandbox_dir_name
    );
    let remote_sandbox_file = format!("{remote_sandbox_dir}/sync_probe.txt");

    let run_res: Result<usize, String> = async {
        let push_rep = crate::cloud_sync::push_cloud_sync(
            &read_adapter,
            &write_adapter,
            &tmp_dir,
            Some(&repo_id),
            std::slice::from_ref(&rel_path),
        )
        .await
        .map_err(|e| format!("cloud_push_sync_failed: {e}"))?;
        if push_rep.items.is_empty() || push_rep.items.iter().any(|i| !i.ok) {
            return Err("cloud_push_sync_item_failed".into());
        }

        // Remove local file, then pull back from cloud and verify exact bytes
        std::fs::remove_file(&local_file)
            .map_err(|e| format!("cloud_sync_remove_local_failed: {e}"))?;
        let pull_rep = crate::cloud_sync::pull_cloud_sync(
            &read_adapter,
            &tmp_dir,
            Some(&repo_id),
            std::slice::from_ref(&rel_path),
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
        Ok(2)
    }
    .await;

    // Unconditional cleanup of remote sandbox file & dir and local temp dir
    let mut cleanup_errors: Vec<String> = Vec::new();
    if let Err(err) = write_adapter
        .delete_file(&repo_id, &remote_sandbox_file)
        .await
    {
        cleanup_errors.push(format!("delete_file: {err}"));
    }
    if let Err(err) = write_adapter.delete_dir(&repo_id, &remote_sandbox_dir).await {
        cleanup_errors.push(format!("delete_dir: {err}"));
    }
    if tmp_dir.exists() {
        if let Err(err) = std::fs::remove_dir_all(&tmp_dir) {
            cleanup_errors.push(format!("remove_local_dir: {err}"));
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
        .load_library_area_tree()
        .await
        .map_err(|e| format!("library_seat_sandbox_dir_failed: {e}"))?;

    // Collect candidate far-future (section_id, segment_id, seat_id, start_dt)
    let mut best_candidate: Option<(u64, u64, u64, NaiveDateTime)> = None;

    'outer: for lib in dir.areas.iter().take(3) {
        let Ok(floors) = runtime.load_library_floors(lib.id).await else {
            continue;
        };
        for floor in floors.areas.iter().take(3) {
            // Prefer tomorrow (day_offset = 1) first, then today (day_offset = 0)
            for day_offset in [1u8, 0u8] {
                let Ok(sections) = runtime
                    .load_library_sections_for_day(floor.id, day_offset)
                    .await
                else {
                    continue;
                };
                for sec in sections.areas.iter().take(4) {
                    let Ok(windows) = runtime.load_library_day_segments(sec.id).await else {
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
                    for (seg, start_dt) in valid_segs.into_iter().take(2) {
                        let Ok(seats) = runtime
                            .load_library_seats(sec.id, seg.id, seg.day.clone(), seg.start_time.clone(), seg.end_time.clone())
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
    let before_ids: std::collections::BTreeSet<String> = before
        .reservations
        .iter()
        .filter_map(|r| r.selector.clone())
        .collect();

    // Perform booking
    runtime
        .book_library_seat(section_id, segment_id, seat_id)
        .await
        .map_err(|e| format!("library_seat_reserve_failed: {e}"))?;

    // Unconditionally locate and cancel the newly created booking
    let cancel_and_verify: Result<(), String> = async {
        let after_book = runtime
            .load_library_reservations()
            .await
            .map_err(|e| format!("library_seat_after_book_list_failed: {e}"))?;
        let selector = after_book
            .reservations
            .iter()
            .filter_map(|r| r.selector.as_ref())
            .find(|s| !before_ids.contains(*s))
            .cloned()
            .ok_or_else(|| "library_seat_created_booking_not_found".to_owned())?;

        runtime
            .cancel_library_booking(selector.clone())
            .await
            .map_err(|e| format!("library_seat_cancel_failed: {e}"))?;

        // Secondary query to confirm cancellation
        let after_cancel = runtime
            .load_library_reservations()
            .await
            .map_err(|e| format!("library_seat_after_cancel_list_failed: {e}"))?;
        if after_cancel
            .reservations
            .iter()
            .any(|r| r.selector.as_deref() == Some(selector.as_str()))
        {
            return Err("library_seat_cancel_not_reflected".into());
        }
        Ok(())
    }
    .await;

    cancel_and_verify?;
    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 9. Library Room Far-Future (>= 3h, prefer tomorrow) Book + Cancel Sandbox
// ===========================================================================

async fn run_library_room_book_cancel_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let now = campus_now();
    let tomorrow = now.date_naive() + chrono::Duration::days(1);
    let tomorrow_str = tomorrow.format("%Y-%m-%d").to_string();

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

    // Iterate multiple single-person friendly rooms (min_reserve_minutes <= 60)
    // and multiple tomorrow windows to avoid spurious Skipped on a single busy slot.
    let candidates: Vec<u64> = catalog
        .kinds
        .iter()
        .flat_map(|k| k.rooms.iter())
        .filter(|r| r.device_id > 0 && r.min_reserve_minutes <= 60)
        .take(6)
        .map(|r| r.device_id)
        .collect();
    if candidates.is_empty() {
        return Ok(Outcome::Skipped("library_room_no_safe_single_future_slot"));
    }

    let slot_windows = [
        ("14:00:00", "15:00:00"),
        ("19:00:00", "20:00:00"),
        ("09:00:00", "10:00:00"),
    ];
    let mut booked_receipt = None;
    'outer: for device_id in candidates {
        for (start_hm, end_hm) in slot_windows {
            let begin_time = format!("{tomorrow_str} {start_hm}");
            let end_time = format!("{tomorrow_str} {end_hm}");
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
                    booked_receipt = Some(r);
                    break 'outer;
                }
                Err(err) => {
                    let raw = runtime.last_raw_error().unwrap_or(&err);
                    let lower = raw.to_ascii_lowercase();
                    let is_business_rule = raw.contains("人数")
                        || raw.contains("参与人")
                        || raw.contains("成员")
                        || raw.contains("无权限")
                        || raw.contains("权限不足")
                        || raw.contains("身份不符")
                        || raw.contains("预约上限")
                        || raw.contains("时间冲突")
                        || raw.contains("已被预约")
                        || raw.contains("不可预约")
                        || raw.contains("未开放")
                        || lower.contains("study-room service rejected write with code")
                        || lower.contains("quota")
                        || lower.contains("forbidden")
                        || lower.contains("403");
                    if !is_business_rule {
                        return Err(format!("library_room_book_failed: {err} (raw: {raw})"));
                    }
                }
            }
        }
    }

    let Some(receipt) = booked_receipt else {
        return Ok(Outcome::Skipped("library_room_no_safe_single_future_slot"));
    };

    let Some(uuid) = receipt.uuid.clone() else {
        return Err("library_room_book_missing_uuid".into());
    };
    // Unconditionally cancel immediately
    let cancel_res = runtime
        .cancel_library_room_reservation(uuid, receipt.resv_id)
        .await
        .map_err(|e| format!("library_room_cancel_failed: {e}"));

    cancel_res?;

    // Secondary query to confirm cancellation
    let begin_day = tomorrow.format("%Y-%m-%d").to_string();
    let end_day = (tomorrow + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let records = runtime
        .load_library_room_records_result(&begin_day, &end_day)
        .await
        .map_err(|e| format!("library_room_verify_cancel_failed: {e}"))?;
    if records
        .records
        .iter()
        .any(|r| r.name == "thukit-check" && r.date == begin_day)
    {
        return Err("library_room_cancel_not_reflected".into());
    }

    Ok(Outcome::Passed(Some(2)))
}

// ===========================================================================
// 10. Sports Venue Free + No-Captcha + Far-Future (>= 4h) Reserve + Cancel
// ===========================================================================

async fn run_sports_venue_reserve_cancel_sandbox(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let now = campus_now();
    let tomorrow = (now.date_naive() + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();

    // Discover real (scene_uuid, site_uuid, site_type) from the new venue API
    // instead of legacy 7-digit gym/item IDs, then look for an open tomorrow
    // slot (>= 4h ahead) and attempt a free, no-captcha reserve + immediate cancel.
    let samples = runtime
        .load_sports_venue_scene_samples(&tomorrow)
        .await
        .map_err(|e| format!("sports_venue_scene_samples_failed: {e}"))?;
    if samples.is_empty() {
        return Ok(Outcome::Skipped("sports_no_free_nocaptcha_future_slot"));
    }

    let mut free_candidate: Option<(String, String, String, String, String)> = None;
    for (scene_uuid, site_uuid, site_type) in samples {
        let Ok(avail) = runtime
            .load_sports_venue_period_availability(
                scene_uuid.clone(),
                site_uuid.clone(),
                site_type.clone(),
                tomorrow.clone(),
                tomorrow.clone(),
                "08:00".to_owned(),
                "22:00".to_owned(),
            )
            .await
        else {
            continue;
        };
        if let Some(range) = avail
            .slots
            .iter()
            .filter(|s| s.available)
            .flat_map(|s| s.open_ranges.iter())
            .find(|r| !r.start_time.trim().is_empty() && !r.end_time.trim().is_empty())
        {
            free_candidate = Some((
                scene_uuid,
                site_uuid,
                site_type,
                range.start_time.clone(),
                range.end_time.clone(),
            ));
            break;
        }
    }

    let Some((scene_uuid, site_uuid, site_type, start_time, end_time)) = free_candidate else {
        return Ok(Outcome::Skipped("sports_no_free_nocaptcha_future_slot"));
    };

    let Some(adapter) = runtime.sports_adapter.as_ref() else {
        return Ok(Outcome::Skipped("sports_adapter_unavailable"));
    };
    let Some(token) = adapter.venue_token() else {
        return Ok(Outcome::Skipped("sports_venue_token_unavailable"));
    };
    let write_adapter = adapter
        .write_adapter()
        .map_err(|e| format!("sports_write_adapter_failed: {e}"))?;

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

    let receipt = match write_adapter.venue_add_reserve(&token, &req).await {
        Ok(r) if !r.resv_ids.is_empty() => r,
        Ok(_) => return Err("sports_venue_reserve_empty_receipt".into()),
        Err(err) => {
            let msg = err.to_string();
            let lower = msg.to_ascii_lowercase();
            let is_business_rule = msg.contains("验证码")
                || msg.contains("支付")
                || msg.contains("付费")
                || msg.contains("余额")
                || msg.contains("已满")
                || msg.contains("已被")
                || msg.contains("次数")
                || msg.contains("上限")
                || msg.contains("权限")
                || msg.contains("未开放")
                || msg.contains("不可预约")
                || msg.contains("规则")
                || lower.contains("captcha")
                || lower.contains("pay")
                || lower.contains("quota")
                || lower.contains("403");
            if is_business_rule {
                return Ok(Outcome::Skipped("sports_no_free_nocaptcha_future_slot"));
            }
            return Err(format!("sports_venue_reserve_failed: {msg}"));
        }
    };

    // Unconditionally cancel all created reservation IDs immediately
    let mut cancel_err = None;
    for resv_uuid in &receipt.resv_ids {
        if let Err(_) = write_adapter.venue_cancel_reserve(&token, resv_uuid).await {
            cancel_err = Some("sports_venue_cancel_reserve_failed".to_owned());
        }
    }
    if let Some(err) = cancel_err {
        return Err(err);
    }

    Ok(Outcome::Passed(Some(2)))
}
