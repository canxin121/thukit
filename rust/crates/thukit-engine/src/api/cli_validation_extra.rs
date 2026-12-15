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
        label: "学生职业发展中心当日宣讲会（公开只读）",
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

async fn run_career_fairs(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let adapter = crate::career_read::CareerAdapter::new(runtime.identity.transport().clone());
    let beijing = FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset");
    let today = Utc::now()
        .with_timezone(&beijing)
        .format("%Y%m%d")
        .to_string();
    let talks = adapter
        .list_talks_by_date(&today)
        .await
        .map_err(career_error_code)?;
    Ok(Outcome::Passed(Some(talks.len())))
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

async fn run_sports_venue_credit(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let Some(adapter) = runtime.sports_adapter() else {
        return Err("sports_adapter_unavailable".into());
    };
    let records = adapter
        .read_venue_user_credit(1, 10)
        .await
        .map_err(|err| err.diagnostic_code().to_owned())?;
    Ok(Outcome::Passed(Some(records.len())))
}

async fn run_sports_venue_history(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let Some(adapter) = runtime.sports_adapter() else {
        return Err("sports_adapter_unavailable".into());
    };
    let beijing = FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset");
    let year = Utc::now().with_timezone(&beijing).format("%Y").to_string();
    let start = format!("{year}-01-01");
    let end = format!("{year}-12-31");
    let records = adapter
        .read_venue_history_records(&year, &start, &end, 1, 10)
        .await
        .map_err(|err| err.diagnostic_code().to_owned())?;
    Ok(Outcome::Passed(Some(records.len())))
}

async fn run_program_full_plan(runtime: &CampusRuntime) -> Result<Outcome, String> {
    let Some(adapter) = runtime.program_adapter() else {
        return Err("program_adapter_unavailable".into());
    };
    let read = adapter
        .read_graduate_full_plan_with_proof()
        .await
        .map_err(|err| err.diagnostic_code().to_owned())?;
    Ok(Outcome::Passed(Some(read.value.course_sets.len())))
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
