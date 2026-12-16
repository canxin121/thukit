//! Expanded read-only live validation cases covering public campus adapters,
//! authenticated logistics reads, full INFO portal read-only surfaces,
//! academic/finance extensions, and core business gap-fillers.
//!
//! Included as a sibling submodule of `cli_validation.rs`.

use super::{CampusRuntime, CheckSpec, Outcome, validation_scope};
use chrono::{Datelike, FixedOffset, Utc};
use uuid::Uuid;

pub const EXPANDED_READ_CHECKS: &[CheckSpec] = &[
    // -----------------------------------------------------------------------
    // 1. Public Campus Read-Only Expansions (no campus login required)
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "phonebook_unit_details",
        service: "campus",
        label: "校内电话黄页下级单位与按单位查询（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "ecollection_meta_and_detail",
        service: "library",
        label: "电子资源期刊查询/数据库分类学科工具与详情计数（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "hall_calendar_and_detail",
        service: "hall",
        label: "新清华学堂演出月历/排期与详情（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "career_today_and_job_detail",
        service: "career",
        label: "就业中心当日宣讲/招聘分类与职位详情（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "library_traffic_details",
        service: "library",
        label: "图书馆在馆人数快照与分馆座位总览（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "campus_bus_snapshots",
        service: "campus",
        label: "校园班车在线回退快照与内置时刻表（公开只读）",
        dependencies: &[],
    },
    // -----------------------------------------------------------------------
    // 2. Logistics Authenticated Reads (optional independent credentials)
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "logistics_authenticated_reads",
        service: "campus",
        label: "后勤综合服务登录与餐饮/招待所/报修只读全集",
        dependencies: &[],
    },
    // -----------------------------------------------------------------------
    // 3. INFO Portal Full Read-Only Expansions
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "info_workbench_extended",
        service: "info",
        label: "INFO 工作台应用/更多待办/已办/收藏部门与消息详情",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_events_extended",
        service: "info",
        label: "INFO 校园活动搜索/详情/当日/收藏/订阅/摘要/点赞态与 ICS",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_portal_apps_extended",
        service: "info",
        label: "INFO 门户应用筛选/搜索/推荐/收藏/点赞/菜单与全站联搜",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_news_extended",
        service: "info",
        label: "INFO 学生频道/新闻部门/子分类/轮播/近期新闻与摘要",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_service_hall_extended",
        service: "info",
        label: "INFO 服务大厅初始化/常用/收藏/搜索/详情与部门页全量只读",
        dependencies: &["info_session"],
    },
    // -----------------------------------------------------------------------
    // 4. Academic / Finance Read-Only Expansions
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "academic_graduate_english_transcript",
        service: "registrar",
        label: "研究生英文成绩单（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_student_photos",
        service: "registrar",
        label: "学生证件照与校园卡照片字节读取（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_training_and_graduation",
        service: "program",
        label: "专业培养方案/论文评审答辩与毕业预申请离校状态（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_self_print_pdf",
        service: "registrar",
        label: "自助打印已完成成绩单 PDF 下载（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "finance_graduate_income_summary",
        service: "finance",
        label: "研究生银行资助/收入汇总（认证只读）",
        dependencies: &["info_session"],
    },
    // -----------------------------------------------------------------------
    // 5. Core Business Gap-Fillers
    // -----------------------------------------------------------------------
    CheckSpec {
        id: "registrar_semester_schedule",
        service: "registrar",
        label: "完整学期课表（认证只读）",
        dependencies: &["registrar_session"],
    },
    CheckSpec {
        id: "registrar_exam_course",
        service: "registrar",
        label: "教务单门课程考试安排查询（认证只读）",
        dependencies: &["registrar_exams"],
    },
    CheckSpec {
        id: "library_floors_and_sections",
        service: "library",
        label: "图书馆楼层与当日分区目录（认证只读）",
        dependencies: &["library_area_tree"],
    },
    CheckSpec {
        id: "thos_search_services",
        service: "info",
        label: "THOS 办事大厅条件检索服务（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "course_selection_wish_list",
        service: "registrar",
        label: "选课系统志愿列表（认证只读）",
        dependencies: &["identity_session"],
    },
    CheckSpec {
        id: "sports_venue_period_availability",
        service: "sports",
        label: "新版体育场馆时段可用性查询（认证只读）",
        dependencies: &["sports_resources"],
    },
    CheckSpec {
        id: "cloud_sync_diff",
        service: "cloud",
        label: "清华云盘本地临时目录同步差异检测（认证只读）",
        dependencies: &["cloud_libraries"],
    },
    CheckSpec {
        id: "learn_homework_grades",
        service: "learn",
        label: "网络学堂作业成绩汇总报告（认证只读）",
        dependencies: &["learn_courses"],
    },
    CheckSpec {
        id: "info_workbench_previews",
        service: "info",
        label: "INFO 工作台收藏/订阅新闻与活动预览（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_search_facets",
        service: "info",
        label: "INFO 全站搜索总数与多维分面统计（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_student_news_extras",
        service: "info",
        label: "INFO 学生主页栏目/右侧栏/今日办公通知/媒体（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_events_wave2",
        service: "info",
        label: "INFO 活动月历平铺/订阅条件/热词/媒体与附件（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_portal_apps_wave2",
        service: "info",
        label: "INFO 门户登录态/应用总数/分类常用应用/在线办理跳转（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_xjg_and_meeting_rooms",
        service: "info",
        label: "INFO 新机关部门服务/会议室列表/官方校历（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "academic_graduate_personal_plan",
        service: "program",
        label: "研究生个人培养计划（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_department_wave2",
        service: "info",
        label: "INFO 部门页模板/栏目文章/部门新闻与应用分页（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_news_wave3",
        service: "info",
        label: "INFO 新闻子分类/置顶焦点状态与订阅联动（认证只读）",
        dependencies: &["info_session"],
    },
    CheckSpec {
        id: "info_portal_wave3",
        service: "info",
        label: "INFO 应用详情/服务大厅筛选部门与筛选联搜计数（认证只读）",
        dependencies: &["info_session"],
    },
];

pub(super) async fn run_expanded_read_case(
    runtime: &mut CampusRuntime,
    id: &str,
) -> Option<Result<Outcome, String>> {
    let out = match id {
        "phonebook_unit_details" => Some(run_phonebook_unit_details(runtime).await),
        "ecollection_meta_and_detail" => Some(run_ecollection_meta_and_detail(runtime).await),
        "hall_calendar_and_detail" => Some(run_hall_calendar_and_detail(runtime).await),
        "career_today_and_job_detail" => Some(run_career_today_and_job_detail(runtime).await),
        "library_traffic_details" => Some(run_library_traffic_details(runtime).await),
        "campus_bus_snapshots" => Some(run_campus_bus_snapshots(runtime).await),
        "logistics_authenticated_reads" => Some(run_logistics_authenticated_reads(runtime).await),
        "info_workbench_extended" => Some(run_info_workbench_extended(runtime).await),
        "info_events_extended" => Some(run_info_events_extended(runtime).await),
        "info_portal_apps_extended" => Some(run_info_portal_apps_extended(runtime).await),
        "info_news_extended" => Some(run_info_news_extended(runtime).await),
        "info_service_hall_extended" => Some(run_info_service_hall_extended(runtime).await),
        "academic_graduate_english_transcript" => {
            Some(run_academic_graduate_english_transcript(runtime).await)
        }
        "academic_student_photos" => Some(run_academic_student_photos(runtime).await),
        "academic_training_and_graduation" => {
            Some(run_academic_training_and_graduation(runtime).await)
        }
        "academic_self_print_pdf" => Some(run_academic_self_print_pdf(runtime).await),
        "finance_graduate_income_summary" => {
            Some(run_finance_graduate_income_summary(runtime).await)
        }
        "registrar_semester_schedule" => Some(run_registrar_semester_schedule(runtime).await),
        "registrar_exam_course" => Some(run_registrar_exam_course(runtime).await),
        "library_floors_and_sections" => Some(run_library_floors_and_sections(runtime).await),
        "thos_search_services" => Some(run_thos_search_services(runtime).await),
        "course_selection_wish_list" => Some(run_course_selection_wish_list(runtime).await),
        "sports_venue_period_availability" => {
            Some(run_sports_venue_period_availability(runtime).await)
        }
        "cloud_sync_diff" => Some(run_cloud_sync_diff(runtime).await),
        "learn_homework_grades" => Some(run_learn_homework_grades(runtime).await),
        "info_workbench_previews" => Some(run_info_workbench_previews(runtime).await),
        "info_search_facets" => Some(run_info_search_facets(runtime).await),
        "info_student_news_extras" => Some(run_info_student_news_extras(runtime).await),
        "info_events_wave2" => Some(run_info_events_wave2(runtime).await),
        "info_portal_apps_wave2" => Some(run_info_portal_apps_wave2(runtime).await),
        "info_xjg_and_meeting_rooms" => Some(run_info_xjg_and_meeting_rooms(runtime).await),
        "academic_graduate_personal_plan" => Some(run_academic_graduate_personal_plan(runtime).await),
        "info_department_wave2" => Some(run_info_department_wave2(runtime).await),
        "info_news_wave3" => Some(run_info_news_wave3(runtime).await),
        "info_portal_wave3" => Some(run_info_portal_wave3(runtime).await),
        _ => None,
    };
    out
}

fn campus_now() -> chrono::DateTime<FixedOffset> {
    let tz = FixedOffset::east_opt(8 * 3600).expect("UTC+8");
    Utc::now().with_timezone(&tz)
}

// ===========================================================================
// 1. Public Campus Read-Only Expansions
// ===========================================================================

async fn run_phonebook_unit_details(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let units = runtime
        .phonebook_top_units()
        .await
        .map_err(|e| format!("phonebook_top_units_failed: {e}"))?;
    let Some(first) = units.first() else {
        return Ok(Outcome::Skipped("phonebook_no_top_units"));
    };
    let subs = runtime
        .phonebook_sub_units(&first.name)
        .await
        .map_err(|e| format!("phonebook_sub_units_failed: {e}"))?;
    let sub_name = subs.first().map(|s| s.name.as_str());
    let entries = runtime
        .phonebook_entries_by_unit(&first.name, sub_name, None)
        .await
        .map_err(|e| format!("phonebook_list_by_unit_failed: {e}"))?;
    Ok(Outcome::Passed(Some(subs.len() + entries.len())))
}

async fn run_ecollection_meta_and_detail(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let j_query = crate::ecollection_read::EcollectionJournalQuery {
        keyword: Some("computer".to_owned()),
        subject_id: None,
        letter: None,
        page_num: 1,
        page_size: 5,
    };
    let journals = runtime
        .ecollection_list_journals(&j_query)
        .await
        .map_err(|e| format!("ecollection_list_journals_failed: {e}"))?;
    let types = runtime
        .ecollection_database_types()
        .await
        .map_err(|e| format!("ecollection_database_types_failed: {e}"))?;
    let subjects = runtime
        .ecollection_database_subjects()
        .await
        .map_err(|e| format!("ecollection_database_subjects_failed: {e}"))?;
    let tools = runtime
        .ecollection_database_tools()
        .await
        .map_err(|e| format!("ecollection_database_tools_failed: {e}"))?;
    let db_query = crate::ecollection_read::EcollectionDatabaseQuery {
        letter: None,
        keyword: None,
        subject_id: None,
        database_type_id: None,
        page_num: 1,
        page_size: 5,
    };
    let dbs = runtime
        .ecollection_select_databases(&db_query)
        .await
        .map_err(|e| format!("ecollection_select_databases_failed: {e}"))?;
    let mut detail_checked = 0usize;
    if let Some(first) = dbs.items.iter().find(|d| !d.mmsid.trim().is_empty()) {
        let _detail = runtime
            .ecollection_database_detail(&first.mmsid)
            .await
            .map_err(|e| format!("ecollection_database_detail_failed: {e}"))?;
        let _count = runtime
            .ecollection_database_count(&first.mmsid)
            .await
            .map_err(|e| format!("ecollection_database_count_failed: {e}"))?;
        detail_checked = 2;
    }
    if journals.items.is_empty() {
        return Err("ecollection_list_journals_empty".into());
    }
    if types.is_empty() {
        return Err("ecollection_database_types_empty".into());
    }
    if subjects.is_empty() {
        return Err("ecollection_database_subjects_empty".into());
    }
    if tools.is_empty() {
        return Err("ecollection_database_tools_empty".into());
    }
    if dbs.items.is_empty() || detail_checked < 2 {
        return Err("ecollection_database_detail_unchecked".into());
    }
    Ok(Outcome::Passed(Some(
        journals.items.len() + types.len() + subjects.len() + tools.len() + detail_checked,
    )))
}

async fn run_hall_calendar_and_detail(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let now = campus_now();
    let ym = format!("{:04}-{:02}", now.year(), now.month());
    let adapter = crate::hall_read::HallAdapter::new(runtime.identity.transport().clone());
    let cal = adapter
        .list_calendar_events(&ym)
        .await
        .map_err(|e| format!("hall_calendar_failed: {e}"))?;
    let page = adapter
        .list_events_page(1)
        .await
        .map_err(|e| format!("hall_schedule_failed: {e}"))?;
    let mut detail_ok = 0usize;
    let candidate_id = page
        .events
        .first()
        .map(|e| e.id)
        .or_else(|| cal.first().map(|e| e.id));
    if let Some(event_id) = candidate_id {
        let _detail = runtime
            .load_hall_event_detail(event_id.to_string())
            .await
            .map_err(|e| format!("hall_event_detail_failed: {e}"))?;
        detail_ok = 1;
    }
    if page.events.is_empty() {
        return Err("hall_schedule_page_empty".into());
    }
    if detail_ok == 0 {
        return Err("hall_event_detail_unchecked".into());
    }
    Ok(Outcome::Passed(Some(
        cal.len() + page.events.len() + detail_ok,
    )))
}

async fn run_career_today_and_job_detail(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let now = campus_now();
    let today = now.format("%Y%m%d").to_string();
    let adapter = crate::career_read::CareerAdapter::new(runtime.identity.transport().clone());
    let today_fairs = adapter
        .list_talks_by_date(&today)
        .await
        .map_err(|e| format!("career_today_fairs_failed: {e}"))?;
    let tabs = adapter
        .fetch_job_post_tabs()
        .await
        .map_err(|e| format!("career_job_post_tabs_failed: {e}"))?;
    let jobs = adapter
        .list_jobs(1)
        .await
        .map_err(|e| format!("career_list_jobs_failed: {e}"))?;
    let mut detail_ok = 0usize;
    if let Some(first) = jobs.iter().find(|j| !j.id.trim().is_empty()) {
        let _detail = adapter
            .fetch_job_post_detail(&first.id)
            .await
            .map_err(|e| format!("career_job_post_detail_failed: {e}"))?;
        detail_ok = 1;
    }
    if tabs.is_empty() {
        return Err("career_job_post_tabs_empty".into());
    }
    if jobs.is_empty() || detail_ok == 0 {
        return Err("career_jobs_or_detail_empty".into());
    }
    Ok(Outcome::Passed(Some(
        today_fairs.len() + tabs.len() + jobs.len() + detail_ok,
    )))
}

async fn run_library_traffic_details(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter =
        crate::library_traffic_read::LibraryTrafficAdapter::new(runtime.identity.transport().clone());
    let inside = adapter
        .fetch_in_library_count()
        .await
        .map_err(|e| format!("library_traffic_inside_count_failed: {e}"))?;
    let snap = adapter
        .fetch_occupancy_snapshot()
        .await
        .map_err(|e| format!("library_traffic_snapshot_failed: {e}"))?;
    let seats = adapter
        .fetch_building_seats()
        .await
        .map_err(|e| format!("library_traffic_seat_overview_failed: {e}"))?;
    if snap.buildings.is_empty() {
        return Err("library_traffic_snapshot_empty".into());
    }
    if seats.is_empty() {
        return Err("library_traffic_seat_overview_empty".into());
    }
    Ok(Outcome::Passed(Some(
        snap.buildings.len() + seats.len() + usize::from(inside > 0 || !snap.buildings.is_empty()),
    )))
}

async fn run_campus_bus_snapshots(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::campus_bus_read::CampusBusAdapter::with_transport(
        crate::campus_bus_read::OFFICIAL_CAMPUS_BUS_URL,
        crate::campus_bus_read::OFFICIAL_SURROUNDING_TRANSIT_URL,
        runtime.identity.transport().clone(),
    )
    .map_err(|e| format!("campus_bus_adapter_init_failed: {e}"))?;
    let live_or_fb = adapter.fetch_live_or_fallback().await;
    if live_or_fb.is_fallback {
        return Err("campus_bus_live_fallback".into());
    }
    if live_or_fb.routes.is_empty() {
        return Err("campus_bus_live_routes_empty".into());
    }
    let builtin = crate::campus_bus_read::builtin_campus_bus_snapshot();
    if builtin.routes.is_empty() {
        return Err("campus_bus_builtin_empty".into());
    }
    Ok(Outcome::Passed(Some(live_or_fb.routes.len())))
}

// ===========================================================================
// 2. Logistics Authenticated Reads (optional independent credentials)
// ===========================================================================

async fn run_logistics_authenticated_reads(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let token = if let Ok(tok) = std::env::var("THUKIT_LOGISTICS_TOKEN") {
        let trimmed = tok.trim().to_owned();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    } else if let (Ok(phone), Ok(password)) = (
        std::env::var("THUKIT_LOGISTICS_PHONE"),
        std::env::var("THUKIT_LOGISTICS_PASSWORD"),
    ) {
        if phone.trim().is_empty() || password.is_empty() {
            None
        } else {
            let session = runtime
                .logistics_login(phone.trim(), &password)
                .await
                .map_err(|e| format!("logistics_login_failed: {e}"))?;
            Some(session.token)
        }
    } else {
        None
    };

    let Some(token) = token else {
        return Ok(Outcome::Skipped("logistics_credentials_unavailable"));
    };

    let restaurants = runtime
        .logistics_restaurants(&token)
        .await
        .map_err(|e| format!("logistics_restaurants_failed: {e}"))?;
    let rules = runtime
        .logistics_dining_rules(&token)
        .await
        .map_err(|e| format!("logistics_dining_rules_failed: {e}"))?;
    let _order_num = runtime
        .logistics_dining_order_num(&token)
        .await
        .map_err(|e| format!("logistics_dining_order_num_failed: {e}"))?;
    let dining_orders = runtime
        .logistics_dining_orders(&token)
        .await
        .map_err(|e| format!("logistics_dining_orders_failed: {e}"))?;
    let hotels = runtime
        .logistics_hotels(&token)
        .await
        .map_err(|e| format!("logistics_hotels_failed: {e}"))?;
    let hotel_orders = runtime
        .logistics_hotel_orders(&token)
        .await
        .map_err(|e| format!("logistics_hotel_orders_failed: {e}"))?;
    let repairs = runtime
        .logistics_repairs(&token, Some(1), Some(10))
        .await
        .map_err(|e| format!("logistics_repairs_failed: {e}"))?;
    let repair_orders = runtime
        .logistics_repair_orders(&token)
        .await
        .map_err(|e| format!("logistics_repair_orders_failed: {e}"))?;
    let mut detail_ok = 0usize;
    if let Some(first) = repairs.items.first() {
        if !first.id.trim().is_empty() {
            let _detail = runtime
                .logistics_repair_detail(&token, &first.id)
                .await
                .map_err(|e| format!("logistics_repair_detail_failed: {e}"))?;
            detail_ok = 1;
        }
    }
    Ok(Outcome::Passed(Some(
        restaurants.len()
            + rules.len()
            + dining_orders.len()
            + hotels.len()
            + hotel_orders.len()
            + repairs.items.len()
            + repair_orders.len()
            + detail_ok,
    )))
}

// ===========================================================================
// 3. INFO Portal Full Read-Only Expansions
// ===========================================================================

fn is_disallowed_auth_or_network_error(combined_raw: &str, combined_lower: &str) -> bool {
    combined_lower.contains("http status 401")
        || combined_lower.contains("status 401")
        || combined_lower.contains("401 unauthorized")
        || combined_lower.contains("unauthorized")
        || combined_lower.contains("session expired")
        || combined_lower.contains("session_expired")
        || combined_lower.contains("timed out")
        || combined_lower.contains("timeout")
        || combined_lower.contains("error sending request")
        || combined_lower.contains("connection refused")
        || combined_lower.contains("dns error")
        || combined_raw.contains("会话失效")
        || combined_raw.contains("会话过期")
        || combined_raw.contains("会话超时")
        || combined_raw.contains("会话尚未建立")
        || combined_raw.contains("请先登录")
        || combined_raw.contains("请重新登录")
        || combined_raw.contains("未登录")
        || combined_raw.contains("超时")
}

fn is_expected_info_business_restriction(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    if is_disallowed_auth_or_network_error(err, &lower) {
        return false;
    }
    err.contains("无权限")
        || err.contains("没有权限")
        || err.contains("权限不足")
        || err.contains("非教职工")
        || err.contains("仅限教职工")
        || err.contains("非毕业")
        || err.contains("您访问的栏目不存在")
        || err.contains("栏目不存在")
        || lower.contains("http status 403")
        || lower.contains("status 403")
        || lower.contains("forbidden")
}

/// Checks both the surfaced error and `runtime.last_raw_error()` for known student-account
/// restrictions on INFO `/teacher/` and staff-only endpoints (explicit permission denial,
/// `{"result":"error","msg":"出错了！"}`, or empty-shell responses).
/// Strictly never tolerates 401 / session expiry / login prompts / network timeouts.
fn is_expected_info_teacher_restriction(err: &str, raw: Option<&str>) -> bool {
    let raw_str = raw.unwrap_or("");
    let combined = format!("{err} {raw_str}");
    let lower = combined.to_ascii_lowercase();
    if is_disallowed_auth_or_network_error(&combined, &lower) {
        return false;
    }
    if is_expected_info_business_restriction(err) || is_expected_info_business_restriction(raw_str)
    {
        return true;
    }
    let has_teacher_server_error = combined.contains("出错了！")
        || combined.contains("出错了")
        || lower.contains(r#"server returned result="error""#)
        || (lower.contains(r#""result":"error""#) && lower.contains("teacher/"));
    let has_empty_shell = lower.contains("empty body")
        || lower.contains("empty response")
        || lower.contains("empty payload")
        || lower.contains("unexpected html")
        || lower.contains("expected json")
        || lower.contains("<!doctype html")
        || lower.contains("<html")
        || combined.contains("空壳");
    has_teacher_server_error || has_empty_shell
}

fn is_html_document_bytes(bytes: &[u8]) -> bool {
    let prefix_len = bytes.len().min(256);
    let prefix = String::from_utf8_lossy(&bytes[..prefix_len]);
    let trimmed = prefix.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("<!doctype html") || lower.starts_with("<html")
}

async fn run_info_workbench_extended(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let (fav_apps, common_apps) = runtime
        .load_info_workbench_apps()
        .await
        .map_err(|e| format!("info_workbench_apps_failed: {e}"))?;
    let todos_more = runtime
        .load_info_workbench_todos_more()
        .await
        .map_err(|e| format!("info_workbench_todos_more_failed: {e}"))?;
    let todos_done = runtime
        .load_info_workbench_todos_done(1)
        .await
        .map_err(|e| format!("info_workbench_todos_done_failed: {e}"))?;
    let fav_depts = runtime
        .load_info_workbench_favorite_departments()
        .await
        .map_err(|e| format!("info_workbench_favorite_departments_failed: {e}"))?;
    let mut msg_detail_ok = 0usize;
    let msgs = runtime
        .load_info_portal_messages(false, 1)
        .await
        .map_err(|e| format!("info_portal_messages_failed: {e}"))?;
    for (idx, app) in fav_apps.iter().chain(common_apps.iter()).enumerate() {
        if app.name.trim().is_empty() {
            return Err(format!("info_workbench_app_{idx}_missing_name"));
        }
    }
    if let Some(first) = msgs.items.iter().find(|m| !m.id.trim().is_empty()) {
        let detail = runtime
            .load_info_portal_message_detail(&first.id)
            .await
            .map_err(|e| format!("info_portal_message_detail_failed: {e}"))?;
        if detail.id.trim().is_empty() || detail.title.trim().is_empty() {
            return Err("info_portal_message_detail_incomplete".into());
        }
        msg_detail_ok = 1;
    }
    if fav_apps.is_empty() && common_apps.is_empty() {
        return Err("info_workbench_apps_empty".into());
    }
    Ok(Outcome::Passed(Some(
        fav_apps.len()
            + common_apps.len()
            + todos_more.len()
            + todos_done.items.len()
            + fav_depts.len()
            + msg_detail_ok,
    )))
}

async fn run_info_events_extended(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let now = campus_now();
    let today = now.format("%Y-%m-%d").to_string();
    let month = now.format("%Y-%m").to_string();

    // /b/hdrc/search/info/hdrc_fg/teacher/getHdrcSearchPageList may return server-side
    // business error ("出错了！") on student accounts; tolerate and still verify all other event APIs.
    let searched = match runtime.search_info_events("清华", "all", 1).await {
        Ok(p) => Some(p),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => None,
        Err(e) => return Err(format!("info_events_search_failed: {e}")),
    };
    let day_events = runtime
        .load_info_events_day(&today)
        .await
        .map_err(|e| format!("info_events_day_failed: {e}"))?;
    let fav_events = runtime
        .load_info_favorite_events(false, 1)
        .await
        .map_err(|e| format!("info_favorite_events_failed: {e}"))?;
    let fav_day = runtime
        .load_info_favorite_events_by_day(&today)
        .await
        .map_err(|e| format!("info_favorite_events_by_day_failed: {e}"))?;
    let fav_month = runtime
        .load_info_favorite_events_by_month(&month)
        .await
        .map_err(|e| format!("info_favorite_events_by_month_failed: {e}"))?;
    let sub_events = runtime
        .load_info_subscribed_events(false, 1)
        .await
        .map_err(|e| format!("info_subscribed_events_failed: {e}"))?;
    let sub_rules = runtime
        .load_info_event_subscription_rules()
        .await
        .map_err(|e| format!("info_event_subscription_rules_failed: {e}"))?;

    let sample_event = searched
        .as_ref()
        .into_iter()
        .flat_map(|p| p.groups.iter())
        .flat_map(|g| g.events.iter())
        .find(|e| !e.id.trim().is_empty())
        .or_else(|| day_events.iter().find(|e| !e.id.trim().is_empty()));

    let mut sample_checks = 0usize;
    if let Some(ev) = sample_event {
        let _detail = runtime
            .load_info_event_detail(&ev.id)
            .await
            .map_err(|e| format!("info_event_detail_failed: {e}"))?;
        let _summaries = runtime
            .load_info_event_summaries(&[ev.id.clone()])
            .await
            .map_err(|e| format!("info_event_summaries_failed: {e}"))?;
        let _is_like = runtime
            .check_info_event_is_like(&ev.id)
            .await
            .map_err(|e| format!("info_event_is_like_failed: {e}"))?;
        let ics = runtime.export_info_event_ics(ev);
        if !ics.contains("BEGIN:VCALENDAR") {
            return Err("export_info_event_ics_invalid".into());
        }
        sample_checks = 4;
    }

    Ok(Outcome::Passed(Some(
        searched.as_ref().map_or(0, |p| p.groups.len())
            + day_events.len()
            + fav_events.groups.len()
            + fav_day.len()
            + fav_month.len()
            + sub_events.groups.len()
            + sub_rules.len()
            + sample_checks,
    )))
}

async fn run_info_portal_apps_extended(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let filters = runtime
        .load_info_portal_app_filters()
        .await
        .map_err(|e| format!("info_portal_app_filters_failed: {e}"))?;
    // /b/yyfw/vyyfwxx/info/portal_fg/teacher/getSearchYyfw may return server-side
    // business error ("出错了！") on student accounts; only tolerate known business restrictions.
    let searched = match runtime.search_info_portal_apps("选课", 1).await {
        Ok(items) => items,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
        {
            Vec::new()
        }
        Err(e) => return Err(format!("info_portal_apps_search_failed: {e}")),
    };
    let suggestions_count = match runtime.load_info_search_suggestions(Some("选课")).await {
        Ok(v) => v.frequent_apps.len(),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
        {
            0
        }
        Err(e) => return Err(format!("info_search_suggestions_failed: {e}")),
    };
    let page_apps = runtime
        .load_info_portal_apps(None, None, None, 1, 20)
        .await
        .map_err(|e| format!("info_portal_apps_failed: {e}"))?;
    let suggested = runtime
        .load_info_portal_suggested_apps()
        .await
        .map_err(|e| format!("info_portal_suggested_apps_failed: {e}"))?;
    let fav_ids = runtime
        .load_info_portal_self_favorite_app_ids()
        .await
        .map_err(|e| format!("info_portal_self_favorite_app_ids_failed: {e}"))?;
    let history_count = match runtime.load_info_portal_search_history().await {
        Ok(v) => v.entries.len(),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
        {
            0
        }
        Err(e) => return Err(format!("info_portal_search_history_failed: {e}")),
    };
    let liked = match runtime.load_info_self_liked_apps().await {
        Ok(v) => v,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
        {
            Vec::new()
        }
        Err(e) => return Err(format!("info_self_liked_apps_failed: {e}")),
    };
    let fav_grouped = match runtime.load_info_favorite_apps_grouped().await {
        Ok(v) => v,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
        {
            Vec::new()
        }
        Err(e) => return Err(format!("info_favorite_apps_grouped_failed: {e}")),
    };
    let menu_list = match runtime.load_info_portal_app_menu_list().await {
        Ok(v) => Some(v),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
        {
            None
        }
        Err(e) => return Err(format!("info_portal_app_menu_list_failed: {e}")),
    };
    // /b/search/personal/getYyfw and /b/search/personal/getFavoriteDw may also return
    // server-side business error ("出错了！") on student accounts; tolerate and verify the rest.
    let personal_apps = match runtime.search_info_personal_apps("选课").await {
        Ok(v) => v,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
        {
            Vec::new()
        }
        Err(e) => return Err(format!("info_personal_apps_search_failed: {e}")),
    };
    let personal_depts = match runtime.search_info_personal_favorite_departments("教").await {
        Ok(v) => v,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
        {
            Vec::new()
        }
        Err(e) => return Err(format!("info_personal_favorite_departments_failed: {e}")),
    };
    let unified = runtime
        .search_info_unified("清华", 1, 10)
        .await
        .map_err(|e| format!("info_unified_search_failed: {e}"))?;

    let mut extra_checks = 0usize;
    if let Some(app) = page_apps
        .iter()
        .chain(searched.iter())
        .find(|a| !a.yyfw_id.trim().is_empty())
    {
        // /b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwjs may be restricted on student accounts.
        match runtime.load_info_portal_app_description(&app.yyfw_id).await {
            Ok(_) => extra_checks += 1,
            Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {}
            Err(e) => return Err(format!("info_portal_app_description_failed: {e}")),
        }
    }
    if let Some(dept) = filters.departments.iter().find(|d| !d.code.trim().is_empty()) {
        let _hot = runtime
            .load_info_dept_hot_apps(&dept.code)
            .await
            .map_err(|e| format!("info_dept_hot_apps_failed: {e}"))?;
        extra_checks += 1;
    }
    if let Some(cat) = filters.categories.iter().find(|c| !c.code.trim().is_empty()) {
        let _subs = runtime
            .load_info_portal_app_subcategories(&cat.code)
            .await
            .map_err(|e| format!("info_portal_app_subcategories_failed: {e}"))?;
        let _depts = runtime
            .load_info_portal_app_departments_by_category(&cat.code)
            .await
            .map_err(|e| format!("info_portal_app_departments_by_category_failed: {e}"))?;
        extra_checks += 2;
    }

    if filters.categories.is_empty() {
        return Err("info_portal_app_categories_empty".into());
    }
    if filters.departments.is_empty() {
        return Err("info_portal_app_departments_empty".into());
    }
    if page_apps.is_empty() {
        return Err("info_portal_apps_page_empty".into());
    }
    if unified.items.is_empty() {
        return Err("info_unified_search_items_empty".into());
    }
    Ok(Outcome::Passed(Some(
        searched.len()
            + suggestions_count
            + page_apps.len()
            + suggested.len()
            + fav_ids.len()
            + history_count
            + liked.len()
            + fav_grouped.len()
            + menu_list.as_ref().map_or(0, Vec::len)
            + personal_apps.len()
            + personal_depts.len()
            + unified.items.len()
            + extra_checks,
    )))
}

async fn run_info_news_extended(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let channels = runtime
        .load_student_news_channels()
        .await
        .map_err(|e| format!("student_news_channels_failed: {e}"))?;
    let lmid = channels
        .iter()
        .find(|c| !c.id.trim().is_empty())
        .map(|c| c.id.as_str())
        .unwrap_or("1");
    let depts = runtime
        .load_info_news_departments(lmid)
        .await
        .map_err(|e| format!("info_news_departments_failed: {e}"))?;
    let subcats = runtime
        .load_info_news_subcategories(lmid)
        .await
        .map_err(|e| format!("info_news_subcategories_failed: {e}"))?;
    let banner = runtime
        .load_info_news_banner(None)
        .await
        .map_err(|e| format!("info_news_banner_failed: {e}"))?;
    // /b/xnzx/search/info/xxfb_fg/teacher/getRecentlyInfo/more may return server-side
    // business error ("出错了！") on student accounts; fall back to home news for summary IDs.
    let recent_items = match runtime.load_info_recent_news("xs", 1, 10).await {
        Ok(p) => p.items,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => Vec::new(),
        Err(e) => return Err(format!("info_recent_news_failed: {e}")),
    };
    let mut owned_ids: Vec<String> = recent_items
        .iter()
        .filter(|n| !n.id.trim().is_empty())
        .take(3)
        .map(|n| n.id.clone())
        .collect();
    if owned_ids.is_empty() {
        let home = runtime
            .load_info_home_news(lmid)
            .await
            .map_err(|e| format!("info_home_news_failed: {e}"))?;
        owned_ids = home
            .into_iter()
            .filter(|n| !n.id.trim().is_empty())
            .take(3)
            .map(|n| n.id)
            .collect();
    }
    let search_page = runtime
        .search_info_news(1, "清华".to_owned(), None, false)
        .await
        .map_err(|e| format!("info_news_search_failed: {e}"))?;
    if search_page.items.is_empty() {
        return Err("info_news_search_empty".into());
    }
    for (idx, item) in search_page.items.iter().take(5).enumerate() {
        if item.id.trim().is_empty() || item.title.trim().is_empty() {
            return Err(format!("info_news_search_item_{idx}_incomplete"));
        }
    }
    for item in search_page.items.iter().take(3) {
        if !item.id.trim().is_empty() && !owned_ids.contains(&item.id) {
            owned_ids.push(item.id.clone());
        }
    }

    let mut summary_count = 0usize;
    let mut extra_verified = search_page.items.len();
    if !owned_ids.is_empty() {
        let sample_refs: Vec<&str> = owned_ids.iter().take(3).map(String::as_str).collect();
        let summaries = runtime
            .load_info_news_summaries(&sample_refs)
            .await
            .map_err(|e| format!("info_news_summaries_failed: {e}"))?;
        summary_count = summaries.len();

        let first_id = owned_ids[0].clone();
        let detail = runtime
            .load_info_news_detail_result(first_id.clone())
            .await
            .map_err(|e| format!("info_news_detail_result_failed: {e}"))?;
        if detail.id.trim().is_empty() || detail.title.trim().is_empty() {
            return Err("info_news_detail_result_incomplete".into());
        }
        extra_verified += 1;

        match runtime.load_info_news_ai_translate(&first_id).await {
            Ok(tr) => {
                if tr.xxid.trim().is_empty()
                    || (tr.title.trim().is_empty() && tr.content_text.trim().is_empty())
                {
                    return Err("info_news_ai_translate_empty".into());
                }
                extra_verified += 1;
            }
            Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {}
            Err(e) => return Err(format!("info_news_ai_translate_failed: {e}")),
        }

        // Probe attachment download when an article has attachments (verify non-HTML bytes).
        let mut attachment_id = detail
            .attachments
            .iter()
            .find(|a| !a.id.trim().is_empty())
            .map(|a| a.id.clone());
        if attachment_id.is_none() {
            for candidate_id in owned_ids.iter().skip(1).take(3) {
                if let Ok(cand_detail) = runtime
                    .load_info_news_detail_result(candidate_id.clone())
                    .await
                {
                    if let Some(att) = cand_detail
                        .attachments
                        .iter()
                        .find(|a| !a.id.trim().is_empty())
                    {
                        attachment_id = Some(att.id.clone());
                        break;
                    }
                }
            }
        }
        if let Some(file_id) = attachment_id {
            let downloaded = runtime
                .download_info_news_attachment(&file_id)
                .await
                .map_err(|e| format!("info_news_attachment_download_failed: {e}"))?;
            if downloaded.bytes.is_empty() {
                return Err("info_news_attachment_download_empty".into());
            }
            if is_html_document_bytes(&downloaded.bytes) {
                return Err("info_news_attachment_download_returned_html".into());
            }
            extra_verified += 1;
        }
    }
    if channels.is_empty() {
        return Err("student_news_channels_empty".into());
    }
    if depts.is_empty() {
        return Err("info_news_departments_empty".into());
    }
    if summary_count == 0 {
        return Err("info_news_summaries_empty".into());
    }
    Ok(Outcome::Passed(Some(
        channels.len()
            + depts.len()
            + subcats.len()
            + banner.len()
            + recent_items.len()
            + summary_count
            + extra_verified,
    )))
}

async fn run_info_service_hall_extended(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let init_codes = runtime
        .load_info_service_hall_init_codes()
        .await
        .map_err(|e| format!("info_service_hall_init_codes_failed: {e}"))?;
    let common_list = runtime
        .load_info_service_hall_common_list()
        .await
        .map_err(|e| format!("info_service_hall_common_list_failed: {e}"))?;
    let fav_list = runtime
        .load_info_service_hall_favorites_list()
        .await
        .map_err(|e| format!("info_service_hall_favorites_list_failed: {e}"))?;
    let tips = runtime
        .load_info_service_search_tips("成绩")
        .await
        .map_err(|e| format!("info_service_search_tips_failed: {e}"))?;
    let service_depts = runtime
        .load_info_service_departments()
        .await
        .map_err(|e| format!("info_service_departments_failed: {e}"))?;
    let notices = runtime
        .load_info_service_hall_notices()
        .await
        .map_err(|e| format!("info_service_hall_notices_failed: {e}"))?;
    let common_services = runtime
        .load_info_common_services_list()
        .await
        .map_err(|e| format!("info_common_services_list_failed: {e}"))?;
    let search_hall = runtime
        .search_info_service_hall("成绩", 1, 10)
        .await
        .map_err(|e| format!("info_service_hall_search_failed: {e}"))?;
    // /b/xjgfwcx/index/query_sx returns 404 on current INFO portal deployment; only tolerate explicit 404.
    let search_dept_items = match runtime.search_department_service_items("成绩").await {
        Ok(items) => items,
        Err(e)
            if e.contains("404")
                || runtime
                    .last_raw_error()
                    .is_some_and(|raw| raw.contains("404")) =>
        {
            Vec::new()
        }
        Err(e) => return Err(format!("department_service_items_search_failed: {e}")),
    };

    let mut detail_checks = 0usize;
    let mut service_hall_file_id: Option<String> = None;
    let candidate_sxids: Vec<String> = common_list
        .iter()
        .chain(search_hall.items.iter())
        .filter(|i| !i.sxid.trim().is_empty())
        .map(|i| i.sxid.clone())
        .take(5)
        .collect();
    for (idx, sxid) in candidate_sxids.iter().enumerate() {
        let detail = runtime
            .load_info_service_hall_detail(sxid)
            .await
            .map_err(|e| format!("info_service_hall_detail_failed: {e}"))?;
        if detail.sxid.trim().is_empty() || detail.name.trim().is_empty() {
            return Err("info_service_hall_detail_incomplete".into());
        }
        if idx == 0 {
            detail_checks += 1;
        }
        if let Some(att) = detail
            .attachments
            .iter()
            .find(|a| !a.file_id.trim().is_empty())
        {
            service_hall_file_id = Some(att.file_id.clone());
            break;
        }
    }
    if let Some(wjid) = service_hall_file_id {
        let is_external_attachment_restriction = |err: &str, raw: Option<&str>| -> bool {
            let raw_str = raw.unwrap_or("");
            let combined = format!("{err} {raw_str}");
            let lower = combined.to_ascii_lowercase();
            if is_disallowed_auth_or_network_error(&combined, &lower) {
                return false;
            }
            lower.contains("unexpected origin")
                || lower.contains("redirect")
                || combined.contains("跳转")
                || lower.contains("http status 302")
                || lower.contains("http status 307")
                || lower.contains("http status 403")
                || lower.contains("status 403")
                || lower.contains("http status 404")
                || lower.contains("status 404")
                || lower.contains("forbidden")
                || lower.contains("id.tsinghua.edu.cn")
                || lower.contains("cas/login")
                || combined.contains("无权限")
        };
        match runtime.download_info_service_hall_file(&wjid).await {
            Ok(file_bytes) => {
                if file_bytes.is_empty() {
                    return Err("info_service_hall_file_download_empty".into());
                }
                if is_html_document_bytes(&file_bytes) {
                    let html_head = String::from_utf8_lossy(
                        &file_bytes[..file_bytes.len().min(2048)],
                    );
                    let html_lower = html_head.to_ascii_lowercase();
                    let is_external_login_html = html_lower.contains("id.tsinghua.edu.cn")
                        || html_lower.contains("login")
                        || html_lower.contains("sso")
                        || html_lower.contains("cas")
                        || html_lower.contains("window.location")
                        || html_head.contains("登录")
                        || html_head.contains("无权限");
                    if !is_external_login_html {
                        return Err("info_service_hall_file_download_returned_html".into());
                    }
                } else {
                    detail_checks += 1;
                }
            }
            Err(e) if is_external_attachment_restriction(&e, runtime.last_raw_error()) => {}
            Err(e) => return Err(format!("info_service_hall_file_download_failed: {e}")),
        }
    }
    if let Some(dept) = service_depts.iter().find(|d| !d.code.trim().is_empty()) {
        let _name = runtime
            .load_info_service_department_name(&dept.code)
            .await
            .map_err(|e| format!("info_service_department_name_failed: {e}"))?;
        detail_checks += 1;
    }

    let units = runtime
        .load_department_guide_units()
        .await
        .map_err(|e| format!("department_guide_units_failed: {e}"))?;
    let dir = runtime
        .load_info_department_directory()
        .await
        .map_err(|e| format!("info_department_directory_failed: {e}"))?;
    let xjg_unit_code = units
        .iter()
        .find(|u| !u.code.trim().is_empty())
        .map(|u| u.code.clone())
        .or_else(|| {
            dir.iter()
                .find(|d| {
                    let c = d.code.trim();
                    !c.is_empty() && !c.starts_with("route")
                })
                .map(|d| d.code.clone())
        });
    if let Some(code) = xjg_unit_code {
        let _pb = runtime
            .load_department_phonebook(&code)
            .await
            .map_err(|e| format!("department_phonebook_failed: {e}"))?;
        let _svc = runtime
            .load_department_service_items(&code)
            .await
            .map_err(|e| format!("info_department_service_items_failed: {e}"))?;
        detail_checks += 2;
    }
    let info_dept_code = service_depts
        .iter()
        .find(|d| !d.code.trim().is_empty())
        .map(|d| d.code.clone())
        .or_else(|| {
            dir.iter()
                .find(|d| {
                    let c = d.code.trim();
                    !c.is_empty() && !c.starts_with("route")
                })
                .map(|d| d.code.clone())
        })
        .or_else(|| {
            units
                .iter()
                .find(|u| !u.code.trim().is_empty())
                .map(|u| u.code.clone())
        });
    if let Some(code) = info_dept_code {
        let _info = runtime
            .load_info_department_info(&code)
            .await
            .map_err(|e| format!("info_department_info_failed: {e}"))?;
        let _rot = runtime
            .load_info_department_rotations(&code)
            .await
            .map_err(|e| format!("info_department_rotations_failed: {e}"))?;
        let _cols = runtime
            .load_info_department_columns(&code)
            .await
            .map_err(|e| format!("info_department_columns_failed: {e}"))?;
        let _is_fav = runtime
            .load_info_department_is_favorite(&code)
            .await
            .map_err(|e| format!("info_department_is_favorite_failed: {e}"))?;
        detail_checks += 4;
    }

    if init_codes.roles.is_empty() {
        return Err("info_service_hall_init_codes_empty".into());
    }
    if service_depts.is_empty() {
        return Err("info_service_departments_empty".into());
    }
    if search_hall.items.is_empty() {
        return Err("info_service_hall_search_empty".into());
    }
    if detail_checks == 0 {
        return Err("info_service_hall_details_unchecked".into());
    }
    Ok(Outcome::Passed(Some(
        init_codes.roles.len()
            + common_list.len()
            + fav_list.len()
            + tips.len()
            + service_depts.len()
            + notices.len()
            + common_services.len()
            + search_hall.items.len()
            + search_dept_items.len()
            + detail_checks,
    )))
}

// ===========================================================================
// 4. Academic / Finance Read-Only Expansions
// ===========================================================================

async fn run_academic_graduate_english_transcript(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let report = runtime
        .load_graduate_english_transcript()
        .await
        .map_err(|e| format!("graduate_english_transcript_failed: {e}"))?;
    Ok(Outcome::Passed(Some(report.courses.len())))
}

async fn run_academic_student_photos(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    // Non-graduating students may not have a graduation photo record in zhjw yet;
    // still verify IC card picture bytes from INFO portal.
    let grad_photo_len = match runtime.load_student_photo_bytes().await {
        Ok(photo) => photo.bytes.len(),
        Err(e)
            if e.contains("404")
                || e.contains("无照片")
                || e.contains("未找到")
                || e.to_ascii_lowercase().contains("empty")
                || e.to_ascii_lowercase().contains("not found") =>
        {
            0
        }
        Err(e) => return Err(format!("student_grad_photo_failed: {e}")),
    };
    let ic = runtime
        .load_info_ic_card_picture_bytes()
        .await
        .map_err(|e| format!("info_ic_card_picture_bytes_failed: {e}"))?;
    if ic.is_empty() && grad_photo_len == 0 {
        return Err("student_photos_both_empty".to_owned());
    }
    Ok(Outcome::Passed(Some(grad_photo_len + ic.len())))
}

async fn run_academic_training_and_graduation(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let mut valid_items = 0usize;
    let plan = runtime
        .load_major_training_plan()
        .await
        .map_err(|e| format!("info_major_training_plan_failed: {e}"))?;
    for (idx, sec) in plan.sections.iter().enumerate() {
        if sec.title.trim().is_empty() && sec.courses.is_empty() && sec.raw_rows.is_empty() {
            return Err(format!("info_major_training_plan_section_{idx}_empty"));
        }
    }
    valid_items += plan.sections.len();

    let review = runtime
        .load_thesis_review_status()
        .await
        .map_err(|e| format!("info_thesis_review_status_failed: {e}"))?;
    for (idx, kv) in review.metadata.iter().enumerate() {
        if kv.label.trim().is_empty() {
            return Err(format!("info_thesis_review_metadata_{idx}_missing_label"));
        }
    }
    valid_items += review.metadata.len()
        + review.reviews.len()
        + usize::from(review.thesis_title.as_deref().is_some_and(|s| !s.trim().is_empty()))
        + usize::from(review.overall_status.as_deref().is_some_and(|s| !s.trim().is_empty()));

    let defense = runtime
        .load_thesis_defense_info()
        .await
        .map_err(|e| format!("info_thesis_defense_info_failed: {e}"))?;
    for (idx, kv) in defense.metadata.iter().enumerate() {
        if kv.label.trim().is_empty() {
            return Err(format!("info_thesis_defense_metadata_{idx}_missing_label"));
        }
    }
    valid_items += defense.metadata.len()
        + defense.sections.len()
        + usize::from(defense.thesis_title.as_deref().is_some_and(|s| !s.trim().is_empty()))
        + usize::from(defense.defense_status.as_deref().is_some_and(|s| !s.trim().is_empty()));

    let pre = runtime
        .load_graduation_pre_apply_status()
        .await
        .map_err(|e| format!("info_graduation_pre_apply_status_failed: {e}"))?;
    for (idx, kv) in pre.fields.iter().enumerate() {
        if kv.label.trim().is_empty() {
            return Err(format!("info_graduation_pre_apply_field_{idx}_missing_label"));
        }
    }
    valid_items += pre.fields.len()
        + pre.checks.len()
        + usize::from(pre.apply_status.as_deref().is_some_and(|s| !s.trim().is_empty()));

    // Strictly tolerate graduation clearance rejection only for explicit non-graduating status.
    match runtime.load_graduation_clearance_status().await {
        Ok(clearance) => {
            for (idx, kv) in clearance.student_info.iter().enumerate() {
                if kv.label.trim().is_empty() {
                    return Err(format!("graduation_clearance_info_{idx}_missing_label"));
                }
            }
            valid_items += clearance.student_info.len() + clearance.steps.len();
        }
        Err(e) => {
            let raw = runtime.last_raw_error().unwrap_or("");
            let combined = format!("{e} {raw}");
            let is_non_graduating = combined.contains("非毕业")
                || combined.contains("不是毕业生")
                || combined.contains("无离校")
                || combined.contains("未到毕业")
                || combined.contains("无权限");
            if !is_non_graduating {
                return Err(format!("graduation_clearance_status_failed: {e}"));
            }
        }
    }
    if valid_items == 0 {
        return Err("academic_training_and_graduation_all_empty".into());
    }
    Ok(Outcome::Passed(Some(valid_items)))
}

async fn run_academic_self_print_pdf(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let apps = runtime
        .load_self_print_applications("transcript")
        .await
        .map_err(|e| format!("self_print_applications_failed: {e}"))?;
    let Some(completed) = apps
        .iter()
        .find(|a| !a.id.trim().is_empty() && a.download_path.is_some())
    else {
        return Ok(Outcome::Skipped("self_print_no_completed_record"));
    };
    let bytes = runtime
        .download_self_print_transcript_pdf(&completed.id)
        .await
        .map_err(|e| format!("download_self_print_transcript_pdf_failed: {e}"))?;
    if !bytes.starts_with(b"%PDF") {
        return Err("self_print_pdf_invalid_header".into());
    }
    Ok(Outcome::Passed(Some(bytes.len())))
}

async fn run_finance_graduate_income_summary(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let summary = runtime
        .load_graduate_income_summary()
        .await
        .map_err(|e| format!("bank_graduate_income_summary_failed: {e}"))?;
    Ok(Outcome::Passed(Some(summary.items.len())))
}

// ===========================================================================
// 5. Core Business Gap-Fillers
// ===========================================================================

async fn run_registrar_semester_schedule(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let sched = runtime
        .load_semester_schedule_with_policy(super::RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("registrar_semester_schedule_failed: {e}"))?;
    validation_scope::require_live_validation_result(
        &sched.source,
        &sched.status,
    )?;
    Ok(Outcome::Passed(Some(sched.events.len())))
}

async fn run_registrar_exam_course(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let sched = runtime
        .load_semester_schedule_with_policy(super::RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("registrar_exam_course_schedule_failed: {e}"))?;
    validation_scope::require_live_validation_result(&sched.source, &sched.status)?;
    let term = sched.semester.trim().to_owned();
    if term.is_empty() {
        return Ok(Outcome::Skipped("registrar_exam_course_no_term"));
    }
    let sample = sched.events.iter().find_map(|e| {
        let raw = e.course_id.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        let mut parts = raw.split('-');
        let code = parts.next()?.trim().to_owned();
        let seq = parts.next().unwrap_or("0").trim().to_owned();
        if code.is_empty() { None } else { Some((code, seq)) }
    });
    let Some((code, seq)) = sample else {
        return Ok(Outcome::Skipped("registrar_exam_course_no_sample"));
    };
    let report = runtime
        .fetch_exam_course(code, seq, term)
        .await
        .map_err(|e| format!("registrar_exam_course_failed: {e}"))?;
    Ok(Outcome::Passed(Some(report.exams.len())))
}

async fn run_library_floors_and_sections(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let dir = runtime
        .load_library_area_tree_result_with_policy(super::RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("library_directory_for_floors_failed: {e}"))?;
    validation_scope::require_live_validation_result(&dir.source, &dir.status)?;
    let Some(first_lib) = dir.areas.first() else {
        return Ok(Outcome::Skipped("library_no_libraries"));
    };
    let floors = runtime
        .load_library_floors(first_lib.id)
        .await
        .map_err(|e| format!("library_floors_failed: {e}"))?;
    let mut section_count = 0usize;
    if let Some(first_floor) = floors.areas.first() {
        let sections = runtime
            .load_library_sections_for_day(first_floor.id, 0)
            .await
            .map_err(|e| format!("library_sections_failed: {e}"))?;
        section_count = sections.areas.len();
    }
    Ok(Outcome::Passed(Some(floors.areas.len() + section_count)))
}

async fn run_thos_search_services(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let filter = crate::thos::ThosServiceFilter {
        keyword: Some("成绩".to_owned()),
        category_ids: None,
        unit_id: None,
        first_character: None,
        department: None,
        kind: None,
        open_only: false,
    };
    let items = runtime
        .search_thos_services(filter, true)
        .await
        .map_err(|e| format!("search_thos_services_failed: {e}"))?;
    validation_scope::require_live_validation_result(&items.source, &items.status)?;
    if items.items.is_empty() {
        return Err("thos_search_services_empty".into());
    }
    Ok(Outcome::Passed(Some(items.items.len())))
}

async fn run_course_selection_wish_list(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    if runtime.resolved_academic_stage() == Some(crate::AcademicStage::Graduate) || runtime.stage == crate::AcademicStage::Graduate {
        return Ok(Outcome::Skipped("undergraduate_only_service"));
    }
    let list = runtime
        .load_course_selection_wish_list(None)
        .await
        .map_err(|e| format!("course_selection_wish_list_failed: {e}"))?;
    Ok(Outcome::Passed(Some(list.courses.len())))
}

async fn run_sports_venue_period_availability(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let tomorrow = (campus_now().date_naive() + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let samples = runtime
        .load_sports_venue_scene_samples(&tomorrow)
        .await
        .map_err(|e| format!("sports_venue_scene_samples_failed: {e}"))?;
    if samples.is_empty() {
        return Ok(Outcome::Skipped("sports_venue_no_scene_sample"));
    }
    let mut last_err = None;
    for (scene_uuid, site_uuid, site_type) in samples {
        match runtime
            .load_sports_venue_period_availability(
                scene_uuid,
                site_uuid,
                site_type,
                tomorrow.clone(),
                tomorrow.clone(),
                "08:00".to_owned(),
                "22:00".to_owned(),
            )
            .await
        {
            Ok(res) => match validate_sports_venue_period_availability(&res) {
                Ok(discrete_count) => return Ok(Outcome::Passed(Some(discrete_count))),
                Err(e) => last_err = Some(e),
            },
            Err(e) => last_err = Some(e),
        }
    }
    Err(match last_err {
        Some(e) => format!("sports_venue_period_availability_failed: {e}"),
        None => "sports_venue_period_availability_failed".to_owned(),
    })
}

async fn run_cloud_sync_diff(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let tmp_dir = std::env::temp_dir().join(format!("thukit_sync_diff_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("cloud_sync_diff_mkdir_failed: {e}"))?;
    let res = runtime
        .inspect_cloud_sync_diff(tmp_dir.to_string_lossy().into_owned(), None)
        .await
        .map_err(|e| format!("cloud_sync_diff_failed: {e}"));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let report = res?;
    Ok(Outcome::Passed(Some(report.files.len())))
}


// ===========================================================================
// 6. P1 Read-Only Coverage Gap-Fillers
// ===========================================================================

async fn run_learn_homework_grades(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let courses = runtime
        .load_learn_courses_with_policy(super::RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("learn_homework_grades_courses_failed: {e}"))?;
    validation_scope::require_live_validation_result(&courses.source, &courses.status)?;
    if courses.courses.is_empty() {
        return Ok(Outcome::Skipped("learn_homework_grades_no_courses"));
    }
    let mut checked_courses = 0usize;
    let mut total_items = 0usize;
    for course in courses.courses.iter().take(3) {
        let hw = runtime
            .load_learn_homework(course.course_id.clone())
            .await
            .map_err(|e| format!("learn_homework_grades_read_failed: {e}"))?;
        validation_scope::require_live_validation_result(&hw.source, &hw.status)?;
        checked_courses += 1;
        total_items += hw.items.len();
        if !hw.items.is_empty() {
            break;
        }
    }
    Ok(Outcome::Passed(Some(total_items.max(checked_courses))))
}

async fn run_info_workbench_previews(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let fav_news = runtime
        .load_info_workbench_favorite_news_preview()
        .await
        .map_err(|e| format!("info_workbench_favorite_news_preview_failed: {e}"))?;
    let sub_news = runtime
        .load_info_workbench_subscribed_news_preview()
        .await
        .map_err(|e| format!("info_workbench_subscribed_news_preview_failed: {e}"))?;
    let fav_ev_future = runtime
        .load_info_workbench_favorite_event_count(
            crate::info_workbench::InfoFavoriteEventWindow::Future,
        )
        .await
        .map_err(|e| format!("info_workbench_favorite_event_count_future_failed: {e}"))?;
    let fav_ev_past = runtime
        .load_info_workbench_favorite_event_count(
            crate::info_workbench::InfoFavoriteEventWindow::Past,
        )
        .await
        .map_err(|e| format!("info_workbench_favorite_event_count_past_failed: {e}"))?;
    let sub_events = runtime
        .load_info_workbench_subscribed_events_preview()
        .await
        .map_err(|e| format!("info_workbench_subscribed_events_preview_failed: {e}"))?;
    let valid_count = validate_info_workbench_previews(
        &fav_news,
        &sub_news,
        fav_ev_future,
        fav_ev_past,
        &sub_events,
    )?;
    Ok(Outcome::Passed(Some(valid_count)))
}

async fn run_info_search_facets(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let query = crate::info_workbench::InfoSearchQuery {
        keyword: "清华".to_owned(),
        match_exact: false,
        search_type: crate::info_workbench::InfoSearchType::default(),
        sort_by_time: false,
        department_name: None,
        department_code: None,
        current_page: 1,
    };
    let sum = match runtime.load_info_search_all_sum_size(&query).await {
        Ok(sum) => sum,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {
            return Ok(Outcome::Skipped("info_search_facets_teacher_restricted"));
        }
        Err(e) => return Err(format!("info_search_all_sum_size_failed: {e}")),
    };
    let mut teacher_restricted_groups = 0usize;
    let xnzx_types = match runtime.load_info_search_facets_xnzx_types(&query).await {
        Ok(v) => Some(v),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {
            teacher_restricted_groups += 1;
            None
        }
        Err(e) => return Err(format!("info_search_facets_xnzx_types_failed: {e}")),
    };
    let xnzx_depts = match runtime.load_info_search_facets_xnzx_departments(&query).await {
        Ok(v) => Some(v),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {
            teacher_restricted_groups += 1;
            None
        }
        Err(e) => return Err(format!("info_search_facets_xnzx_departments_failed: {e}")),
    };
    let hdrc_types = match runtime.load_info_search_facets_hdrc_types(&query).await {
        Ok(v) => Some(v),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {
            teacher_restricted_groups += 1;
            None
        }
        Err(e) => return Err(format!("info_search_facets_hdrc_types_failed: {e}")),
    };
    let hdrc_depts = match runtime.load_info_search_facets_hdrc_departments(&query).await {
        Ok(v) => Some(v),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {
            teacher_restricted_groups += 1;
            None
        }
        Err(e) => return Err(format!("info_search_facets_hdrc_departments_failed: {e}")),
    };
    let yyfw_types = match runtime.load_info_search_facets_yyfw_types(&query).await {
        Ok(v) => Some(v),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {
            teacher_restricted_groups += 1;
            None
        }
        Err(e) => return Err(format!("info_search_facets_yyfw_types_failed: {e}")),
    };
    let yyfw_depts = match runtime.load_info_search_facets_yyfw_departments(&query).await {
        Ok(v) => Some(v),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {
            teacher_restricted_groups += 1;
            None
        }
        Err(e) => return Err(format!("info_search_facets_yyfw_departments_failed: {e}")),
    };
    let personal_types = match runtime.load_info_search_facets_personal_types(&query).await {
        Ok(v) => v,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => Vec::new(),
        Err(e) => return Err(format!("info_search_facets_personal_types_failed: {e}")),
    };
    let personal_depts = match runtime
        .load_info_search_facets_personal_departments(&query)
        .await
    {
        Ok(v) => v,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => Vec::new(),
        Err(e) => return Err(format!("info_search_facets_personal_departments_failed: {e}")),
    };
    if teacher_restricted_groups == 6 {
        return Ok(Outcome::Skipped("info_search_facets_teacher_restricted"));
    }
    let sum_total = (sum.total + sum.news + sum.events + sum.services) as usize;
    if sum_total == 0 {
        return Err("info_search_all_sum_size_empty".into());
    }
    let xnzx_types_vec = xnzx_types.unwrap_or_default();
    let xnzx_depts_vec = xnzx_depts.unwrap_or_default();
    let hdrc_types = hdrc_types.unwrap_or_default();
    let hdrc_depts = hdrc_depts.unwrap_or_default();
    let yyfw_types_vec = yyfw_types.unwrap_or_default();
    let yyfw_depts_vec = yyfw_depts.unwrap_or_default();
    let xnzx_restricted = xnzx_types_vec.is_empty() && xnzx_depts_vec.is_empty() && teacher_restricted_groups > 0;
    let yyfw_restricted = yyfw_types_vec.is_empty() && yyfw_depts_vec.is_empty() && teacher_restricted_groups > 0;
    let xnzx_types = xnzx_types_vec;
    let xnzx_depts = xnzx_depts_vec;
    let yyfw_types = yyfw_types_vec;
    let yyfw_depts = yyfw_depts_vec;
    for (group_name, buckets) in [
        ("xnzx_types", &xnzx_types),
        ("xnzx_depts", &xnzx_depts),
        ("hdrc_types", &hdrc_types),
        ("hdrc_depts", &hdrc_depts),
        ("yyfw_types", &yyfw_types),
        ("yyfw_depts", &yyfw_depts),
        ("personal_types", &personal_types),
        ("personal_depts", &personal_depts),
    ] {
        for (idx, bucket) in buckets.iter().enumerate() {
            if bucket.label.trim().is_empty() {
                return Err(format!("info_search_facets_{group_name}_{idx}_missing_label"));
            }
        }
    }
    if !xnzx_restricted && xnzx_types.is_empty() && xnzx_depts.is_empty() {
        return Err("info_search_facets_xnzx_empty".into());
    }
    if !yyfw_restricted && yyfw_types.is_empty() && yyfw_depts.is_empty() {
        return Err("info_search_facets_yyfw_empty".into());
    }
    Ok(Outcome::Passed(Some(
        xnzx_types.len()
            + xnzx_depts.len()
            + hdrc_types.len()
            + hdrc_depts.len()
            + yyfw_types.len()
            + yyfw_depts.len()
            + personal_types.len()
            + personal_depts.len(),
    )))
}

async fn run_info_student_news_extras(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let channels = runtime
        .load_student_news_channels()
        .await
        .map_err(|e| format!("info_student_news_channels_failed: {e}"))?;
    let lmids: Vec<String> = channels
        .iter()
        .filter(|c| !c.id.trim().is_empty())
        .take(3)
        .map(|c| c.id.clone())
        .collect();
    if lmids.is_empty() {
        return Err("info_student_news_channels_empty".into());
    }
    let lmid_refs: Vec<&str> = lmids.iter().map(String::as_str).collect();
    let main_cols = runtime
        .load_info_student_main_columns(&lmid_refs)
        .await
        .map_err(|e| format!("info_student_main_columns_failed: {e}"))?;
    let right_secs = runtime
        .load_info_student_right_sections(lmid_refs[0])
        .await
        .map_err(|e| format!("info_student_right_sections_failed: {e}"))?;
    let notices = match runtime.load_info_today_office_notices().await {
        Ok(v) => v,
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => Vec::new(),
        Err(e) => return Err(format!("info_today_office_notices_failed: {e}")),
    };
    if main_cols.is_empty() && right_secs.is_empty() {
        return Err("info_student_news_columns_and_sections_empty".into());
    }

    let mut media_checked = 0usize;
    let news_page = runtime
        .load_info_news_with_policy_api(1, 5, None, None, super::RuntimeReadPolicy::Refresh)
        .await
        .map_err(|e| format!("info_news_for_media_failed: {e}"))?;
    let xxids: Vec<String> = news_page
        .items
        .iter()
        .filter(|i| !i.id.trim().is_empty())
        .take(3)
        .map(|i| i.id.clone())
        .collect();
    if !xxids.is_empty() {
        let refs: Vec<&str> = xxids.iter().map(String::as_str).collect();
        let media = runtime
            .load_info_news_media(&refs)
            .await
            .map_err(|e| format!("info_news_media_failed: {e}"))?;
        media_checked = media.len();
    }
    Ok(Outcome::Passed(Some(
        main_cols.len() + right_secs.len() + notices.len() + media_checked,
    )))
}

async fn run_info_events_wave2(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let now = campus_now();
    let month = now.format("%Y-%m").to_string();
    let filter = crate::info_events::InfoEventFilter {
        cjf: None,
        category_code: None,
        department_code: None,
    };
    let flat = runtime
        .load_info_events_month_flat(&month, &filter)
        .await
        .map_err(|e| format!("info_events_month_flat_failed: {e}"))?;
    let sub_types = runtime
        .load_info_subscribe_event_types(None)
        .await
        .map_err(|e| format!("info_subscribe_event_types_failed: {e}"))?;
    let sub_units = runtime
        .load_info_subscribe_event_units(None)
        .await
        .map_err(|e| format!("info_subscribe_event_units_failed: {e}"))?;
    let hot_tags = runtime
        .load_info_event_hot_tags(None)
        .await
        .map_err(|e| format!("info_event_hot_tags_failed: {e}"))?;
    if sub_types.is_empty() {
        return Err("info_subscribe_event_types_empty".into());
    }
    if sub_units.is_empty() {
        return Err("info_subscribe_event_units_empty".into());
    }
    let mut media_checked = 0usize;
    let ids: Vec<String> = flat
        .iter()
        .filter(|e| !e.id.trim().is_empty())
        .take(3)
        .map(|e| e.id.clone())
        .collect();
    if !ids.is_empty() {
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let media = runtime
            .load_info_event_media(&refs)
            .await
            .map_err(|e| format!("info_event_media_failed: {e}"))?;
        media_checked = media.len();
        if let Some(first_id) = ids.first() {
            let detail = runtime
                .load_info_event_detail(first_id)
                .await
                .map_err(|e| format!("info_event_detail_failed: {e}"))?;
            if detail.event.id.trim().is_empty() || detail.event.title.trim().is_empty() {
                return Err("info_event_detail_incomplete".into());
            }
            media_checked += 1;
            match runtime.load_info_event_ai_translate(first_id).await {
                Ok(translated) => {
                    if translated.trim().is_empty() {
                        return Err("info_event_ai_translate_empty".into());
                    }
                    media_checked += 1;
                }
                Err(e) if is_expected_info_business_restriction(&e) => {}
                Err(e) => return Err(format!("info_event_ai_translate_failed: {e}")),
            }
            if let Some(wjid) = detail
                .attachments
                .iter()
                .filter_map(|a| a.wjid.as_deref())
                .map(str::trim)
                .find(|w| !w.is_empty())
            {
                let url = runtime
                    .load_info_event_attachment_url(wjid)
                    .await
                    .map_err(|e| format!("info_event_attachment_url_failed: {e}"))?;
                if url.url.trim().is_empty() {
                    return Err("info_event_attachment_url_empty".into());
                }
                media_checked += 1;
            }
        }
    }
    Ok(Outcome::Passed(Some(
        flat.len() + sub_types.len() + sub_units.len() + hot_tags.len() + media_checked,
    )))
}

async fn run_info_portal_apps_wave2(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let logged_in = runtime
        .check_info_portal_login()
        .await
        .map_err(|e| format!("info_check_portal_login_failed: {e}"))?;
    if !logged_in {
        return Err("info_check_portal_login_false".into());
    }
    let query = crate::info_portal_apps::PortalAppListQuery {
        category_codes: Vec::new(),
        department_codes: Vec::new(),
        subcategory_codes: Vec::new(),
        role_code: None,
        keyword: None,
        current_page: 1,
        page_size: Some(20),
        order: None,
    };
    let app_size = runtime
        .load_info_portal_app_size(&query)
        .await
        .map_err(|e| format!("info_portal_app_size_failed: {e}"))?;
    if app_size == 0 {
        return Err("info_portal_app_size_zero".into());
    }
    let filters = runtime
        .load_info_portal_app_filters()
        .await
        .map_err(|e| format!("info_portal_app_filters_for_wave2_failed: {e}"))?;
    let mut extra = 1usize;
    if let Some(cat) = filters.categories.iter().find(|c| !c.code.trim().is_empty()) {
        let groups = runtime
            .load_info_common_apps_by_category(&cat.code)
            .await
            .map_err(|e| format!("info_common_apps_by_category_failed: {e}"))?;
        extra += groups.len();
    }
    let apps = runtime
        .load_info_portal_apps(None, None, None, 1, 10)
        .await
        .map_err(|e| format!("info_portal_apps_for_launch_failed: {e}"))?;
    let mut launch_checked = false;
    for app in apps
        .iter()
        .filter(|a| !a.yyfw_id.trim().is_empty())
        .take(5)
    {
        if let Ok(launch) = runtime
            .resolve_info_service_hall_online_launch(&app.yyfw_id)
            .await
        {
            if !launch.app_id.trim().is_empty()
                || !launch.roaming_url.as_deref().unwrap_or("").trim().is_empty()
                || !launch.next_url.as_deref().unwrap_or("").trim().is_empty()
            {
                launch_checked = true;
                extra += 1;
                break;
            }
        }
    }
    if !launch_checked {
        return Err("info_service_hall_resolve_online_launch_empty".into());
    }
    Ok(Outcome::Passed(Some(app_size + extra)))
}

async fn run_info_xjg_and_meeting_rooms(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let is_xjg_or_info_restricted = |raw: &str, err: &str| -> bool {
        let combined = format!("{err} {raw}");
        let lower = combined.to_ascii_lowercase();
        if is_disallowed_auth_or_network_error(&combined, &lower) {
            return false;
        }
        is_expected_info_teacher_restriction(err, Some(raw))
            || lower.contains("unexpected origin")
            || lower.contains("redirect")
            || lower.contains("307")
            || lower.contains("no recognizable meeting room table or card list found")
    };
    let mut xjg_checks = 0usize;
    let depts = match runtime.load_xjg_departments().await {
        Ok(v) => Some(v),
        Err(e) if is_xjg_or_info_restricted(runtime.last_raw_error().unwrap_or(&e), &e) => None,
        Err(e) => return Err(format!("info_xjg_departments_failed: {e}")),
    };
    if let Some(depts) = depts {
        xjg_checks += depts.len();
        if let Some(first) = depts.iter().find(|d| !d.dwbh.trim().is_empty()) {
            match runtime.load_xjg_department_detail(&first.dwbh).await {
                Ok(_) => xjg_checks += 1,
                Err(e) if is_xjg_or_info_restricted(runtime.last_raw_error().unwrap_or(&e), &e) => {}
                Err(e) => return Err(format!("info_xjg_department_detail_failed: {e}")),
            }
            match runtime.load_xjg_department_directory(&first.dwbh).await {
                Ok(_) => xjg_checks += 1,
                Err(e) if is_xjg_or_info_restricted(runtime.last_raw_error().unwrap_or(&e), &e) => {}
                Err(e) => return Err(format!("info_xjg_department_directory_failed: {e}")),
            }
        }
        match runtime.search_xjg_services("成绩").await {
            Ok(search) => xjg_checks += search.items.len(),
            Err(e) if is_xjg_or_info_restricted(runtime.last_raw_error().unwrap_or(&e), &e) => {}
            Err(e) => return Err(format!("info_xjg_search_services_failed: {e}")),
        }
    }

    let rooms_count = match runtime.load_info_meeting_rooms().await {
        Ok(r) => r.rooms.len(),
        Err(e) if is_xjg_or_info_restricted(runtime.last_raw_error().unwrap_or(&e), &e) => 0,
        Err(e) => return Err(format!("info_meeting_rooms_failed: {e}")),
    };
    let rooms_q_count = match runtime
        .load_info_meeting_rooms_with_query(&[("page", "1")])
        .await
    {
        Ok(r) => r.rooms.len(),
        Err(e) if is_xjg_or_info_restricted(runtime.last_raw_error().unwrap_or(&e), &e) => 0,
        Err(e) => return Err(format!("info_meeting_rooms_query_failed: {e}")),
    };
    let cal_ok = match runtime.load_official_info_school_calendar().await {
        Ok(cal)
            if !cal.title.trim().is_empty()
                || !cal.xxid.as_deref().unwrap_or("").trim().is_empty() =>
        {
            1usize
        }
        Ok(_) => return Err("info_official_school_calendar_empty".into()),
        Err(e) if is_xjg_or_info_restricted(runtime.last_raw_error().unwrap_or(&e), &e) => {
            if xjg_checks == 0 && rooms_count == 0 && rooms_q_count == 0 {
                return Ok(Outcome::Skipped("info_xjg_and_calendar_server_restricted"));
            }
            0usize
        }
        Err(e) => return Err(format!("info_official_school_calendar_failed: {e}")),
    };
    Ok(Outcome::Passed(Some(
        xjg_checks + rooms_count + rooms_q_count + cal_ok,
    )))
}

async fn run_academic_graduate_personal_plan(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let plan = runtime
        .load_graduate_personal_plan()
        .await
        .map_err(|e| format!("info_graduate_personal_plan_failed: {e}"))?;
    Ok(Outcome::Passed(Some(
        plan.courses.len().max(usize::from(plan.total_credit > 0.0)),
    )))
}

async fn run_info_department_wave2(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let directory = runtime
        .load_info_department_directory()
        .await
        .map_err(|e| format!("info_department_directory_failed: {e}"))?;
    let mut code = directory
        .iter()
        .find(|d| {
            let c = d.code.trim();
            !c.is_empty() && !c.starts_with("route")
        })
        .map(|d| d.code.clone());
    if code.is_none() {
        let depts = runtime
            .load_info_service_departments()
            .await
            .map_err(|e| format!("info_service_departments_failed: {e}"))?;
        code = depts
            .iter()
            .find(|d| !d.code.trim().is_empty())
            .map(|d| d.code.clone());
    }
    let Some(code) = code else {
        return Err("info_department_code_unavailable".into());
    };
    let tpl = runtime
        .load_info_department_template(&code)
        .await
        .map_err(|e| format!("info_department_template_failed: {e}"))?;
    if tpl.code.trim().is_empty() {
        return Err("info_department_template_missing_code".into());
    }
    let cols = runtime
        .load_info_department_columns(&code)
        .await
        .map_err(|e| format!("info_department_columns_failed: {e}"))?;
    let mut valid_lmid: Option<String> = cols
        .iter()
        .find(|c| !c.lmid.trim().is_empty())
        .map(|c| c.lmid.clone())
        .or_else(|| {
            tpl.columns
                .iter()
                .find(|c| !c.lmid.trim().is_empty())
                .map(|c| c.lmid.clone())
        })
        .or_else(|| {
            tpl.rotation_lmid
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        });
    if valid_lmid.is_none() {
        if let Ok(channels) = runtime.load_student_news_channels().await {
            valid_lmid = channels
                .iter()
                .find(|c| !c.id.trim().is_empty())
                .map(|c| c.id.clone());
        }
    }
    let (news_count, dept_news_ids) = match runtime
        .load_info_department_news_page(&code, valid_lmid.as_deref(), 1, 10, None)
        .await
    {
        Ok(page) => {
            let ids: Vec<String> = page
                .items
                .iter()
                .filter(|i| !i.xxid.trim().is_empty())
                .take(3)
                .map(|i| i.xxid.clone())
                .collect();
            (page.items.len(), ids)
        }
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {
            (0, Vec::new())
        }
        Err(e) => return Err(format!("info_department_news_page_failed: {e}")),
    };
    let apps_count = match runtime.load_info_department_apps_page(&code, 1).await {
        Ok(page) => page.items.len(),
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => 0,
        Err(e) => return Err(format!("info_department_apps_page_failed: {e}")),
    };
    let mut checked = 1usize + news_count + apps_count;
    if let Some(col) = cols
        .iter()
        .find(|c| !c.lmid.trim().is_empty() && !c.name.trim().is_empty())
    {
        match runtime
            .load_info_department_column_articles(&code, &col.lmid, &col.name, &code)
            .await
        {
            Ok(arts) => checked += arts.len(),
            Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {}
            Err(e) => return Err(format!("info_department_column_articles_failed: {e}")),
        }
    }
    // Cover `resolve_info_department_route`
    let route_target = directory
        .iter()
        .find(|d| d.code.trim().starts_with("route"))
        .map(|d| d.code.clone())
        .unwrap_or_else(|| code.clone());
    match runtime.resolve_info_department_route(&route_target).await {
        Ok(res) => {
            if res.target_url.trim().is_empty() {
                return Err("info_department_route_empty_target_url".into());
            }
            checked += 1;
        }
        Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {}
        Err(e) => return Err(format!("info_department_route_failed: {e}")),
    }
    // Cover `load_info_department_sidebar_links`
    let sidebar_ids: Vec<String> = if !tpl.sidebar_button_ids.is_empty() {
        tpl.sidebar_button_ids.iter().take(3).cloned().collect()
    } else {
        dept_news_ids
    };
    if !sidebar_ids.is_empty() {
        let links = runtime
            .load_info_department_sidebar_links(&sidebar_ids)
            .await
            .map_err(|e| format!("info_department_sidebar_links_failed: {e}"))?;
        for (idx, link) in links.iter().enumerate() {
            if link.xxid.trim().is_empty() || link.title.trim().is_empty() {
                return Err(format!("info_department_sidebar_link_{idx}_incomplete"));
            }
        }
        checked += links.len();
    }
    Ok(Outcome::Passed(Some(checked)))
}

async fn run_info_news_wave3(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let channels = runtime
        .load_student_news_channels()
        .await
        .map_err(|e| format!("info_student_news_channels_failed: {e}"))?;
    let lmids: Vec<String> = channels
        .iter()
        .filter(|c| !c.id.trim().is_empty())
        .take(3)
        .map(|c| c.id.clone())
        .collect();
    if lmids.is_empty() {
        return Err("info_student_news_channels_empty".into());
    }
    let lmid_refs: Vec<&str> = lmids.iter().map(String::as_str).collect();
    let cols = runtime
        .load_info_student_main_columns(&lmid_refs)
        .await
        .map_err(|e| format!("info_student_main_columns_failed: {e}"))?;
    let mut checked = cols.len();
    if let Some(col) = cols.iter().find(|c| !c.id.trim().is_empty()) {
        let subcats = runtime
            .load_info_news_subcategories(&col.id)
            .await
            .map_err(|e| format!("info_news_subcategories_failed: {e}"))?;
        checked += subcats.len();
        if let Some(first) = subcats.iter().find(|s| !s.id.trim().is_empty()) {
            match runtime.load_info_news_subcategory_children(&first.id).await {
                Ok(children) => checked += children.len(),
                Err(e)
                    if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {}
                Err(e) => return Err(format!("info_news_subcategory_children_failed: {e}")),
            }
        }
        let depts = match runtime.load_info_subscribe_departments_by_column(&col.id).await {
            Ok(v) => v,
            Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
            {
                Vec::new()
            }
            Err(e) => return Err(format!("info_subscribe_departments_by_column_failed: {e}")),
        };
        checked += depts.len();
        if let Some(d) = depts.iter().find(|x| !x.id.trim().is_empty()) {
            match runtime.load_info_subscribe_columns_by_department(&d.id).await {
                Ok(sub_cols) => checked += sub_cols.len(),
                Err(e)
                    if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) => {}
                Err(e) => return Err(format!("info_subscribe_columns_by_department_failed: {e}")),
            }
        }
        let home = match runtime.load_info_home_news(&col.id).await {
            Ok(v) => v,
            Err(e) if is_expected_info_teacher_restriction(&e, runtime.last_raw_error()) =>
            {
                Vec::new()
            }
            Err(e) => return Err(format!("info_home_news_failed: {e}")),
        };
        let xxids: Vec<String> = home
            .iter()
            .filter(|n| !n.id.trim().is_empty())
            .take(3)
            .map(|n| n.id.clone())
            .collect();
        if !xxids.is_empty() {
            let refs: Vec<&str> = xxids.iter().map(String::as_str).collect();
            let focus = runtime
                .load_info_news_focus_status(&refs)
                .await
                .map_err(|e| format!("info_news_focus_status_failed: {e}"))?;
            let top = runtime
                .load_info_news_top_status(&refs)
                .await
                .map_err(|e| format!("info_news_top_status_failed: {e}"))?;
            checked += focus.len() + top.len();
        }
    }
    Ok(Outcome::Passed(Some(checked)))
}

async fn run_info_portal_wave3(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let apps = runtime
        .load_info_portal_apps(None, None, None, 1, 5)
        .await
        .map_err(|e| format!("info_portal_apps_failed: {e}"))?;
    let mut checked = 0usize;
    if let Some(app) = apps.iter().find(|a| !a.yyfw_id.trim().is_empty()) {
        let detail = runtime
            .load_info_portal_app_detail_info(&app.yyfw_id)
            .await
            .map_err(|e| format!("info_portal_app_detail_info_failed: {e}"))?;
        if detail.yyfw_id.trim().is_empty() {
            return Err("info_portal_app_detail_info_missing_id".into());
        }
        checked += 1;
    }
    let query = crate::info_service_hall::InfoServiceHallQuery {
        keyword: Some("成绩".to_owned()),
        ..Default::default()
    };
    let depts = runtime
        .load_info_service_departments_filtered(&query)
        .await
        .map_err(|e| format!("info_service_departments_filtered_failed: {e}"))?;
    if depts.is_empty() {
        return Err("info_service_departments_filtered_empty".into());
    }
    checked += depts.len();
    let counts = runtime
        .load_info_unified_search_counts_filtered("清华", None, None, None, None, None)
        .await
        .map_err(|e| format!("info_unified_search_counts_filtered_failed: {e}"))?;
    if counts.all_total == 0 {
        return Err("info_unified_search_counts_filtered_empty".into());
    }
    checked += counts.all_total as usize;
    Ok(Outcome::Passed(Some(checked)))
}


fn parse_hhmm_minutes(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let min: u32 = parts.next()?.parse().ok()?;
    if min >= 60 || hour > 24 || (hour == 24 && min > 0) {
        return None;
    }
    Some(hour * 60 + min)
}

fn is_full_day_range(start_time: &str, end_time: &str) -> bool {
    match (parse_hhmm_minutes(start_time), parse_hhmm_minutes(end_time)) {
        (Some(start), Some(end)) => end > start && (end - start) >= 23 * 60,
        _ => false,
    }
}

fn validate_sports_venue_period_availability(
    res: &super::SportsVenuePeriodAvailabilityResultDto,
) -> Result<usize, String> {
    if res.slots.is_empty() {
        return Err("sports_venue_period_availability_empty_slots".to_owned());
    }
    let mut discrete_ranges = 0usize;
    let mut saw_full_day_only = true;
    for (idx, slot) in res.slots.iter().enumerate() {
        if slot.current_date.trim().is_empty() {
            return Err(format!(
                "sports_venue_period_availability_slot_{idx}_missing_date"
            ));
        }
        for range in &slot.open_ranges {
            let start = range.start_time.trim();
            let end = range.end_time.trim();
            if start.is_empty() || end.is_empty() {
                return Err(format!(
                    "sports_venue_period_availability_slot_{idx}_empty_time_range"
                ));
            }
            if let (Some(s_min), Some(e_min)) =
                (parse_hhmm_minutes(start), parse_hhmm_minutes(end))
            {
                if e_min <= s_min {
                    return Err(format!(
                        "sports_venue_period_availability_slot_{idx}_invalid_time_order"
                    ));
                }
            }
            if !is_full_day_range(start, end) {
                saw_full_day_only = false;
            }
            discrete_ranges += 1;
        }
    }
    if discrete_ranges == 0 {
        return Err("sports_venue_period_availability_no_open_ranges".to_owned());
    }
    if discrete_ranges == 1 && saw_full_day_only {
        return Err("sports_venue_period_availability_single_24h_slot".to_owned());
    }
    if discrete_ranges < 2 {
        return Err("sports_venue_period_availability_not_split_into_discrete_slots".to_owned());
    }
    Ok(discrete_ranges)
}

fn validate_json_array_of_objects_with_title(
    label: &str,
    value: &serde_json::Value,
    expected_len: usize,
) -> Result<(), String> {
    let arr = value
        .as_array()
        .ok_or_else(|| format!("{label}_json_not_array"))?;
    if arr.len() != expected_len {
        return Err(format!("{label}_json_len_mismatch"));
    }
    for (idx, item) in arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("{label}_item_{idx}_json_not_object"))?;
        let title = obj
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if title.is_empty() {
            return Err(format!("{label}_item_{idx}_missing_title"));
        }
    }
    Ok(())
}

fn validate_info_workbench_previews(
    fav_news: &[crate::info_workbench::InfoWorkbenchNewsPreviewItem],
    sub_news: &[crate::info_workbench::InfoWorkbenchNewsPreviewItem],
    fav_ev_future: usize,
    fav_ev_past: usize,
    sub_events: &[crate::info_workbench::InfoWorkbenchEventPreviewItem],
) -> Result<usize, String> {
    let fav_news_json = serde_json::to_value(fav_news)
        .map_err(|e| format!("info_workbench_fav_news_json_invalid: {e}"))?;
    validate_json_array_of_objects_with_title(
        "info_workbench_fav_news",
        &fav_news_json,
        fav_news.len(),
    )?;
    for (idx, item) in fav_news.iter().enumerate() {
        if item.id.trim().is_empty()
            && item.favorite_id.trim().is_empty()
            && item.url.trim().is_empty()
        {
            return Err(format!("info_workbench_fav_news_item_{idx}_missing_ref"));
        }
    }

    let sub_news_json = serde_json::to_value(sub_news)
        .map_err(|e| format!("info_workbench_sub_news_json_invalid: {e}"))?;
    validate_json_array_of_objects_with_title(
        "info_workbench_sub_news",
        &sub_news_json,
        sub_news.len(),
    )?;
    for (idx, item) in sub_news.iter().enumerate() {
        if item.id.trim().is_empty() && item.url.trim().is_empty() {
            return Err(format!("info_workbench_sub_news_item_{idx}_missing_ref"));
        }
    }

    let sub_events_json = serde_json::to_value(sub_events)
        .map_err(|e| format!("info_workbench_sub_events_json_invalid: {e}"))?;
    validate_json_array_of_objects_with_title(
        "info_workbench_sub_events",
        &sub_events_json,
        sub_events.len(),
    )?;
    for (idx, item) in sub_events.iter().enumerate() {
        if item.id.trim().is_empty()
            && item.url.trim().is_empty()
            && item.start_time.trim().is_empty()
        {
            return Err(format!("info_workbench_sub_events_item_{idx}_missing_ref"));
        }
    }

    Ok(fav_news.len() + sub_news.len() + fav_ev_future + fav_ev_past + sub_events.len())
}

#[cfg(test)]
mod cli_validation_expanded_tests {
    use super::*;
    use crate::api::runtime::{
        SportsVenuePeriodAvailabilityResultDto, SportsVenuePeriodSlotDto, SportsVenueTimeRangeDto,
    };
    use crate::info_workbench::{InfoWorkbenchEventPreviewItem, InfoWorkbenchNewsPreviewItem};

    #[test]
    fn info_workbench_previews_counts_real_items_without_padding_and_validates_fields() {
        // Empty user state reports exact 0, not padded 5
        assert_eq!(
            validate_info_workbench_previews(&[], &[], 0, 0, &[]).expect("empty valid"),
            0
        );

        let fav_news = vec![InfoWorkbenchNewsPreviewItem {
            id: "xx01".to_owned(),
            favorite_id: String::new(),
            title: "重要通知".to_owned(),
            channel: "LM_ZYGG".to_owned(),
            source: "教务处".to_owned(),
            published_at: "2026-12-16".to_owned(),
            url: String::new(),
            is_top: false,
        }];
        let sub_events = vec![InfoWorkbenchEventPreviewItem {
            id: "ev01".to_owned(),
            title: "学术讲座".to_owned(),
            category: "讲座".to_owned(),
            department: "计算机系".to_owned(),
            location: "主楼".to_owned(),
            start_time: "2026-12-17 14:00".to_owned(),
            end_time: "2026-12-17 16:00".to_owned(),
            url: String::new(),
        }];
        assert_eq!(
            validate_info_workbench_previews(&fav_news, &[], 2, 1, &sub_events)
                .expect("non-empty valid"),
            5
        );

        // Missing title must fail
        let bad_news = vec![InfoWorkbenchNewsPreviewItem {
            id: "xx02".to_owned(),
            favorite_id: String::new(),
            title: "   ".to_owned(),
            channel: String::new(),
            source: String::new(),
            published_at: String::new(),
            url: String::new(),
            is_top: false,
        }];
        assert!(validate_info_workbench_previews(&bad_news, &[], 0, 0, &[]).is_err());
    }

    fn make_period_dto(
        slots: Vec<SportsVenuePeriodSlotDto>,
    ) -> SportsVenuePeriodAvailabilityResultDto {
        SportsVenuePeriodAvailabilityResultDto {
            scene_uuid: "sc1".to_owned(),
            site_uuid: "st1".to_owned(),
            slots,
            generated_at: "2026-12-16T00:00:00Z".to_owned(),
            source: "live".to_owned(),
            status: "ok".to_owned(),
            error: None,
        }
    }

    #[test]
    fn sports_venue_period_availability_rejects_empty_and_single_24h_slot() {
        assert!(validate_sports_venue_period_availability(&make_period_dto(vec![])).is_err());

        let all_day = make_period_dto(vec![SportsVenuePeriodSlotDto {
            current_date: "2026-12-17".to_owned(),
            available: true,
            open_ranges: vec![SportsVenueTimeRangeDto {
                start_time: "00:00".to_owned(),
                end_time: "24:00".to_owned(),
            }],
        }]);
        let err = validate_sports_venue_period_availability(&all_day).unwrap_err();
        assert!(err.contains("24h"));

        let single_slot = make_period_dto(vec![SportsVenuePeriodSlotDto {
            current_date: "2026-12-17".to_owned(),
            available: true,
            open_ranges: vec![SportsVenueTimeRangeDto {
                start_time: "08:00".to_owned(),
                end_time: "10:00".to_owned(),
            }],
        }]);
        assert!(validate_sports_venue_period_availability(&single_slot).is_err());

        let discrete = make_period_dto(vec![SportsVenuePeriodSlotDto {
            current_date: "2026-12-17".to_owned(),
            available: true,
            open_ranges: vec![
                SportsVenueTimeRangeDto {
                    start_time: "08:00".to_owned(),
                    end_time: "10:00".to_owned(),
                },
                SportsVenueTimeRangeDto {
                    start_time: "10:00".to_owned(),
                    end_time: "12:00".to_owned(),
                },
            ],
        }]);
        assert_eq!(
            validate_sports_venue_period_availability(&discrete).expect("discrete slots valid"),
            2
        );
    }
}
