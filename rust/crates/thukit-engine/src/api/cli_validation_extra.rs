//! Extra automated live validation cases for public read-only campus adapters.
//!
//! Designed to be included as a sibling submodule inside `cli_validation.rs` via:
//! ```ignore
//! #[path = "cli_validation_extra.rs"]
//! mod cli_validation_extra;
//! ```

use super::{CampusRuntime, CheckSpec, Outcome};
use chrono::{FixedOffset, Utc};

/// Additional public read-only validation cases (no campus login required).
pub const EXTRA_CHECKS: &[CheckSpec] = &[
    CheckSpec {
        id: "hall_events",
        service: "hall",
        label: "新清华学堂近期演出活动（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "career_fairs",
        service: "career",
        label: "学生职业发展中心近期宣讲会与岗位检索（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "library_traffic",
        service: "library",
        label: "图书馆实时在馆人数（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "discover_lib_scopes",
        service: "library",
        label: "水木搜索检索范围列表（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "cloud_server_info",
        service: "cloud",
        label: "清华云盘服务端公开信息（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "campus_bus",
        service: "campus",
        label: "校园班车与周边交通公开信息（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "sports_venue_credit",
        service: "sports",
        label: "新版体育场馆用户信用分（认证只读）",
        dependencies: &["sports_resources"],
    },
    CheckSpec {
        id: "sports_venue_history",
        service: "sports",
        label: "新版体育场馆历史预约记录（认证只读）",
        dependencies: &["sports_resources"],
    },
    CheckSpec {
        id: "program_full_plan",
        service: "program",
        label: "研究生完整培养方案（认证只读）",
        dependencies: &["program_completion"],
    },
    CheckSpec {
        id: "hall_top_events",
        service: "hall",
        label: "新清华学堂精选演出/讲座排行（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "career_calendar_and_tabs",
        service: "career",
        label: "就业中心宣讲日历与招聘栏目（公开只读）",
        dependencies: &[],
    },
    CheckSpec {
        id: "sports_captcha_image",
        service: "sports",
        label: "体育场馆预约图形验证码只读拉取（认证只读）",
        dependencies: &["sports_resources"],
    },
];

/// Returns the static slice of extra public read-only validation [`CheckSpec`]s.
pub(crate) fn extra_case_specs() -> &'static [CheckSpec] {
    EXTRA_CHECKS
}

/// Executes an extra validation case by `id`, returning `None` if `id` is not
/// owned by this module so `cli_validation::execute_case` can fall through.
pub(super) async fn run_extra_case(
    runtime: &mut CampusRuntime,
    id: &str,
) -> Option<Result<Outcome, String>> {
    match id {
        "hall_events" => Some(run_hall_events(runtime).await),
        "career_fairs" => Some(run_career_fairs(runtime).await),
        "library_traffic" => Some(run_library_traffic(runtime).await),
        "discover_lib_scopes" => Some(run_discover_lib_scopes(runtime).await),
        "cloud_server_info" => Some(run_cloud_server_info(runtime).await),
        "campus_bus" => Some(run_campus_bus(runtime).await),
        "sports_venue_credit" => Some(run_sports_venue_credit(runtime).await),
        "sports_venue_history" => Some(run_sports_venue_history(runtime).await),
        "program_full_plan" => Some(run_program_full_plan(runtime).await),
        "hall_top_events" => Some(run_hall_top_events(runtime).await),
        "career_calendar_and_tabs" => Some(run_career_calendar_and_tabs(runtime).await),
        "sports_captcha_image" => Some(run_sports_captcha_image(runtime).await),
        _ => None,
    }
}

async fn run_hall_events(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::hall_read::HallAdapter::new(runtime.identity.transport().clone());
    let page = adapter
        .list_events_page(1)
        .await
        .map_err(hall_error_code)?;
    if page.events.is_empty() {
        return Err("hall_events_empty".into());
    }
    Ok(Outcome::Passed(Some(page.events.len())))
}

async fn run_career_fairs(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::career_read::CareerAdapter::new(runtime.identity.transport().clone());
    let beijing = FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset");
    let now = Utc::now().with_timezone(&beijing);
    let today = now.format("%Y%m%d").to_string();

    // Fetch talk calendar first so we sample real dates with talks in the current/recent 30-day
    // window instead of hard-coding only today (which often has 0 talks on weekends/holidays).
    let calendar = adapter
        .list_talk_calendar()
        .await
        .map_err(career_error_code)?;
    let mut candidate_dates: Vec<String> = calendar
        .iter()
        .map(|d| d.date.replace('-', "").trim().to_owned())
        .filter(|d| d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()))
        .take(3)
        .collect();
    if candidate_dates.is_empty() {
        candidate_dates.push(today);
    }

    let mut talks_total = 0usize;
    for date in &candidate_dates {
        let talks = adapter
            .list_talks_by_date(date)
            .await
            .map_err(career_error_code)?;
        for (idx, talk) in talks.iter().enumerate() {
            if talk.title.trim().is_empty() {
                return Err(format!("career_fair_{date}_{idx}_missing_title"));
            }
        }
        talks_total += talks.len();
        if talks_total > 0 {
            break;
        }
    }

    // Also cover `CampusRuntime::search_career_jobs` on page 1.
    let jobs = runtime
        .search_career_jobs(None, None, None, None, None, 1)
        .await
        .map_err(|e| format!("career_search_jobs_failed: {e}"))?;
    for (idx, job) in jobs.jobs.iter().enumerate() {
        if job.title.trim().is_empty() {
            return Err(format!("career_search_job_{idx}_missing_title"));
        }
    }
    let total = talks_total + calendar.len() + jobs.jobs.len();
    if jobs.jobs.is_empty() && talks_total == 0 {
        return Err("career_fairs_and_jobs_empty".into());
    }
    Ok(Outcome::Passed(Some(total)))
}

async fn run_library_traffic(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter =
        crate::library_traffic_read::LibraryTrafficAdapter::new(runtime.identity.transport().clone());
    let snapshot = adapter
        .fetch_occupancy_snapshot()
        .await
        .map_err(library_traffic_error_code)?;
    if snapshot.buildings.is_empty() {
        return Err("library_traffic_buildings_empty".into());
    }
    Ok(Outcome::Passed(Some(snapshot.buildings.len())))
}

async fn run_discover_lib_scopes(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::discover_lib_read::DiscoverLibAdapter::with_transport(
        runtime.identity.transport().clone(),
        crate::discover_lib_read::DISCOVER_LIB_BASE_URL,
    )
    .map_err(discover_lib_error_code)?;
    let scopes = adapter
        .list_scopes()
        .await
        .map_err(discover_lib_error_code)?;
    if scopes.is_empty() {
        return Err("discover_lib_scopes_empty".into());
    }
    Ok(Outcome::Passed(Some(scopes.len())))
}

async fn run_cloud_server_info(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::cloud_read::CloudAdapter::with_transport(
        runtime.identity.transport().clone(),
        crate::cloud_read::CLOUD_BASE_URL,
        crate::cloud_read::CloudAuth::Anonymous,
    )
    .map_err(cloud_error_code)?;
    let info = adapter.server_info().await.map_err(cloud_error_code)?;
    if info.version.trim().is_empty() {
        return Err("cloud_server_info_empty_version".into());
    }
    Ok(Outcome::Passed(Some(info.features.len())))
}

fn hall_error_code(err: crate::hall_read::HallAdapterError) -> String {
    use crate::hall_read::HallAdapterError;
    match err {
        HallAdapterError::InvalidInput(_) => "hall_events_input",
        HallAdapterError::Transport(_) => "hall_events_network",
        HallAdapterError::Json(_) => "hall_events_json",
        HallAdapterError::UnexpectedResponseCode { .. } => "hall_events_status",
        HallAdapterError::Parse(_) => "hall_events_parse",
    }
    .to_owned()
}

fn career_error_code(err: crate::career_read::CareerAdapterError) -> String {
    use crate::career_read::CareerAdapterError;
    match err {
        CareerAdapterError::InvalidInput(_) => "career_fairs_input",
        CareerAdapterError::Transport(_) => "career_fairs_network",
        CareerAdapterError::Parse(_) => "career_fairs_parse",
    }
    .to_owned()
}

fn library_traffic_error_code(err: crate::library_traffic_read::LibraryTrafficError) -> String {
    use crate::library_traffic_read::LibraryTrafficError;
    match err {
        LibraryTrafficError::Transport(_) => "library_traffic_network",
        LibraryTrafficError::Json(_) => "library_traffic_json",
        LibraryTrafficError::Parse(_) => "library_traffic_parse",
    }
    .to_owned()
}

fn discover_lib_error_code(err: crate::discover_lib_read::DiscoverLibError) -> String {
    use crate::discover_lib_read::DiscoverLibError;
    match err {
        DiscoverLibError::InvalidBaseUrl(_) => "discover_lib_config",
        DiscoverLibError::InvalidInput(_) => "discover_lib_input",
        DiscoverLibError::Transport(_) => "discover_lib_network",
        DiscoverLibError::HttpStatus { .. } => "discover_lib_http",
        DiscoverLibError::SessionExpired => "discover_lib_auth_required",
        DiscoverLibError::ApiError { .. } => "discover_lib_api",
        DiscoverLibError::ResponseTooLarge => "discover_lib_size",
        DiscoverLibError::Decompress(_) => "discover_lib_decompress",
        DiscoverLibError::Parse(_) => "discover_lib_parse",
    }
    .to_owned()
}

fn cloud_error_code(err: crate::cloud_read::CloudAdapterError) -> String {
    use crate::cloud_read::CloudAdapterError;
    match err {
        CloudAdapterError::InvalidBaseUrl(_) => "cloud_config",
        CloudAdapterError::InvalidInput(_) => "cloud_input",
        CloudAdapterError::Transport(_) => "cloud_network",
        CloudAdapterError::Unauthorized => "cloud_auth_required",
        CloudAdapterError::NotFound { .. } => "cloud_not_found",
        CloudAdapterError::HttpStatus { .. } => "cloud_http",
        CloudAdapterError::ResponseTooLarge => "cloud_size",
        CloudAdapterError::Parse(_) => "cloud_parse",
    }
    .to_owned()
}

async fn run_campus_bus(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::campus_bus_read::CampusBusAdapter::with_transport(
        crate::campus_bus_read::OFFICIAL_CAMPUS_BUS_URL,
        crate::campus_bus_read::OFFICIAL_SURROUNDING_TRANSIT_URL,
        runtime.identity.transport().clone(),
    )
    .map_err(|_| "campus_bus_config".to_owned())?;
    let snap = adapter
        .fetch_live_info()
        .await
        .map_err(|_| "campus_bus_read_failed".to_owned())?;
    if snap.is_fallback || snap.routes.is_empty() {
        return Err("campus_bus_routes_empty".into());
    }
    Ok(Outcome::Passed(Some(snap.routes.len())))
}

async fn run_sports_venue_credit(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let res = runtime
        .load_sports_venue_credit(1, 10)
        .await
        .map_err(|err| format!("sports_venue_credit_failed: {err}"))?;
    if res.page_num != 1 || res.page_size != 10 {
        return Err("sports_venue_credit_invalid_pagination".into());
    }
    Ok(Outcome::Passed(Some(res.records.len())))
}

async fn run_sports_venue_history(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let beijing = FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset");
    let year = Utc::now().with_timezone(&beijing).format("%Y").to_string();
    let start = format!("{year}-01-01");
    let end = format!("{year}-12-31");
    let res = runtime
        .load_sports_venue_history(year, start, end, 1, 10)
        .await
        .map_err(|err| format!("sports_venue_history_failed: {err}"))?;
    validate_sports_venue_history_dto(&res.records)?;
    Ok(Outcome::Passed(Some(res.records.len())))
}

async fn run_program_full_plan(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    let res = runtime
        .load_graduate_full_plan()
        .await
        .map_err(|err| format!("program_full_plan_failed: {err}"))?;
    let set_count = validate_program_full_plan(&res.plan.course_sets)?;
    Ok(Outcome::Passed(Some(set_count)))
}

async fn run_hall_top_events(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::hall_read::HallAdapter::new(runtime.identity.transport().clone());
    let perf = adapter
        .list_top_events(crate::hall_read::HallChannel::Performance, 5)
        .await
        .map_err(hall_error_code)?;
    let lect = adapter
        .list_top_events(crate::hall_read::HallChannel::Lecture, 5)
        .await
        .map_err(hall_error_code)?;
    if perf.is_empty() && lect.is_empty() {
        return Err("hall_top_events_empty".into());
    }
    Ok(Outcome::Passed(Some(perf.len() + lect.len())))
}

async fn run_career_calendar_and_tabs(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::career_read::CareerAdapter::new(runtime.identity.transport().clone());
    let cal = adapter
        .list_talk_calendar()
        .await
        .map_err(career_error_code)?;
    let tabs = adapter
        .fetch_job_post_tabs()
        .await
        .map_err(career_error_code)?;
    if tabs.is_empty() {
        return Err("career_job_post_tabs_empty".into());
    }
    Ok(Outcome::Passed(Some(cal.len() + tabs.len())))
}

async fn run_sports_captcha_image(runtime: &mut CampusRuntime) -> Result<Outcome, String> {
    match runtime.load_sports_captcha().await {
        Ok(captcha) => {
            if captcha.bytes.len() < 32 {
                return Err("sports_captcha_bytes_too_small".into());
            }
            Ok(Outcome::Passed(Some(captcha.bytes.len())))
        }
        Err(e) if e.contains("sports_write_http") => {
            // Legacy 50.tsinghua.edu.cn/Kaptcha.jpg redirects off-mapping over WebVPN.
            Ok(Outcome::Skipped("sports_legacy_captcha_redirected"))
        }
        Err(e) => Err(format!("sports_captcha_failed: {e}")),
    }
}


fn validate_sports_venue_history_dto(
    records: &[super::SportsVenueHistoryRecordDto],
) -> Result<(), String> {
    for (idx, record) in records.iter().enumerate() {
        if record.resv_time.trim().is_empty() {
            return Err(format!("sports_venue_history_record_{idx}_missing_time"));
        }
        let has_venue_name = !record.scene_name.trim().is_empty()
            || record.site_names.iter().any(|name| !name.trim().is_empty());
        if !has_venue_name {
            return Err(format!("sports_venue_history_record_{idx}_missing_venue"));
        }
        if record.status.trim().is_empty() {
            return Err(format!("sports_venue_history_record_{idx}_missing_status"));
        }
    }
    Ok(())
}

#[cfg(test)]
fn validate_sports_venue_history(
    records: &[crate::sports_read::VenueHistoryRecord],
) -> Result<(), String> {
    for (idx, record) in records.iter().enumerate() {
        if record.resv_time.trim().is_empty() {
            return Err(format!("sports_venue_history_record_{idx}_missing_time"));
        }
        let has_venue_name = !record.scene_name.trim().is_empty()
            || record.site_names.iter().any(|name| !name.trim().is_empty());
        if !has_venue_name {
            return Err(format!("sports_venue_history_record_{idx}_missing_venue"));
        }
        if record.status.trim().is_empty() {
            return Err(format!("sports_venue_history_record_{idx}_missing_status"));
        }
    }
    Ok(())
}

fn validate_program_full_plan(
    course_sets: &[crate::program_read::CourseSetFull],
) -> Result<usize, String> {
    if course_sets.is_empty() {
        return Err("program_full_plan_course_sets_empty".to_owned());
    }
    let mut total_courses = 0usize;
    for (set_idx, set) in course_sets.iter().enumerate() {
        if set.name.trim().is_empty() {
            return Err(format!("program_full_plan_set_{set_idx}_missing_name"));
        }
        for (course_idx, course) in set.courses.iter().enumerate() {
            if course.course_id.trim().is_empty() {
                return Err(format!(
                    "program_full_plan_set_{set_idx}_course_{course_idx}_missing_id"
                ));
            }
            if course.name.trim().is_empty() {
                return Err(format!(
                    "program_full_plan_set_{set_idx}_course_{course_idx}_missing_name"
                ));
            }
            if !course.credit.is_finite() || course.credit < 0.0 {
                return Err(format!(
                    "program_full_plan_set_{set_idx}_course_{course_idx}_invalid_credit"
                ));
            }
            total_courses += 1;
        }
    }
    if total_courses == 0 {
        return Err("program_full_plan_no_courses".to_owned());
    }
    Ok(course_sets.len())
}

#[cfg(test)]
mod cli_validation_extra_tests {
    use super::*;
    use crate::program_read::{CourseFull, CourseSetFull, CourseSetKind};
    use crate::sports_read::VenueHistoryRecord;

    #[test]
    fn program_full_plan_requires_non_empty_course_sets_and_valid_core_fields() {
        assert!(validate_program_full_plan(&[]).is_err());

        let empty_courses = vec![CourseSetFull {
            name: "公共必修课".to_owned(),
            kind: CourseSetKind::Compulsory,
            courses: Vec::new(),
        }];
        assert!(validate_program_full_plan(&empty_courses).is_err());

        let missing_course_id = vec![CourseSetFull {
            name: "专业核心课".to_owned(),
            kind: CourseSetKind::Compulsory,
            courses: vec![CourseFull {
                course_id: " ".to_owned(),
                name: "算法设计".to_owned(),
                credit: 3.0,
            }],
        }];
        assert!(validate_program_full_plan(&missing_course_id).is_err());

        let valid = vec![CourseSetFull {
            name: "专业核心课".to_owned(),
            kind: CourseSetKind::Compulsory,
            courses: vec![CourseFull {
                course_id: "80240013".to_owned(),
                name: "算法设计".to_owned(),
                credit: 3.0,
            }],
        }];
        assert_eq!(validate_program_full_plan(&valid).expect("valid plan"), 1);
    }

    #[test]
    fn sports_venue_history_validates_non_empty_records_fields() {
        // Empty history is allowed for users with no bookings
        assert!(validate_sports_venue_history(&[]).is_ok());

        let valid = vec![VenueHistoryRecord {
            resv_uuid: "uuid-1".to_owned(),
            scene_name: "综合体育馆羽毛球场".to_owned(),
            site_names: vec!["1号场".to_owned()],
            title: "羽毛球".to_owned(),
            resv_time: "2026-12-10 18:00-19:00".to_owned(),
            status: "已完成".to_owned(),
        }];
        assert!(validate_sports_venue_history(&valid).is_ok());

        let missing_time = vec![VenueHistoryRecord {
            resv_time: "   ".to_owned(),
            ..valid[0].clone()
        }];
        assert!(validate_sports_venue_history(&missing_time).is_err());

        let missing_venue = vec![VenueHistoryRecord {
            scene_name: String::new(),
            site_names: Vec::new(),
            ..valid[0].clone()
        }];
        assert!(validate_sports_venue_history(&missing_venue).is_err());

        let missing_status = vec![VenueHistoryRecord {
            status: String::new(),
            ..valid[0].clone()
        }];
        assert!(validate_sports_venue_history(&missing_status).is_err());
    }
}
