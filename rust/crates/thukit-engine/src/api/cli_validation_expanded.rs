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
        dependencies: &["library_directory"],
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
];

pub(super) async fn run_expanded_read_case(
    runtime: &mut CampusRuntime,
    id: &str,
) -> Option<Result<Outcome, String>> {
    match id {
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
        _ => None,
    }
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
        .map_err(|_| "phonebook_top_units_failed".to_owned())?;
    let Some(first) = units.first() else {
        return Ok(Outcome::Skipped("phonebook_no_top_units"));
    };
    let subs = runtime
        .phonebook_sub_units(&first.name)
        .await
        .map_err(|_| "phonebook_sub_units_failed".to_owned())?;
    let sub_name = subs.first().map(|s| s.name.as_str());
    let entries = runtime
        .phonebook_entries_by_unit(&first.name, sub_name, None)
        .await
        .map_err(|_| "phonebook_list_by_unit_failed".to_owned())?;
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
        .map_err(|_| "ecollection_list_journals_failed".to_owned())?;
    let types = runtime
        .ecollection_database_types()
        .await
        .map_err(|_| "ecollection_database_types_failed".to_owned())?;
    let subjects = runtime
        .ecollection_database_subjects()
        .await
        .map_err(|_| "ecollection_database_subjects_failed".to_owned())?;
    let tools = runtime
        .ecollection_database_tools()
        .await
        .map_err(|_| "ecollection_database_tools_failed".to_owned())?;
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
        .map_err(|_| "ecollection_select_databases_failed".to_owned())?;
    let mut detail_checked = 0usize;
    if let Some(first) = dbs.items.iter().find(|d| !d.mmsid.trim().is_empty()) {
        let _detail = runtime
            .ecollection_database_detail(&first.mmsid)
            .await
            .map_err(|_| "ecollection_database_detail_failed".to_owned())?;
        let _count = runtime
            .ecollection_database_count(&first.mmsid)
            .await
            .map_err(|_| "ecollection_database_count_failed".to_owned())?;
        detail_checked = 2;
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
        .map_err(|_| "hall_calendar_failed".to_owned())?;
    let page = adapter
        .list_events_page(1)
        .await
        .map_err(|_| "hall_schedule_failed".to_owned())?;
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
            .map_err(|_| "hall_event_detail_failed".to_owned())?;
        detail_ok = 1;
    }
    Ok(Outcome::Passed(Some(
        cal.len() + page.events.len() + detail_ok,
    )))
}

async fn run_career_today_and_job_detail(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let now = campus_now();
    let today = now.format("%Y-%m-%d").to_string();
    let adapter = crate::career_read::CareerAdapter::new(runtime.identity.transport().clone());
    let today_fairs = adapter
        .list_talks_by_date(&today)
        .await
        .map_err(|_| "career_today_fairs_failed".to_owned())?;
    let tabs = adapter
        .fetch_job_post_tabs()
        .await
        .map_err(|_| "career_job_post_tabs_failed".to_owned())?;
    let jobs = adapter
        .list_jobs(1)
        .await
        .map_err(|_| "career_list_jobs_failed".to_owned())?;
    let mut detail_ok = 0usize;
    if let Some(first) = jobs.iter().find(|j| !j.id.trim().is_empty()) {
        let _detail = adapter
            .fetch_job_post_detail(&first.id)
            .await
            .map_err(|_| "career_job_post_detail_failed".to_owned())?;
        detail_ok = 1;
    }
    Ok(Outcome::Passed(Some(
        today_fairs.len() + tabs.len() + detail_ok,
    )))
}

async fn run_library_traffic_details(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter =
        crate::library_traffic_read::LibraryTrafficAdapter::new(runtime.identity.transport().clone());
    let snap = adapter
        .fetch_occupancy_snapshot()
        .await
        .map_err(|_| "library_traffic_snapshot_failed".to_owned())?;
    let seats = adapter
        .fetch_building_seats()
        .await
        .map_err(|_| "library_traffic_seat_overview_failed".to_owned())?;
    Ok(Outcome::Passed(Some(
        snap.buildings.len() + seats.len(),
    )))
}

async fn run_campus_bus_snapshots(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::campus_bus_read::CampusBusAdapter::with_transport(
        crate::campus_bus_read::OFFICIAL_CAMPUS_BUS_URL,
        crate::campus_bus_read::OFFICIAL_SURROUNDING_TRANSIT_URL,
        runtime.identity.transport().clone(),
    )
    .map_err(|_| "campus_bus_adapter_init_failed".to_owned())?;
    let live_or_fb = adapter.fetch_live_or_fallback().await;
    let builtin = crate::campus_bus_read::builtin_campus_bus_snapshot();
    if builtin.routes.is_empty() {
        return Err("campus_bus_builtin_empty".into());
    }
    Ok(Outcome::Passed(Some(
        live_or_fb.routes.len() + builtin.routes.len(),
    )))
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
                .map_err(|_| "logistics_login_failed".to_owned())?;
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
        .map_err(|_| "logistics_restaurants_failed".to_owned())?;
    let rules = runtime
        .logistics_dining_rules(&token)
        .await
        .map_err(|_| "logistics_dining_rules_failed".to_owned())?;
    let _order_num = runtime
        .logistics_dining_order_num(&token)
        .await
        .map_err(|_| "logistics_dining_order_num_failed".to_owned())?;
    let dining_orders = runtime
        .logistics_dining_orders(&token)
        .await
        .map_err(|_| "logistics_dining_orders_failed".to_owned())?;
    let hotels = runtime
        .logistics_hotels(&token)
        .await
        .map_err(|_| "logistics_hotels_failed".to_owned())?;
    let hotel_orders = runtime
        .logistics_hotel_orders(&token)
        .await
        .map_err(|_| "logistics_hotel_orders_failed".to_owned())?;
    let repairs = runtime
        .logistics_repairs(&token, Some(1), Some(10))
        .await
        .map_err(|_| "logistics_repairs_failed".to_owned())?;
    let repair_orders = runtime
        .logistics_repair_orders(&token)
        .await
        .map_err(|_| "logistics_repair_orders_failed".to_owned())?;
    let mut detail_ok = 0usize;
    if let Some(first) = repairs.items.first() {
        if !first.id.trim().is_empty() {
            let _detail = runtime
                .logistics_repair_detail(&token, &first.id)
                .await
                .map_err(|_| "logistics_repair_detail_failed".to_owned())?;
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

async fn run_info_workbench_extended(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let (fav_apps, common_apps) = runtime
        .load_info_workbench_apps()
        .await
        .map_err(|_| "info_workbench_apps_failed".to_owned())?;
    let todos_more = runtime
        .load_info_workbench_todos_more()
        .await
        .map_err(|_| "info_workbench_todos_more_failed".to_owned())?;
    let todos_done = runtime
        .load_info_workbench_todos_done(1)
        .await
        .map_err(|_| "info_workbench_todos_done_failed".to_owned())?;
    let fav_depts = runtime
        .load_info_workbench_favorite_departments()
        .await
        .map_err(|_| "info_workbench_favorite_departments_failed".to_owned())?;
    let mut msg_detail_ok = 0usize;
    if let Ok(msgs) = runtime.load_info_portal_messages(false, 1).await {
        if let Some(first) = msgs.items.iter().find(|m| !m.id.trim().is_empty()) {
            let _detail = runtime
                .load_info_portal_message_detail(&first.id)
                .await
                .map_err(|_| "info_portal_message_detail_failed".to_owned())?;
            msg_detail_ok = 1;
        }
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

    let searched = runtime
        .search_info_events("清华", "all", 1)
        .await
        .map_err(|_| "search_info_events_failed".to_owned())?;
    let day_events = runtime
        .load_info_events_day(&today)
        .await
        .map_err(|_| "info_events_day_failed".to_owned())?;
    let fav_events = runtime
        .load_info_favorite_events(false, 1)
        .await
        .map_err(|_| "info_favorite_events_failed".to_owned())?;
    let fav_day = runtime
        .load_info_favorite_events_by_day(&today)
        .await
        .map_err(|_| "info_favorite_events_by_day_failed".to_owned())?;
    let fav_month = runtime
        .load_info_favorite_events_by_month(&month)
        .await
        .map_err(|_| "info_favorite_events_by_month_failed".to_owned())?;
    let sub_events = runtime
        .load_info_subscribed_events(false, 1)
        .await
        .map_err(|_| "info_subscribed_events_failed".to_owned())?;
    let sub_rules = runtime
        .load_info_event_subscription_rules()
        .await
        .map_err(|_| "info_event_subscription_rules_failed".to_owned())?;

    let sample_event = searched
        .groups
        .iter()
        .flat_map(|g| g.events.iter())
        .find(|e| !e.id.trim().is_empty())
        .or_else(|| day_events.iter().find(|e| !e.id.trim().is_empty()));

    let mut sample_checks = 0usize;
    if let Some(ev) = sample_event {
        let _detail = runtime
            .load_info_event_detail(&ev.id)
            .await
            .map_err(|_| "info_event_detail_failed".to_owned())?;
        let _summaries = runtime
            .load_info_event_summaries(&[ev.id.clone()])
            .await
            .map_err(|_| "info_event_summaries_failed".to_owned())?;
        let _is_like = runtime
            .check_info_event_is_like(&ev.id)
            .await
            .map_err(|_| "info_event_is_like_failed".to_owned())?;
        let ics = runtime.export_info_event_ics(ev);
        if !ics.contains("BEGIN:VCALENDAR") {
            return Err("export_info_event_ics_invalid".into());
        }
        sample_checks = 4;
    }

    Ok(Outcome::Passed(Some(
        searched.groups.len()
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
        .map_err(|_| "info_portal_app_filters_failed".to_owned())?;
    let searched = runtime
        .search_info_portal_apps("选课", 1)
        .await
        .map_err(|_| "search_info_portal_apps_failed".to_owned())?;
    let suggestions = runtime
        .load_info_search_suggestions(Some("选课"))
        .await
        .map_err(|_| "info_search_suggestions_failed".to_owned())?;
    let page_apps = runtime
        .load_info_portal_apps(None, None, None, 1, 20)
        .await
        .map_err(|_| "info_portal_apps_failed".to_owned())?;
    let suggested = runtime
        .load_info_portal_suggested_apps()
        .await
        .map_err(|_| "info_portal_suggested_apps_failed".to_owned())?;
    let fav_ids = runtime
        .load_info_portal_self_favorite_app_ids()
        .await
        .map_err(|_| "info_portal_self_favorite_app_ids_failed".to_owned())?;
    let history = runtime
        .load_info_portal_search_history()
        .await
        .map_err(|_| "info_portal_search_history_failed".to_owned())?;
    let liked = runtime
        .load_info_self_liked_apps()
        .await
        .map_err(|_| "info_self_liked_apps_failed".to_owned())?;
    let fav_grouped = runtime
        .load_info_favorite_apps_grouped()
        .await
        .map_err(|_| "info_favorite_apps_grouped_failed".to_owned())?;
    let menu_list = runtime
        .load_info_portal_app_menu_list()
        .await
        .map_err(|_| "info_portal_app_menu_list_failed".to_owned())?;
    let personal_apps = runtime
        .search_info_personal_apps("选课")
        .await
        .map_err(|_| "info_search_personal_apps_failed".to_owned())?;
    let personal_depts = runtime
        .search_info_personal_favorite_departments("教")
        .await
        .map_err(|_| "info_search_personal_favorite_departments_failed".to_owned())?;
    let unified = runtime
        .search_info_unified("清华", 1, 10)
        .await
        .map_err(|_| "info_unified_search_failed".to_owned())?;

    let mut extra_checks = 0usize;
    if let Some(app) = page_apps
        .iter()
        .chain(searched.iter())
        .find(|a| !a.yyfw_id.trim().is_empty())
    {
        let _desc = runtime
            .load_info_portal_app_description(&app.yyfw_id)
            .await
            .map_err(|_| "info_portal_app_description_failed".to_owned())?;
        extra_checks += 1;
    }
    if let Some(dept) = filters.departments.iter().find(|d| !d.code.trim().is_empty()) {
        let _hot = runtime
            .load_info_dept_hot_apps(&dept.code)
            .await
            .map_err(|_| "info_dept_hot_apps_failed".to_owned())?;
        extra_checks += 1;
    }
    if let Some(cat) = filters.categories.iter().find(|c| !c.code.trim().is_empty()) {
        let _subs = runtime
            .load_info_portal_app_subcategories(&cat.code)
            .await
            .map_err(|_| "info_portal_app_subcategories_failed".to_owned())?;
        let _depts = runtime
            .load_info_portal_app_departments_by_category(&cat.code)
            .await
            .map_err(|_| "info_portal_app_departments_by_category_failed".to_owned())?;
        extra_checks += 2;
    }

    Ok(Outcome::Passed(Some(
        searched.len()
            + suggestions.frequent_apps.len()
            + page_apps.len()
            + suggested.len()
            + fav_ids.len()
            + history.entries.len()
            + liked.len()
            + fav_grouped.len()
            + menu_list.len()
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
        .map_err(|_| "student_news_channels_failed".to_owned())?;
    let lmid = channels
        .iter()
        .find(|c| !c.id.trim().is_empty())
        .map(|c| c.id.as_str())
        .unwrap_or("1");
    let depts = runtime
        .load_info_news_departments(lmid)
        .await
        .map_err(|_| "info_news_departments_failed".to_owned())?;
    let subcats = runtime
        .load_info_news_subcategories(lmid)
        .await
        .map_err(|_| "info_news_subcategories_failed".to_owned())?;
    let banner = runtime
        .load_info_news_banner(None)
        .await
        .map_err(|_| "info_news_banner_failed".to_owned())?;
    let recent = runtime
        .load_info_recent_news("1", 1, 10)
        .await
        .map_err(|_| "info_recent_news_failed".to_owned())?;
    let mut summary_count = 0usize;
    let sample_ids: Vec<&str> = recent
        .items
        .iter()
        .filter(|n| !n.id.trim().is_empty())
        .take(3)
        .map(|n| n.id.as_str())
        .collect();
    if !sample_ids.is_empty() {
        let summaries = runtime
            .load_info_news_summaries(&sample_ids)
            .await
            .map_err(|_| "info_news_summaries_failed".to_owned())?;
        summary_count = summaries.len();
    }
    Ok(Outcome::Passed(Some(
        channels.len() + depts.len() + subcats.len() + banner.len() + recent.items.len() + summary_count,
    )))
}

async fn run_info_service_hall_extended(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let init_codes = runtime
        .load_info_service_hall_init_codes()
        .await
        .map_err(|_| "info_service_hall_init_codes_failed".to_owned())?;
    let common_list = runtime
        .load_info_service_hall_common_list()
        .await
        .map_err(|_| "info_service_hall_common_list_failed".to_owned())?;
    let fav_list = runtime
        .load_info_service_hall_favorites_list()
        .await
        .map_err(|_| "info_service_hall_favorites_list_failed".to_owned())?;
    let tips = runtime
        .load_info_service_search_tips("成绩")
        .await
        .map_err(|_| "info_service_search_tips_failed".to_owned())?;
    let service_depts = runtime
        .load_info_service_departments()
        .await
        .map_err(|_| "info_service_departments_failed".to_owned())?;
    let notices = runtime
        .load_info_service_hall_notices()
        .await
        .map_err(|_| "info_service_hall_notices_failed".to_owned())?;
    let common_services = runtime
        .load_info_common_services_list()
        .await
        .map_err(|_| "info_common_services_list_failed".to_owned())?;
    let search_hall = runtime
        .search_info_service_hall("成绩", 1, 10)
        .await
        .map_err(|_| "info_service_hall_search_failed".to_owned())?;
    let search_dept_items = runtime
        .search_department_service_items("成绩")
        .await
        .map_err(|_| "search_info_department_service_items_failed".to_owned())?;

    let mut detail_checks = 0usize;
    if let Some(item) = common_list
        .iter()
        .chain(search_hall.items.iter())
        .find(|i| !i.sxid.trim().is_empty())
    {
        let _detail = runtime
            .load_info_service_hall_detail(&item.sxid)
            .await
            .map_err(|_| "info_service_hall_detail_failed".to_owned())?;
        detail_checks += 1;
    }
    if let Some(dept) = service_depts.iter().find(|d| !d.code.trim().is_empty()) {
        let _name = runtime
            .load_info_service_department_name(&dept.code)
            .await
            .map_err(|_| "info_service_department_name_failed".to_owned())?;
        detail_checks += 1;
    }

    let units = runtime
        .load_department_guide_units()
        .await
        .unwrap_or_default();
    let dir = runtime
        .load_info_department_directory()
        .await
        .unwrap_or_default();
    let unit_code = units
        .iter()
        .find(|u| !u.code.trim().is_empty())
        .map(|u| u.code.clone())
        .or_else(|| {
            dir.iter()
                .find(|d| !d.code.trim().is_empty())
                .map(|d| d.code.clone())
        });
    if let Some(code) = unit_code {
        let _pb = runtime
            .load_department_phonebook(&code)
            .await
            .map_err(|_| "department_phonebook_failed".to_owned())?;
        let _svc = runtime
            .load_department_service_items(&code)
            .await
            .map_err(|_| "info_department_service_items_failed".to_owned())?;
        let _info = runtime
            .load_info_department_info(&code)
            .await
            .map_err(|_| "info_department_info_failed".to_owned())?;
        let _rot = runtime
            .load_info_department_rotations(&code)
            .await
            .map_err(|_| "info_department_rotations_failed".to_owned())?;
        let _cols = runtime
            .load_info_department_columns(&code)
            .await
            .map_err(|_| "info_department_columns_failed".to_owned())?;
        let _is_fav = runtime
            .load_info_department_is_favorite(&code)
            .await
            .map_err(|_| "info_department_is_favorite_failed".to_owned())?;
        detail_checks += 6;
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
        .map_err(|_| "graduate_english_transcript_failed".to_owned())?;
    Ok(Outcome::Passed(Some(report.courses.len())))
}

async fn run_academic_student_photos(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let photo = runtime
        .load_student_photo_bytes()
        .await
        .map_err(|_| "info_student_photo_bytes_failed".to_owned())?;
    let ic = runtime
        .load_info_ic_card_picture_bytes()
        .await
        .map_err(|_| "info_ic_card_picture_bytes_failed".to_owned())?;
    Ok(Outcome::Passed(Some(photo.bytes.len() + ic.len())))
}

async fn run_academic_training_and_graduation(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let mut ok_count = 0usize;
    let plan = runtime
        .load_major_training_plan()
        .await
        .map_err(|_| "info_major_training_plan_failed".to_owned())?;
    ok_count += plan.sections.len() + 1;
    let _review = runtime
        .load_thesis_review_status()
        .await
        .map_err(|_| "info_thesis_review_status_failed".to_owned())?;
    ok_count += 1;
    let _defense = runtime
        .load_thesis_defense_info()
        .await
        .map_err(|_| "info_thesis_defense_info_failed".to_owned())?;
    ok_count += 1;
    let _pre = runtime
        .load_graduation_pre_apply_status()
        .await
        .map_err(|_| "info_graduation_pre_apply_status_failed".to_owned())?;
    ok_count += 1;
    let _clear = runtime
        .load_graduation_clearance_status()
        .await
        .map_err(|_| "info_graduation_clearance_status_failed".to_owned())?;
    ok_count += 1;
    Ok(Outcome::Passed(Some(ok_count)))
}

async fn run_academic_self_print_pdf(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let apps = runtime
        .load_self_print_applications("transcript")
        .await
        .map_err(|_| "self_print_applications_failed".to_owned())?;
    let Some(completed) = apps
        .iter()
        .find(|a| !a.id.trim().is_empty() && a.download_path.is_some())
    else {
        return Ok(Outcome::Skipped("self_print_no_completed_record"));
    };
    let bytes = runtime
        .download_self_print_transcript_pdf(&completed.id)
        .await
        .map_err(|_| "download_self_print_transcript_pdf_failed".to_owned())?;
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
        .map_err(|_| "bank_graduate_income_summary_failed".to_owned())?;
    Ok(Outcome::Passed(Some(summary.items.len())))
}

// ===========================================================================
// 5. Core Business Gap-Fillers
// ===========================================================================

async fn run_registrar_semester_schedule(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let sched = runtime
        .load_semester_schedule()
        .await
        .map_err(|_| "registrar_semester_schedule_failed".to_owned())?;
    validation_scope::require_live_validation_result(
        &sched.source,
        &sched.status,
    )?;
    Ok(Outcome::Passed(Some(sched.events.len())))
}

async fn run_registrar_exam_course(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let sched = runtime
        .load_semester_schedule()
        .await
        .map_err(|_| "registrar_exam_course_schedule_failed".to_owned())?;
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
        .map_err(|_| "registrar_exam_course_failed".to_owned())?;
    Ok(Outcome::Passed(Some(report.exams.len())))
}

async fn run_library_floors_and_sections(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let dir = runtime
        .load_library_area_tree()
        .await
        .map_err(|_| "library_directory_for_floors_failed".to_owned())?;
    let Some(first_lib) = dir.areas.first() else {
        return Ok(Outcome::Skipped("library_no_libraries"));
    };
    let floors = runtime
        .load_library_floors(first_lib.id)
        .await
        .map_err(|_| "library_floors_failed".to_owned())?;
    let mut section_count = 0usize;
    if let Some(first_floor) = floors.areas.first() {
        let sections = runtime
            .load_library_sections_for_day(first_floor.id, 0)
            .await
            .map_err(|_| "library_sections_failed".to_owned())?;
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
        .search_thos_services(filter, false)
        .await
        .map_err(|_| "search_thos_services_failed".to_owned())?;
    Ok(Outcome::Passed(Some(items.items.len())))
}

async fn run_course_selection_wish_list(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let list = runtime
        .load_course_selection_wish_list(None)
        .await
        .map_err(|_| "course_selection_wish_list_failed".to_owned())?;
    Ok(Outcome::Passed(Some(list.courses.len())))
}

async fn run_sports_venue_period_availability(
    runtime: &mut CampusRuntime,
) -> Result<Outcome, String> {
    let tomorrow = (campus_now().date_naive() + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let mut last_err = None;
    for (gym_id, item_id) in super::SPORTS_VENUE_SAMPLES {
        match runtime
            .load_sports_venue_period_availability(
                (*gym_id).to_owned(),
                (*item_id).to_owned(),
                "0".to_owned(),
                tomorrow.clone(),
                tomorrow.clone(),
                "08:00".to_owned(),
                "22:00".to_owned(),
            )
            .await
        {
            Ok(res) => return Ok(Outcome::Passed(Some(res.slots.len()))),
            Err(e) => last_err = Some(e),
        }
    }
    let _ = last_err;
    Err("sports_venue_period_availability_failed".to_owned())
}

async fn run_cloud_sync_diff(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let tmp_dir = std::env::temp_dir().join(format!("thukit_sync_diff_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&tmp_dir).map_err(|_| "cloud_sync_diff_mkdir_failed".to_owned())?;
    let res = runtime
        .inspect_cloud_sync_diff(tmp_dir.to_string_lossy().into_owned(), None)
        .await
        .map_err(|_| "cloud_sync_diff_failed".to_owned());
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let report = res?;
    Ok(Outcome::Passed(Some(report.files.len())))
}
