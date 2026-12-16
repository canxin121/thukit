//! Tsinghua Info Portal Campus Events (`hdrc_fg` + `gxfw_fg/event/*`) protocol
//! types, request builders, strict JSON/HTML parsers, and RFC 5545 `.ics`
//! calendar exporter.
//!
//! This module is transport-agnostic: it defines endpoint paths, typed DTOs,
//! request payload builders, strict response parsers, and `.ics` export without
//! owning HTTP clients, cookies, or CSRF tokens.

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::info_session::InfoSessionAdapter;
use crate::session::SessionCoordinator;

// ---------------------------------------------------------------------------
// Endpoint path constants
// ---------------------------------------------------------------------------

/// Paginated all-events listing grouped by date.
pub const EVENTS_ALL_PATH: &str = "/b/hdrc_fg/index/all";

/// Monthly calendar event-count summary endpoint.
pub const EVENTS_MONTH_CALENDAR_PATH: &str = "/b/hdrc_fg/index/month/calendar";

/// Monthly flat events listing endpoint (`POST ?cjf=-1&month=YYYY-MM`).
pub const EVENTS_MONTH_FLAT_PATH: &str = "/b/hdrc_fg/index/month";

/// Weekly calendar event summary/listing endpoint.
pub const EVENTS_WEEK_CALENDAR_PATH: &str = "/b/hdrc_fg/index/week/calendar";

/// Prefix for view-specific filter condition endpoints (`/b/hdrc_fg/index/{view}/condition/{hdlx,fbdw}`).
pub const EVENTS_VIEW_FILTER_PREFIX: &str = "/b/hdrc_fg/index";

/// Event attachment/video download URL lookup endpoint (`POST ?wjid={wjid}&id={id}`).
pub const EVENTS_ATTACHMENT_URL_PATH: &str = "/b/hdrc_fg/hd_hdrcb/uploadFile/getUrl";

/// Batch event image/video media lookup endpoint (`POST ?hdrcIds={csv}`).
pub const EVENTS_MEDIA_PATH: &str = "/b/hdrc_fg/index/getHdrcImageOrVideo";

/// Favorited events for a single day prefix (`/{day}`).
pub const EVENTS_FAVORITE_DAY_PREFIX: &str = "/b/info/gxfw_fg/common/queryFavoriteEventList/day";

/// Favorited events for a month prefix (`/{month}`).
pub const EVENTS_FAVORITE_MONTH_PREFIX: &str =
    "/b/info/gxfw_fg/common/queryFavoriteEventList/month";

/// Single-day event list endpoint.
pub const EVENTS_DAY_PATH: &str = "/b/hdrc_fg/index/day";

/// Event category (`hdlx`) filter option tree endpoint.
pub const EVENTS_FILTER_CATEGORY_PATH: &str = "/b/hdrc_fg/index/all/condition/hdlx";

/// Event publishing department (`fbdw`) filter option list endpoint.
pub const EVENTS_FILTER_DEPARTMENT_PATH: &str = "/b/hdrc_fg/index/all/condition/fbdw";

/// Elasticsearch-backed campus events search endpoint.
pub const EVENTS_SEARCH_PATH: &str = "/b/hdrc/search/info/hdrc_fg/teacher/getHdrcSearchPageList";

/// Server-side-rendered event detail page (`?hdrc_id={id}`).
pub const EVENTS_DETAIL_PATH: &str = "/f/info/hdrc_fg/common/detail";

/// Paginated upcoming favorited events endpoint.
pub const EVENTS_FAVORITE_FUTURE_PATH: &str =
    "/b/info/gxfw_fg/common/queryFavoriteEventPageList/future";

/// Paginated past favorited events endpoint.
pub const EVENTS_FAVORITE_PAST_PATH: &str =
    "/b/info/gxfw_fg/common/queryFavoriteEventPageList/past";

/// Paginated upcoming subscribed events endpoint.
pub const EVENTS_SUBSCRIBE_FUTURE_PATH: &str =
    "/b/info/gxfw_fg/common/querySubscribeEventPageList/future";

/// Paginated past subscribed events endpoint.
pub const EVENTS_SUBSCRIBE_PAST_PATH: &str =
    "/b/info/gxfw_fg/common/querySubscribeEventPageList/past";

/// Saved event subscription rules list endpoint (`HDRC` module).
pub const EVENTS_SUBSCRIBE_RULES_PATH: &str =
    "/b/info/gxfw_fg/common/querySubscribeConditionNameList/HDRC";

/// Add-favorite path prefix (`{prefix}/{event_id}`).
pub const EVENTS_ADD_FAVORITE_PREFIX: &str = "/b/info/gxfw_fg/common/addFavorite/HDRC";

/// Remove-favorite path prefix (`{prefix}/{event_id}`).
pub const EVENTS_DEL_FAVORITE_PREFIX: &str = "/b/info/gxfw_fg/common/delFavorite/HDRC";

/// Check-like path prefix (`{prefix}/{event_id}`).
pub const EVENTS_IS_LIKE_PREFIX: &str = "/b/info/gxfw_fg/common/isLike/HDRC";

/// Add-like path prefix (`{prefix}/{event_id}`).
pub const EVENTS_ADD_LIKE_PREFIX: &str = "/b/info/gxfw_fg/common/addLike/HDRC";

/// Remove-like path prefix (`{prefix}/{event_id}`).
pub const EVENTS_DEL_LIKE_PREFIX: &str = "/b/info/gxfw_fg/common/delLike/HDRC";

/// Event AI translation endpoint (`POST ?hdrcid={id}`).
pub const EVENTS_AI_TRANSLATE_PATH: &str = "/b/info/common/translate/hdrcTranslate";

/// Batch event summary endpoint (`POST ?hdIds={csv}`).
pub const EVENTS_SUMMARIES_PATH: &str = "/b/info/gxfw_fg/common/getHdNr";

/// Event subscribe modal: event types by publisher unit (`POST ?fbdw={code}`).
pub const EVENTS_SUBSCRIBE_TYPES_PATH: &str = "/b/info/gxfw_fg/common/querySubscribeEventTypeList";

/// Event subscribe modal: publisher units by event type (`POST ?hdlxm={code}`).
pub const EVENTS_SUBSCRIBE_UNITS_PATH: &str = "/b/info/gxfw_fg/common/querySubscribeUnitList";

/// Event subscribe modal: hot tags by event type (`POST ?hdlxm={code}`).
pub const EVENTS_SUBSCRIBE_HOT_TAGS_PATH: &str = "/b/info/gxfw_fg/common/queryHotBq";

/// Add subscription condition POST path (`mkid=HDRC`, `dygz=...`).
pub const EVENTS_ADD_SUBSCRIBE_PATH: &str = "/b/info/gxfw_fg/common/addSubscribeCondition";

/// Edit subscription condition POST path (`dyid=...`, `dygz=...`).
pub const EVENTS_EDIT_SUBSCRIBE_PATH: &str = "/b/info/gxfw_fg/common/editSubscribeCondition";

/// Delete subscription condition path prefix (`{prefix}/{rule_id}/HDRC`).
pub const EVENTS_DEL_SUBSCRIBE_PREFIX: &str = "/b/info/gxfw_fg/common/deleteSubscribeCondition";

/// Module identifier (`mkid`) used by `gxfw_fg` endpoints for campus events.
pub const EVENTS_MODULE_ID: &str = "HDRC";

/// Default `cjf` filter value sent to `hdrc_fg/index/*` endpoints.
pub const EVENTS_DEFAULT_CJF: &str = "-1";

/// Maximum accepted response payload size (8 MiB) for JSON/HTML parsing.
const MAX_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;

/// Maximum accepted length (in chars) for search/subscription keywords.
const MAX_KEYWORD_CHARS: usize = 256;

/// Maximum recursion depth for category option trees.
const MAX_CATEGORY_DEPTH: usize = 8;

/// Maximum RFC 5545 physical line length in octets before folding.
const ICS_MAX_LINE_OCTETS: usize = 75;

/// Beijing Standard Time (`UTC+08:00`) offset in seconds.
const BEIJING_OFFSET_SECONDS: i32 = 8 * 60 * 60;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Errors raised while building campus event requests or parsing responses.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InfoEventsError {
    #[error("info portal session expired or login is required")]
    LoginRequired,

    #[error("received unexpected HTML page instead of JSON payload")]
    HtmlPage,

    #[error("info events service rejected request: {message}")]
    BusinessFailure { message: String },

    #[error("invalid {field}: {reason}")]
    InvalidInput { field: String, reason: String },

    #[error("page number must be at least 1")]
    InvalidPage,

    #[error("subscription condition must specify at least a category, department, or keyword")]
    EmptySubscriptionCondition,

    #[error("malformed {context} payload: {detail}")]
    MalformedPayload {
        context: &'static str,
        detail: String,
    },

    #[error("failed to serialize request payload: {detail}")]
    Serialization { detail: String },

    #[error("info events session request failed: {message}")]
    Session { message: String },
}

// ---------------------------------------------------------------------------
// Typed DTOs
// ---------------------------------------------------------------------------

/// A single campus event item returned by listing, search, day, favorite,
/// subscribe, or detail endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventItem {
    /// Event identifier (`hdrcid` or `id`).
    pub id: String,
    /// Chinese title (`bt`).
    pub title: String,
    /// Optional English title (`bt_en`).
    #[serde(default)]
    pub title_en: Option<String>,
    /// Event category code (`hdlxm`).
    pub category_code: Option<String>,
    /// Event category display name (`hdlxmc`).
    pub category_name: Option<String>,
    /// Optional English event category name (`hdlxmc_en` / `eventTypeEn`).
    #[serde(default)]
    pub event_type_en: Option<String>,
    /// Event date in `YYYY-MM-DD` format (`hdrq`).
    pub date: String,
    /// Start time (`kssj`), e.g. `"14:00"`.
    pub start_time: Option<String>,
    /// End time (`jssj`), e.g. `"16:00"`.
    pub end_time: Option<String>,
    /// Event venue/location (`hddd`).
    pub location: Option<String>,
    /// Speaker / presenter (`bgr`).
    pub speaker: Option<String>,
    /// Organizing unit (`zbdw`).
    pub organizer: Option<String>,
    /// Publishing department code (`fbdwnm`).
    pub publisher_code: Option<String>,
    /// Publishing department name (`fbdwmc`).
    pub publisher_name: Option<String>,
    /// Optional English department/organizer name (`fbdwmc_en` / `zbdw_en`).
    #[serde(default)]
    pub department_en: Option<String>,
    /// Plain-text summary extracted from `jj_ch` (HTML-unescaped and stripped).
    pub summary_text: Option<String>,
    /// Event tags (`bqArray`).
    pub tags: Vec<String>,
    /// Whether the current user has favorited this event (`sfgz`).
    pub is_favorited: bool,
    /// Whether this event matched a user subscription (`sfdy`).
    #[serde(default)]
    pub is_subscribed: bool,
    /// Optional cover image file identifier (`btwjid`).
    pub cover_file_id: Option<String>,
    /// Optional online stream / meeting URL (`onlineUrl`).
    #[serde(default)]
    pub online_url: Option<String>,
    /// Optional handout / materials URL (`handOutUrl`).
    #[serde(default)]
    pub handout_url: Option<String>,
}

/// A group of events sharing a calendar date label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventDateGroup {
    pub date_label: String,
    pub events: Vec<InfoEventItem>,
}

/// Paginated list of date-grouped campus events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventPage {
    pub page: u32,
    pub total_pages: u32,
    pub total_rows: u64,
    pub has_more: bool,
    pub groups: Vec<InfoEventDateGroup>,
}

/// Per-day summary returned by the monthly calendar endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventMonthDay {
    pub date: String,
    pub count: u32,
    pub has_events: bool,
    #[serde(default)]
    pub events: Vec<InfoEventItem>,
}

/// Optional query filters shared by `hdrc_fg/index/*` view endpoints.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventFilter {
    /// Audience / view filter (`cjf`, defaults to `"-1"` when `None`).
    #[serde(default)]
    pub cjf: Option<String>,
    /// Event category code (`hdlxm`).
    #[serde(default)]
    pub category_code: Option<String>,
    /// Publishing department code (`fbdwnm`).
    #[serde(default)]
    pub department_code: Option<String>,
}

/// View scope for `/b/hdrc_fg/index/{view}/condition/{hdlx,fbdw}` endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InfoEventViewKind {
    All,
    Month,
    Week,
    Day,
}

impl InfoEventViewKind {
    pub fn as_path_segment(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Month => "month",
            Self::Week => "week",
            Self::Day => "day",
        }
    }
}

/// Combined category and department filter options for a specific event view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventViewFilters {
    pub categories: Vec<InfoEventCategoryOption>,
    pub departments: Vec<InfoEventDepartmentOption>,
}

/// Hierarchical event category filter option (`hdlx`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventCategoryOption {
    pub code: String,
    pub name: String,
    pub count: Option<u64>,
    pub children: Vec<InfoEventCategoryOption>,
}

/// Publishing department filter option (`fbdw`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventDepartmentOption {
    pub code: String,
    pub name: String,
}

/// A related event link extracted from the SSR detail page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventRelatedLink {
    pub id: String,
    pub title: String,
    pub date: Option<String>,
}

/// An attachment entry extracted from `<dl class="accessori">` on the SSR detail page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventAttachment {
    pub name: String,
    #[serde(default)]
    pub wjid: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

/// Full parsed details of an event from the SSR detail page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventDetail {
    pub event: InfoEventItem,
    pub body_text: String,
    pub body_html: String,
    /// External URLs found inside the event body (for WebView registration handoff).
    pub external_links: Vec<String>,
    pub related_events: Vec<InfoEventRelatedLink>,
    /// Attachments extracted from `<dl class="accessori">`.
    #[serde(default)]
    pub attachments: Vec<InfoEventAttachment>,
}

/// A saved campus-event subscription rule (`gxfw_fg` / `HDRC`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventSubscriptionRule {
    pub id: String,
    pub categories: Vec<String>,
    pub departments: Vec<String>,
    pub keyword: Option<String>,
}

/// Parsed outcome of a write endpoint (favorite, like, subscribe).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventWriteResult {
    pub accepted: bool,
    pub message: Option<String>,
    pub object_id: Option<String>,
}

// ---------------------------------------------------------------------------
// Request payload builders
// ---------------------------------------------------------------------------

/// Builds the `EsParamClass` JSON string for [`EVENTS_SEARCH_PATH`].
///
/// Supported `scope` values:
/// - `""` or `"all"`: searches across title, speaker, location, organizer, and tags.
/// - `"future"` / `"past"`: searches all fields and includes a time-scope filter.
/// - `"bt"` / `"title"`, `"bgr"` / `"speaker"`, `"hddd"` / `"location"`,
///   `"zbdw"` / `"organizer"`, `"bq"` / `"tag"`: narrows search to that field.
/// - Any other non-empty scope value is passed as a category filter (`hdlxmc`).
pub fn build_events_search_payload(
    keyword: &str,
    scope: &str,
    page: u32,
) -> Result<String, InfoEventsError> {
    if page == 0 {
        return Err(InfoEventsError::InvalidPage);
    }

    let trimmed_keyword = keyword.trim();
    validate_text_input("keyword", trimmed_keyword, MAX_KEYWORD_CHARS)?;

    let trimmed_scope = scope.trim();
    validate_text_input("scope", trimmed_scope, 64)?;

    let mut params = Map::new();
    let mut filter = Map::new();
    let mut sort_direction = "desc";

    match trimmed_scope.to_ascii_lowercase().as_str() {
        "" | "all" => {
            insert_all_search_fields(&mut params, trimmed_keyword);
        }
        "future" => {
            insert_all_search_fields(&mut params, trimmed_keyword);
            filter.insert("scope".to_owned(), Value::String("future".to_owned()));
            sort_direction = "asc";
        }
        "past" => {
            insert_all_search_fields(&mut params, trimmed_keyword);
            filter.insert("scope".to_owned(), Value::String("past".to_owned()));
        }
        "bt" | "title" => {
            params.insert("bt".to_owned(), Value::String(trimmed_keyword.to_owned()));
        }
        "bgr" | "speaker" => {
            params.insert("bgr".to_owned(), Value::String(trimmed_keyword.to_owned()));
        }
        "hddd" | "location" => {
            params.insert("hddd".to_owned(), Value::String(trimmed_keyword.to_owned()));
        }
        "zbdw" | "organizer" => {
            params.insert("zbdw".to_owned(), Value::String(trimmed_keyword.to_owned()));
        }
        "bq" | "tag" => {
            params.insert("bq".to_owned(), Value::String(trimmed_keyword.to_owned()));
        }
        _ => {
            insert_all_search_fields(&mut params, trimmed_keyword);
            filter.insert("hdlxmc".to_owned(), Value::String(trimmed_scope.to_owned()));
        }
    }

    let mut order = Map::new();
    order.insert("hdrq".to_owned(), Value::String(sort_direction.to_owned()));

    let mut root = Map::new();
    root.insert("params".to_owned(), Value::Object(params));
    root.insert("filter".to_owned(), Value::Object(filter));
    root.insert("order".to_owned(), Value::Object(order));
    root.insert("isExactMatch".to_owned(), Value::String("否".to_owned()));
    root.insert("pageNumber".to_owned(), Value::Number(page.into()));

    serde_json::to_string(&Value::Object(root)).map_err(|err| InfoEventsError::Serialization {
        detail: err.to_string(),
    })
}

fn insert_all_search_fields(params: &mut Map<String, Value>, keyword: &str) {
    for field in ["bt", "bgr", "hddd", "zbdw", "bq"] {
        params.insert(field.to_owned(), Value::String(keyword.to_owned()));
    }
}

/// Builds Info Portal's single-quoted `dygz` subscription condition string for
/// [`EVENTS_ADD_SUBSCRIBE_PATH`] and [`EVENTS_EDIT_SUBSCRIBE_PATH`], e.g.
/// `{'hdlxm':'01','zbdwm':'1001','bt':'AI'}`.
///
/// Validates identifiers strictly and escapes backslashes and single quotes in
/// keywords so arbitrary user input cannot break out of the single-quoted map.
pub fn build_event_subscription_dygz(
    category_code: Option<&str>,
    department_code: Option<&str>,
    keyword: Option<&str>,
) -> Result<String, InfoEventsError> {
    let category = clean_optional_code("category_code", category_code)?;
    let department = clean_optional_code("department_code", department_code)?;
    let keyword_clean = match keyword.map(str::trim).filter(|s| !s.is_empty()) {
        Some(kw) => {
            validate_text_input("keyword", kw, MAX_KEYWORD_CHARS)?;
            Some(kw)
        }
        None => None,
    };

    if category.is_none() && department.is_none() && keyword_clean.is_none() {
        return Err(InfoEventsError::EmptySubscriptionCondition);
    }

    let mut entries = Vec::with_capacity(3);
    if let Some(code) = category {
        entries.push(format!("'hdlxm':'{}'", escape_single_quoted(code)));
    }
    if let Some(code) = department {
        entries.push(format!("'zbdwm':'{}'", escape_single_quoted(code)));
    }
    let kw_val = keyword_clean.map(escape_single_quoted).unwrap_or_default();
    entries.push(format!("'bt':'{kw_val}'"));

    Ok(format!("{{{}}}", entries.join(",")))
}

/// Computes the inclusive Monday–Sunday week range (`(weekStart, weekEnd)`)
/// containing `date_str` (`YYYY-MM-DD`).
pub fn week_bounds_for_date(date_str: &str) -> Result<(String, String), InfoEventsError> {
    let trimmed = date_str.trim();
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
        InfoEventsError::InvalidInput {
            field: "date".to_owned(),
            reason: "must be in YYYY-MM-DD format".to_owned(),
        }
    })?;
    let days_from_monday = i64::from(date.weekday().num_days_from_monday());
    let monday = date - Duration::days(days_from_monday);
    let sunday = monday + Duration::days(6);
    Ok((
        monday.format("%Y-%m-%d").to_string(),
        sunday.format("%Y-%m-%d").to_string(),
    ))
}

fn validate_iso_date_strict(field: &str, raw: &str) -> Result<String, InfoEventsError> {
    let trimmed = raw.trim();
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
        InfoEventsError::InvalidInput {
            field: field.to_owned(),
            reason: "must be in YYYY-MM-DD format".to_owned(),
        }
    })?;
    Ok(date.format("%Y-%m-%d").to_string())
}

fn validate_iso_month_strict(field: &str, raw: &str) -> Result<String, InfoEventsError> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 7
        || bytes[4] != b'-'
        || !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
    {
        return Err(InfoEventsError::InvalidInput {
            field: field.to_owned(),
            reason: "must be in YYYY-MM format".to_owned(),
        });
    }
    let year: i32 = trimmed[0..4].parse().unwrap_or(0);
    let month: u32 = trimmed[5..7].parse().unwrap_or(0);
    if !(1900..=2100).contains(&year) || !(1..=12).contains(&month) {
        return Err(InfoEventsError::InvalidInput {
            field: field.to_owned(),
            reason: "year or month out of valid range".to_owned(),
        });
    }
    Ok(format!("{year:04}-{month:02}"))
}

fn append_event_filter_params(
    params: &mut Vec<(String, String)>,
    filter: &InfoEventFilter,
) -> Result<(), InfoEventsError> {
    let cjf = clean_optional_code("cjf", filter.cjf.as_deref())?.unwrap_or(EVENTS_DEFAULT_CJF);
    params.push(("cjf".to_owned(), cjf.to_owned()));
    if let Some(cat) = clean_optional_code("hdlxm", filter.category_code.as_deref())? {
        params.push(("hdlxm".to_owned(), cat.to_owned()));
    }
    if let Some(dept) = clean_optional_code("fbdwnm", filter.department_code.as_deref())? {
        params.push(("fbdwnm".to_owned(), dept.to_owned()));
    }
    Ok(())
}

/// Builds query/form parameters for [`EVENTS_ALL_PATH`] (`/b/hdrc_fg/index/all`),
/// defaulting `cjf` to `"-1"`.
pub fn build_events_all_params(
    page: u32,
    filter: &InfoEventFilter,
) -> Result<Vec<(String, String)>, InfoEventsError> {
    if page == 0 {
        return Err(InfoEventsError::InvalidPage);
    }
    let mut params = vec![("currentPage".to_owned(), page.to_string())];
    append_event_filter_params(&mut params, filter)?;
    Ok(params)
}

/// Builds query parameters for [`EVENTS_DAY_PATH`] (`day=YYYY-MM-DD`, `cjf`, optional `hdlxm`/`fbdwnm`).
pub fn build_events_day_params(
    day: &str,
    filter: &InfoEventFilter,
) -> Result<Vec<(String, String)>, InfoEventsError> {
    let clean_day = validate_iso_date_strict("day", day)?;
    let mut params = vec![("day".to_owned(), clean_day)];
    append_event_filter_params(&mut params, filter)?;
    Ok(params)
}

/// Builds query parameters for [`EVENTS_WEEK_CALENDAR_PATH`]
/// (`weekStart=YYYY-MM-DD`, `weekEnd=YYYY-MM-DD`, `cjf`, optional `hdlxm`/`fbdwnm`).
pub fn build_week_calendar_params(
    week_start: &str,
    week_end: &str,
    filter: &InfoEventFilter,
) -> Result<Vec<(String, String)>, InfoEventsError> {
    let start = validate_iso_date_strict("weekStart", week_start)?;
    let end = validate_iso_date_strict("weekEnd", week_end)?;
    let mut params = vec![
        ("weekStart".to_owned(), start),
        ("weekEnd".to_owned(), end),
    ];
    append_event_filter_params(&mut params, filter)?;
    Ok(params)
}

/// Builds query parameters for [`EVENTS_MONTH_CALENDAR_PATH`] and [`EVENTS_MONTH_FLAT_PATH`]
/// (`cjf`, `month=YYYY-MM`, optional `hdlxm`/`fbdwnm`).
pub fn build_events_month_params(
    month: &str,
    filter: &InfoEventFilter,
) -> Result<Vec<(String, String)>, InfoEventsError> {
    let clean_month = validate_iso_month_strict("month", month)?;
    let mut params = Vec::with_capacity(4);
    let cjf = clean_optional_code("cjf", filter.cjf.as_deref())?.unwrap_or(EVENTS_DEFAULT_CJF);
    params.push(("cjf".to_owned(), cjf.to_owned()));
    params.push(("month".to_owned(), clean_month));
    if let Some(cat) = clean_optional_code("hdlxm", filter.category_code.as_deref())? {
        params.push(("hdlxm".to_owned(), cat.to_owned()));
    }
    if let Some(dept) = clean_optional_code("fbdwnm", filter.department_code.as_deref())? {
        params.push(("fbdwnm".to_owned(), dept.to_owned()));
    }
    Ok(params)
}

/// Builds query parameters for [`EVENTS_FAVORITE_FUTURE_PATH`] / [`EVENTS_FAVORITE_PAST_PATH`].
pub fn build_favorite_events_page_params(
    page: u32,
) -> Result<Vec<(String, String)>, InfoEventsError> {
    if page == 0 {
        return Err(InfoEventsError::InvalidPage);
    }
    Ok(vec![("currentPage".to_owned(), page.to_string())])
}

/// Builds query parameters for [`EVENTS_SUBSCRIBE_FUTURE_PATH`] / [`EVENTS_SUBSCRIBE_PAST_PATH`],
/// using `currentPage` and optional `dyid` filter.
pub fn build_subscribed_events_page_params(
    page: u32,
    dyid: Option<&str>,
) -> Result<Vec<(String, String)>, InfoEventsError> {
    if page == 0 {
        return Err(InfoEventsError::InvalidPage);
    }
    let mut params = vec![("currentPage".to_owned(), page.to_string())];
    if let Some(id) = clean_optional_code("dyid", dyid)? {
        params.push(("dyid".to_owned(), id.to_owned()));
    }
    Ok(params)
}

/// Builds the `(hdlx_path, fbdw_path)` pair for `/b/hdrc_fg/index/{view}/condition/{hdlx,fbdw}`.
pub fn build_view_filter_paths(view: InfoEventViewKind) -> (String, String) {
    let seg = view.as_path_segment();
    (
        format!("{EVENTS_VIEW_FILTER_PREFIX}/{seg}/condition/hdlx"),
        format!("{EVENTS_VIEW_FILTER_PREFIX}/{seg}/condition/fbdw"),
    )
}

/// Builds query parameters for `/b/hdrc_fg/index/{view}/condition/{hdlx,fbdw}`,
/// always including `cjf` (defaults to `"-1"`) so the backend does not return
/// `{"result":"success","object":null}`.
pub fn build_view_filter_params(
    filter: &InfoEventFilter,
) -> Result<Vec<(String, String)>, InfoEventsError> {
    let mut params = Vec::with_capacity(3);
    append_event_filter_params(&mut params, filter)?;
    Ok(params)
}

/// Builds the query pair for [`EVENTS_SUBSCRIBE_TYPES_PATH`] (always includes `fbdw`, even when empty).
pub fn build_subscribe_event_types_query(
    department_code: Option<&str>,
) -> Result<[(&'static str, String); 1], InfoEventsError> {
    let code = clean_optional_code("fbdw", department_code)?.unwrap_or("");
    Ok([("fbdw", code.to_owned())])
}

/// Builds the query pair for [`EVENTS_SUBSCRIBE_UNITS_PATH`] (always includes `hdlxm`, even when empty).
pub fn build_subscribe_event_units_query(
    category_code: Option<&str>,
) -> Result<[(&'static str, String); 1], InfoEventsError> {
    let code = clean_optional_code("hdlxm", category_code)?.unwrap_or("");
    Ok([("hdlxm", code.to_owned())])
}

/// Builds the query pair for [`EVENTS_SUBSCRIBE_HOT_TAGS_PATH`] (always includes `hdlxm`, even when empty).
pub fn build_event_hot_tags_query(
    category_code: Option<&str>,
) -> Result<[(&'static str, String); 1], InfoEventsError> {
    let code = clean_optional_code("hdlxm", category_code)?.unwrap_or("");
    Ok([("hdlxm", code.to_owned())])
}

fn validate_text_input(
    field: &str,
    value: &str,
    max_chars: usize,
) -> Result<(), InfoEventsError> {
    if value.chars().any(char::is_control) {
        return Err(InfoEventsError::InvalidInput {
            field: field.to_owned(),
            reason: "must not contain control characters".to_owned(),
        });
    }
    if value.chars().count() > max_chars {
        return Err(InfoEventsError::InvalidInput {
            field: field.to_owned(),
            reason: format!("exceeds maximum length of {max_chars} characters"),
        });
    }
    Ok(())
}

fn clean_optional_code<'a>(
    field: &str,
    value: Option<&'a str>,
) -> Result<Option<&'a str>, InfoEventsError> {
    let Some(raw) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if raw.len() > 128
        || raw.chars().any(|ch| {
            ch.is_control()
                || ch.is_whitespace()
                || matches!(ch, '\'' | '"' | '\\' | '{' | '}' | ':' | ',' | '<' | '>')
        })
    {
        return Err(InfoEventsError::InvalidInput {
            field: field.to_owned(),
            reason: "contains disallowed identifier characters".to_owned(),
        });
    }
    Ok(Some(raw))
}

fn escape_single_quoted(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            _ => out.push(ch),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// JSON envelope & response parsers
// ---------------------------------------------------------------------------

/// Parses a paginated events response from `/b/hdrc_fg/index/all`, favorite,
/// subscribe, or Elasticsearch search endpoints.
///
/// Handles both:
/// - `resultList` (from `all`, favorite, and subscribe endpoints — either
///   date-grouped objects or a flat list of event objects)
/// - `daylist` / `dayList` (from ES search `getHdrcSearchPageList`)
pub fn parse_events_page(body: &str) -> Result<InfoEventPage, InfoEventsError> {
    const CTX: &str = "events_page";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    if let Some(entries) = container.as_array() {
        let groups = parse_date_groups_or_flat_items(entries, false, CTX)?;
        let item_count: u64 = groups.iter().map(|g| g.events.len() as u64).sum();
        return Ok(InfoEventPage {
            page: 1,
            total_pages: u32::from(item_count > 0),
            total_rows: item_count,
            has_more: false,
            groups,
        });
    }

    let obj = container
        .as_object()
        .ok_or_else(|| malformed(CTX, "expected JSON object container"))?;

    let obj = obj
        .get("page")
        .and_then(Value::as_object)
        .or_else(|| obj.get("data").and_then(Value::as_object))
        .unwrap_or(obj);

    let (raw_collection, is_grouped_hint) = if let Some(v) = obj.get("daylist").or_else(|| obj.get("dayList")) {
        (v, true)
    } else if let Some(v) = obj
        .get("resultList")
        .or_else(|| obj.get("resultsList"))
        .or_else(|| obj.get("dataList"))
        .or_else(|| obj.get("list"))
        .or_else(|| obj.get("rows"))
        .or_else(|| obj.get("records"))
        .or_else(|| obj.get("items"))
        .or_else(|| obj.get("hdrcList"))
    {
        (v, false)
    } else {
        return Err(malformed(
            CTX,
            "missing `resultList` or `daylist` field in events page",
        ));
    };

    let empty_entries: Vec<Value> = Vec::new();
    let entries = if raw_collection.is_null() {
        &empty_entries
    } else {
        raw_collection
            .as_array()
            .ok_or_else(|| malformed(CTX, "events collection must be a JSON array"))?
    };

    let groups = parse_date_groups_or_flat_items(entries, is_grouped_hint, CTX)?;

    let item_count: u64 = groups.iter().map(|g| g.events.len() as u64).sum();

    let page = extract_u64(obj, &["currentPage", "pageNum", "pageNumber", "page"])
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0)
        .unwrap_or(1);

    let total_rows = extract_u64(
        obj,
        &["totalRows", "totalCount", "total", "recordsTotal", "count"],
    )
    .unwrap_or(item_count);

    let total_pages = extract_u64(obj, &["totalPages", "totalPage", "pages"])
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or_else(|| if total_rows == 0 && item_count == 0 { 0 } else { page });

    let has_more = obj
        .get("hasMore")
        .or_else(|| obj.get("hasNext"))
        .and_then(value_as_bool)
        .unwrap_or_else(|| total_pages > 0 && page < total_pages);

    Ok(InfoEventPage {
        page,
        total_pages,
        total_rows,
        has_more,
        groups,
    })
}

/// Parses a single-day events response from [`EVENTS_DAY_PATH`].
pub fn parse_events_day(body: &str) -> Result<Vec<InfoEventItem>, InfoEventsError> {
    const CTX: &str = "events_day";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    let entries = if let Some(arr) = container.as_array() {
        arr
    } else if let Some(obj) = container.as_object() {
        obj.get("resultList")
            .or_else(|| obj.get("hdrcList"))
            .or_else(|| obj.get("hdList"))
            .or_else(|| obj.get("daylist"))
            .or_else(|| obj.get("dayList"))
            .or_else(|| obj.get("list"))
            .or_else(|| obj.get("events"))
            .or_else(|| obj.get("items"))
            .and_then(Value::as_array)
            .ok_or_else(|| malformed(CTX, "missing event array in day response"))?
    } else {
        return Err(malformed(CTX, "expected array or object in day response"));
    };

    let groups = parse_date_groups_or_flat_items(entries, false, CTX)?;
    Ok(groups.into_iter().flat_map(|g| g.events).collect())
}

/// Parses a flat single-month events response from [`EVENTS_MONTH_FLAT_PATH`].
pub fn parse_events_month_flat(body: &str) -> Result<Vec<InfoEventItem>, InfoEventsError> {
    const CTX: &str = "events_month_flat";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    let entries = if let Some(arr) = container.as_array() {
        arr
    } else if let Some(obj) = container.as_object() {
        obj.get("resultList")
            .or_else(|| obj.get("hdrcList"))
            .or_else(|| obj.get("hdList"))
            .or_else(|| obj.get("dataList"))
            .or_else(|| obj.get("list"))
            .or_else(|| obj.get("events"))
            .or_else(|| obj.get("items"))
            .and_then(Value::as_array)
            .ok_or_else(|| malformed(CTX, "missing event array in month flat response"))?
    } else {
        return Err(malformed(
            CTX,
            "expected array or object in month flat response",
        ));
    };

    let groups = parse_date_groups_or_flat_items(entries, false, CTX)?;
    Ok(groups.into_iter().flat_map(|g| g.events).collect())
}

/// Parses a monthly calendar response from [`EVENTS_MONTH_CALENDAR_PATH`].
///
/// Supports both:
/// - FullCalendar event arrays (`[{start, end, title, hdrcid, content: {...}}]`),
///   aggregated by date with per-day count and event items; and
/// - Legacy per-day summary arrays/maps (`[{rq, sl}]` or `{"YYYY-MM-DD": count}`).
pub fn parse_events_month_calendar(body: &str) -> Result<Vec<InfoEventMonthDay>, InfoEventsError> {
    const CTX: &str = "events_month_calendar";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    let mut days = BTreeMap::<String, (u32, Vec<InfoEventItem>)>::new();

    if let Some(arr) = container.as_array() {
        collect_month_calendar_array(arr, &mut days, CTX)?;
    } else if let Some(obj) = container.as_object() {
        if let Some(arr) = obj
            .get("calendarList")
            .or_else(|| obj.get("dayList"))
            .or_else(|| obj.get("dateList"))
            .or_else(|| obj.get("resultList"))
            .or_else(|| obj.get("list"))
            .and_then(Value::as_array)
        {
            collect_month_calendar_array(arr, &mut days, CTX)?;
        } else {
            for (key, val) in obj {
                let Some(date) = normalize_date_str(key) else {
                    continue;
                };
                match val {
                    Value::Number(n) => {
                        let count = n.as_u64().and_then(|c| u32::try_from(c).ok()).unwrap_or(0);
                        days.insert(date, (count, Vec::new()));
                    }
                    Value::Bool(b) => {
                        days.insert(date, (u32::from(*b), Vec::new()));
                    }
                    Value::Array(items) => {
                        let mut events = Vec::new();
                        for item in items {
                            if let Ok(mut ev) = parse_event_or_wrapped_item(item, &date, CTX) {
                                if ev.date.is_empty() {
                                    ev.date = date.clone();
                                }
                                events.push(ev);
                            }
                        }
                        let count = u32::try_from(items.len()).unwrap_or(u32::MAX);
                        days.insert(date, (count, events));
                    }
                    Value::String(s) => {
                        let count = s.trim().parse::<u32>().unwrap_or(0);
                        days.insert(date, (count, Vec::new()));
                    }
                    Value::Object(inner) => {
                        let count = extract_u64(inner, &["count", "sl", "num", "total"])
                            .and_then(|c| u32::try_from(c).ok())
                            .unwrap_or(1);
                        days.insert(date, (count, Vec::new()));
                    }
                    Value::Null => {
                        days.insert(date, (0, Vec::new()));
                    }
                }
            }
        }
    } else {
        return Err(malformed(CTX, "expected array or object for month calendar"));
    }

    Ok(days
        .into_iter()
        .map(|(date, (count, events))| InfoEventMonthDay {
            date,
            count,
            has_events: count > 0,
            events,
        })
        .collect())
}

fn is_fullcalendar_event_object(obj: &Map<String, Value>) -> bool {
    obj.contains_key("start")
        || obj.get("content").is_some_and(Value::is_object)
        || ((obj.contains_key("hdrcid") || obj.contains_key("id"))
            && (obj.contains_key("title") || obj.contains_key("bt")))
}

fn parse_fullcalendar_event_item(
    obj: &Map<String, Value>,
    ctx: &'static str,
) -> Result<(String, InfoEventItem), InfoEventsError> {
    let content_obj = obj.get("content").and_then(Value::as_object);

    let start_raw = extract_str(obj, &["start", "kssj", "hdrq", "date"])
        .or_else(|| content_obj.and_then(|c| extract_str(c, &["hdrq", "kssj", "start", "date"])));
    let end_raw = extract_str(obj, &["end", "jssj"])
        .or_else(|| content_obj.and_then(|c| extract_str(c, &["jssj", "end"])));

    let date = start_raw
        .as_deref()
        .and_then(normalize_date_str)
        .or_else(|| {
            content_obj
                .and_then(|c| extract_str(c, &["hdrq", "date", "rq"]))
                .and_then(|s| normalize_date_str(&s))
        })
        .or_else(|| {
            extract_str(obj, &["date", "rq", "hdrq", "day"]).and_then(|s| normalize_date_str(&s))
        })
        .ok_or_else(|| malformed(ctx, "FullCalendar event missing valid date/start"))?;

    let mut item = if let Some(content) = content_obj {
        let mut merged = content.clone();
        if extract_str(&merged, &["hdrcid", "id", "hdid"]).is_none() {
            if let Some(id) = extract_str(obj, &["hdrcid", "id", "hdid"]) {
                merged.insert("hdrcid".to_owned(), Value::String(id));
            }
        }
        if extract_str(&merged, &["bt", "title"]).is_none() {
            if let Some(title) = extract_str(obj, &["title", "bt"]) {
                merged.insert("bt".to_owned(), Value::String(title));
            }
        }
        if extract_str(&merged, &["hdrq", "date"]).is_none() {
            merged.insert("hdrq".to_owned(), Value::String(date.clone()));
        }
        parse_event_item(&Value::Object(merged), ctx)?
    } else {
        let mut merged = obj.clone();
        if extract_str(&merged, &["hdrq", "date"]).is_none() {
            merged.insert("hdrq".to_owned(), Value::String(date.clone()));
        }
        parse_event_item(&Value::Object(merged), ctx)?
    };

    if item.date.is_empty() {
        item.date = date.clone();
    }
    if item.start_time.is_none() {
        item.start_time = start_raw.as_deref().and_then(normalize_time_str);
    }
    if item.end_time.is_none() {
        item.end_time = end_raw.as_deref().and_then(normalize_time_str);
    }
    if item.online_url.is_none() {
        item.online_url = extract_str(obj, &["onlineUrl", "online_url", "zblj", "liveUrl"]);
    }
    if item.handout_url.is_none() {
        item.handout_url = extract_str(obj, &["handOutUrl", "handoutUrl", "handout_url", "zllj"]);
    }

    Ok((date, item))
}

fn collect_month_calendar_array(
    arr: &[Value],
    days: &mut BTreeMap<String, (u32, Vec<InfoEventItem>)>,
    ctx: &'static str,
) -> Result<(), InfoEventsError> {
    for entry in arr {
        match entry {
            Value::String(raw) => {
                if let Some(date) = normalize_date_str(raw) {
                    let slot = days.entry(date).or_insert_with(|| (0, Vec::new()));
                    slot.0 = slot.0.saturating_add(1);
                }
            }
            Value::Object(obj) => {
                if is_fullcalendar_event_object(obj) {
                    let (date, item) = parse_fullcalendar_event_item(obj, ctx)?;
                    let slot = days.entry(date).or_insert_with(|| (0, Vec::new()));
                    slot.0 = slot.0.saturating_add(1);
                    slot.1.push(item);
                } else {
                    let raw_date = extract_str(obj, &["date", "rq", "hdrq", "day"])
                        .ok_or_else(|| malformed(ctx, "calendar entry missing date field"))?;
                    let date = normalize_date_str(&raw_date)
                        .ok_or_else(|| malformed(ctx, "calendar entry has invalid date"))?;
                    let count = extract_u64(obj, &["count", "sl", "num", "total"])
                        .and_then(|c| u32::try_from(c).ok())
                        .or_else(|| {
                            obj.get("hasEvents")
                                .or_else(|| obj.get("hasEvent"))
                                .and_then(value_as_bool)
                                .map(u32::from)
                        })
                        .unwrap_or(1);
                    days.insert(date, (count, Vec::new()));
                }
            }
            _ => {
                return Err(malformed(
                    ctx,
                    "unexpected element type in month calendar array",
                ));
            }
        }
    }
    Ok(())
}

/// Parses event category filter options from [`EVENTS_FILTER_CATEGORY_PATH`].
pub fn parse_event_categories(body: &str) -> Result<Vec<InfoEventCategoryOption>, InfoEventsError> {
    const CTX: &str = "event_categories";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    let rows = if container.is_null()
        || root
            .as_object()
            .is_some_and(|o| o.get("object").is_some_and(Value::is_null))
    {
        return Ok(Vec::new());
    } else if let Some(arr) = container.as_array() {
        arr
    } else if let Some(obj) = container.as_object() {
        obj.get("resultList")
            .or_else(|| obj.get("hdlxList"))
            .or_else(|| obj.get("list"))
            .or_else(|| obj.get("rows"))
            .or_else(|| obj.get("records"))
            .or_else(|| obj.get("items"))
            .or_else(|| obj.get("data"))
            .or_else(|| obj.get("children"))
            .and_then(Value::as_array)
            .ok_or_else(|| malformed(CTX, "missing category array"))?
    } else {
        return Err(malformed(CTX, "expected array or object for categories"));
    };

    rows.iter()
        .map(|row| parse_category_node(row, 0, CTX))
        .collect()
}

fn parse_category_node(
    value: &Value,
    depth: usize,
    ctx: &'static str,
) -> Result<InfoEventCategoryOption, InfoEventsError> {
    if depth > MAX_CATEGORY_DEPTH {
        return Err(malformed(ctx, "category tree exceeds maximum nesting depth"));
    }
    let obj = value
        .as_object()
        .ok_or_else(|| malformed(ctx, "category node must be an object"))?;

    let code = extract_str(obj, &["code", "hdlxm", "id", "dm", "value"])
        .ok_or_else(|| malformed(ctx, "category node missing code"))?;
    let name_raw = extract_str(obj, &["name", "hdlxmc", "mc", "text", "label"])
        .ok_or_else(|| malformed(ctx, "category node missing name"))?;
    let name = clean_plain_text(&name_raw);
    let count = extract_u64(obj, &["count", "sl", "num", "total"]);

    let children = match obj
        .get("children")
        .or_else(|| obj.get("childList"))
        .or_else(|| obj.get("subList"))
        .or_else(|| obj.get("nodes"))
    {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|child| parse_category_node(child, depth + 1, ctx))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(malformed(ctx, "category children field must be an array")),
    };

    Ok(InfoEventCategoryOption {
        code,
        name,
        count,
        children,
    })
}

/// Parses publishing department filter options from [`EVENTS_FILTER_DEPARTMENT_PATH`].
pub fn parse_event_departments(
    body: &str,
) -> Result<Vec<InfoEventDepartmentOption>, InfoEventsError> {
    const CTX: &str = "event_departments";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    let rows = if container.is_null()
        || root
            .as_object()
            .is_some_and(|o| o.get("object").is_some_and(Value::is_null))
    {
        return Ok(Vec::new());
    } else if let Some(arr) = container.as_array() {
        arr
    } else if let Some(obj) = container.as_object() {
        obj.get("resultList")
            .or_else(|| obj.get("fbdwList"))
            .or_else(|| obj.get("list"))
            .or_else(|| obj.get("rows"))
            .or_else(|| obj.get("records"))
            .or_else(|| obj.get("items"))
            .or_else(|| obj.get("data"))
            .and_then(Value::as_array)
            .ok_or_else(|| malformed(CTX, "missing department array"))?
    } else {
        return Err(malformed(CTX, "expected array or object for departments"));
    };

    let mut departments = Vec::with_capacity(rows.len());
    for row in rows {
        let obj = row
            .as_object()
            .ok_or_else(|| malformed(CTX, "department item must be an object"))?;
        let code = extract_str(obj, &["id", "fbdwnm", "code", "dm", "value"])
            .ok_or_else(|| malformed(CTX, "department item missing code/id"))?;
        let name_raw = extract_str(obj, &["text", "fbdwmc", "name", "mc", "label"])
            .ok_or_else(|| malformed(CTX, "department item missing name/text"))?;
        departments.push(InfoEventDepartmentOption {
            code,
            name: clean_plain_text(&name_raw),
        });
    }
    Ok(departments)
}

/// Parses saved subscription rules from [`EVENTS_SUBSCRIBE_RULES_PATH`].
pub fn parse_event_subscription_rules(
    body: &str,
) -> Result<Vec<InfoEventSubscriptionRule>, InfoEventsError> {
    const CTX: &str = "event_subscription_rules";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    let rows = if container.is_null()
        || root
            .as_object()
            .is_some_and(|o| o.get("object").is_some_and(Value::is_null))
    {
        return Ok(Vec::new());
    } else if let Some(arr) = container.as_array() {
        arr
    } else if let Some(obj) = container.as_object() {
        obj.get("resultList")
            .or_else(|| obj.get("list"))
            .or_else(|| obj.get("data"))
            .and_then(Value::as_array)
            .ok_or_else(|| malformed(CTX, "missing subscription rules array"))?
    } else {
        return Err(malformed(
            CTX,
            "expected array or object for subscription rules",
        ));
    };

    let mut rules = Vec::with_capacity(rows.len());
    for row in rows {
        let obj = row
            .as_object()
            .ok_or_else(|| malformed(CTX, "subscription rule must be an object"))?;
        let id = extract_str(obj, &["dyid", "id"])
            .ok_or_else(|| malformed(CTX, "subscription rule missing dyid/id"))?;

        let categories = extract_string_list(
            obj,
            &["hdlxmcList", "hdlxList", "lmmcList", "categories"],
        );
        let departments = extract_string_list(
            obj,
            &[
                "fbdwmcList",
                "fbdwList",
                "zbdwmcList",
                "zbdwmList",
                "departments",
            ],
        );
        let keyword = extract_str(obj, &["bt", "keyword"])
            .map(|s| clean_plain_text(&s))
            .filter(|s| !s.is_empty());

        rules.push(InfoEventSubscriptionRule {
            id,
            categories,
            departments,
            keyword,
        });
    }
    Ok(rules)
}

/// Parses hot tag suggestions returned by [`EVENTS_SUBSCRIBE_HOT_TAGS_PATH`].
pub fn parse_event_hot_tags(body: &str) -> Result<Vec<String>, InfoEventsError> {
    const CTX: &str = "event_hot_tags";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    let rows = if container.is_null()
        || root
            .as_object()
            .is_some_and(|o| o.get("object").is_some_and(Value::is_null))
    {
        return Ok(Vec::new());
    } else if let Some(arr) = container.as_array() {
        arr
    } else if let Some(obj) = container.as_object() {
        obj.get("resultList")
            .or_else(|| obj.get("list"))
            .or_else(|| obj.get("data"))
            .or_else(|| obj.get("bqList"))
            .and_then(Value::as_array)
            .ok_or_else(|| malformed(CTX, "missing hot tags array"))?
    } else {
        return Err(malformed(CTX, "expected array or object for hot tags"));
    };

    let mut out = Vec::with_capacity(rows.len());
    let mut seen = HashSet::new();
    for row in rows {
        let maybe_tag = match row {
            Value::String(s) => Some(clean_plain_text(s)),
            Value::Object(obj) => {
                extract_str(obj, &["bq", "bqmc", "name", "mc", "text", "label", "value"])
                    .map(|s| clean_plain_text(&s))
            }
            _ => None,
        };
        if let Some(tag) = maybe_tag.filter(|s| !s.is_empty()) {
            if seen.insert(tag.clone()) {
                out.push(tag);
            }
        }
    }
    Ok(out)
}

/// Parses the JSON response returned by event write endpoints (favorite, like,
/// add/delete subscription).
pub fn parse_event_write_result(body: &str) -> Result<InfoEventWriteResult, InfoEventsError> {
    const CTX: &str = "event_write_result";
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PAYLOAD_BYTES {
        return Err(malformed(CTX, "empty or oversized write response"));
    }
    if looks_like_login_html(trimmed) {
        return Err(InfoEventsError::LoginRequired);
    }
    if looks_like_html(trimmed) {
        return Err(InfoEventsError::HtmlPage);
    }

    let value: Value = serde_json::from_str(trimmed)
        .map_err(|err| malformed(CTX, format!("invalid JSON: {err}")))?;
    let obj = value
        .as_object()
        .ok_or_else(|| malformed(CTX, "write response must be a JSON object"))?;

    let message = extract_str(obj, &["msg", "message", "errorMsg"])
        .map(|s| clean_plain_text(&s))
        .filter(|s| !s.is_empty());

    if let Some(msg) = &message {
        if message_indicates_login_required(msg) {
            return Err(InfoEventsError::LoginRequired);
        }
    }

    let object_id = obj.get("object").and_then(|v| match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Object(inner) => extract_str(inner, &["dyid", "hdrcid", "id"]),
        _ => None,
    });

    if let Some(result_str) = obj.get("result").and_then(Value::as_str) {
        let lower = result_str.trim().to_ascii_lowercase();
        return match lower.as_str() {
            "success" | "ok" | "true" => Ok(InfoEventWriteResult {
                accepted: true,
                message,
                object_id,
            }),
            "error" | "fail" | "false" => Ok(InfoEventWriteResult {
                accepted: false,
                message,
                object_id,
            }),
            _ => Err(malformed(
                CTX,
                format!("unrecognized `result` value `{result_str}`"),
            )),
        };
    }

    if let Some(success_bool) = obj.get("success").and_then(Value::as_bool) {
        return Ok(InfoEventWriteResult {
            accepted: success_bool,
            message,
            object_id,
        });
    }

    if let Some(code) = obj.get("code").and_then(Value::as_i64) {
        if code == 401 || code == 403 {
            return Err(InfoEventsError::LoginRequired);
        }
        return Ok(InfoEventWriteResult {
            accepted: code == 0 || code == 200,
            message,
            object_id,
        });
    }

    Err(malformed(
        CTX,
        "write response missing `result`, `success`, or `code` field",
    ))
}

// ---------------------------------------------------------------------------
// SSR Detail HTML parser
// ---------------------------------------------------------------------------

/// Parses the SSR HTML detail page from [`EVENTS_DETAIL_PATH`] (`?hdrc_id={id}`).
///
/// Extracts event metadata, the `#jj_ch` body (unescaping double-encoded HTML
/// entities when present), external registration URLs for WebView handoff, and
/// related campus event links.
pub fn parse_event_detail_html(
    event_id: &str,
    html: &str,
) -> Result<InfoEventDetail, InfoEventsError> {
    const CTX: &str = "event_detail_html";
    let clean_id = event_id.trim();
    if clean_id.is_empty() || clean_id.chars().any(char::is_control) {
        return Err(InfoEventsError::InvalidInput {
            field: "event_id".to_owned(),
            reason: "must be a non-empty identifier without control characters".to_owned(),
        });
    }
    if html.trim().is_empty() || html.len() > MAX_PAYLOAD_BYTES {
        return Err(malformed(CTX, "empty or oversized HTML document"));
    }
    if looks_like_login_html(html) {
        return Err(InfoEventsError::LoginRequired);
    }

    let document = Html::parse_document(html);

    let title = select_first_text(
        &document,
        &[
            "#bt",
            ".detail-title",
            ".hd-title",
            ".event-title",
            ".title h1",
            "h1",
            "h2",
        ],
    )
    .or_else(|| {
        select_first_text(&document, &["title"]).map(|t| strip_site_title_suffix(&t))
    })
    .filter(|t| !t.is_empty())
    .ok_or_else(|| malformed(CTX, "could not locate event title in detail HTML"))?;

    let title_en = select_first_text(&document, &["#bt_en", ".detail-title-en", ".hd-title-en"]);

    let mut date = select_first_text(&document, &["#hdrq", "[data-field='hdrq']"])
        .and_then(|s| normalize_date_str(&s))
        .unwrap_or_default();
    let mut start_time = select_first_text(&document, &["#kssj", "[data-field='kssj']"])
        .and_then(|s| normalize_time_str(&s));
    let mut end_time = select_first_text(&document, &["#jssj", "[data-field='jssj']"])
        .and_then(|s| normalize_time_str(&s));
    let mut location = select_first_text(&document, &["#hddd", "[data-field='hddd']"]);
    let mut speaker = select_first_text(&document, &["#bgr", "[data-field='bgr']"]);
    let mut organizer = select_first_text(&document, &["#zbdw", "[data-field='zbdw']"]);
    let mut publisher_name = select_first_text(&document, &["#fbdwmc", "[data-field='fbdwmc']"]);
    let mut category_name = select_first_text(&document, &["#hdlxmc", "[data-field='hdlxmc']"]);
    let category_code = select_first_attr(&document, &["#hdlxm", "[data-hdlxm]"], &["value", "data-hdlxm"]);
    let publisher_code = select_first_attr(&document, &["#fbdwnm", "[data-fbdwnm]"], &["value", "data-fbdwnm"]);
    let cover_file_id = select_first_attr(&document, &["#btwjid", "[data-btwjid]"], &["value", "data-btwjid"]);

    let is_favorited = select_first_attr(&document, &["#sfgz", "[data-sfgz]"], &["value", "data-sfgz"])
        .as_deref()
        .map(str_as_bool)
        .unwrap_or(false)
        || Selector::parse(".fbtn.collect.focus")
            .ok()
            .is_some_and(|sel| document.select(&sel).next().is_some());
    let is_subscribed = select_first_attr(&document, &["#sfdy", "[data-sfdy]"], &["value", "data-sfdy"])
        .as_deref()
        .map(str_as_bool)
        .unwrap_or(false);

    let mut tags = extract_html_tags(&document);

    // Extract metadata from labeled rows/items (e.g. "活动时间：2026-10-20 14:00-16:00"
    // or `<div class="items"><div class="item"><div class="name">...</div><div class="name_inf">...</div></div></div>`).
    for (label, value) in extract_labeled_metadata(&document) {
        let label_clean = label.trim();
        let value_clean = clean_plain_text(&value);
        if value_clean.is_empty() {
            continue;
        }
        if matches_any_label(
            label_clean,
            &["活动时间", "报告时间", "答辩时间", "时间", "日期", "Time", "Date"],
        ) {
            let (parsed_date, parsed_start, parsed_end) = parse_datetime_range(&value_clean);
            if date.is_empty() {
                if let Some(d) = parsed_date {
                    date = d;
                }
            }
            if start_time.is_none() {
                start_time = parsed_start;
            }
            if end_time.is_none() {
                end_time = parsed_end;
            }
        } else if location.is_none()
            && matches_any_label(
                label_clean,
                &["活动地点", "报告地点", "答辩地点", "地点", "场地", "Location", "Venue"],
            )
        {
            location = Some(value_clean);
        } else if speaker.is_none()
            && matches_any_label(
                label_clean,
                &["主讲人", "报告人", "答辩人", "演讲人", "嘉宾", "Speaker"],
            )
        {
            speaker = Some(value_clean);
        } else if organizer.is_none()
            && matches_any_label(
                label_clean,
                &["主办单位", "培养单位", "主办方", "承办单位", "Organizer"],
            )
        {
            organizer = Some(value_clean);
        } else if publisher_name.is_none()
            && matches_any_label(label_clean, &["发布单位", "发布部门", "Publisher"])
        {
            publisher_name = Some(value_clean);
        } else if category_name.is_none()
            && matches_any_label(label_clean, &["活动类型", "类别", "分类", "Category"])
        {
            category_name = Some(value_clean);
        } else if tags.is_empty() && matches_any_label(label_clean, &["标签", "关键词", "Tags"]) {
            tags = split_tags(&value_clean);
        }
    }

    // Body extraction: prefer `#jj_ch`, falling back to common content containers.
    let (body_html, body_text) = extract_detail_body(&document);
    let external_links = extract_external_links(&body_html, &body_text);
    let related_events = extract_related_events(&document, clean_id);
    let attachments = extract_detail_attachments(&document);

    let summary_text = if body_text.is_empty() {
        None
    } else {
        Some(body_text.clone())
    };

    let event = InfoEventItem {
        id: clean_id.to_owned(),
        title,
        title_en,
        category_code,
        category_name,
        event_type_en: None,
        date,
        start_time,
        end_time,
        location,
        speaker,
        organizer,
        publisher_code,
        publisher_name,
        department_en: None,
        summary_text,
        tags,
        is_favorited,
        is_subscribed,
        cover_file_id,
        online_url: None,
        handout_url: None,
    };

    Ok(InfoEventDetail {
        event,
        body_text,
        body_html,
        external_links,
        related_events,
        attachments,
    })
}

// ---------------------------------------------------------------------------
// RFC 5545 `.ics` Calendar Export
// ---------------------------------------------------------------------------

/// Exports a single [`InfoEventItem`] to an RFC 5545 `.ics` (`VCALENDAR` /
/// `VEVENT`) string using `Asia/Shanghai` (`+08:00`) timestamps.
///
/// - When `start_time` is present and `end_time` is empty (or invalid / before
///   start), the duration defaults to `+2h`.
/// - When `start_time` is absent, an all-day `VALUE=DATE` event is emitted.
/// - `SUMMARY`, `LOCATION`, and `DESCRIPTION` are RFC 5545 TEXT-escaped and all
///   lines are folded at 75 octets on UTF-8 character boundaries with CRLF
///   (`\r\n`) endings.
pub fn export_event_to_ics(event: &InfoEventItem) -> String {
    let mut lines: Vec<String> = Vec::with_capacity(24);
    lines.push("BEGIN:VCALENDAR".to_owned());
    lines.push("VERSION:2.0".to_owned());
    lines.push("PRODID:-//THUKit//Tsinghua Campus Events//EN".to_owned());
    lines.push("CALSCALE:GREGORIAN".to_owned());
    lines.push("METHOD:PUBLISH".to_owned());

    // VTIMEZONE for Asia/Shanghai (+08:00)
    lines.push("BEGIN:VTIMEZONE".to_owned());
    lines.push("TZID:Asia/Shanghai".to_owned());
    lines.push("BEGIN:STANDARD".to_owned());
    lines.push("DTSTART:19700101T000000".to_owned());
    lines.push("TZOFFSETFROM:+0800".to_owned());
    lines.push("TZOFFSETTO:+0800".to_owned());
    lines.push("TZNAME:CST".to_owned());
    lines.push("END:STANDARD".to_owned());
    lines.push("END:VTIMEZONE".to_owned());

    lines.push("BEGIN:VEVENT".to_owned());

    let uid_id = sanitize_ics_uid(&event.id);
    lines.push(format!("UID:hdrc-{uid_id}@info.tsinghua.edu.cn"));

    let parsed_date = NaiveDate::parse_from_str(event.date.trim(), "%Y-%m-%d").ok();
    let parsed_start_time = event
        .start_time
        .as_deref()
        .and_then(parse_hms_time);
    let parsed_end_time = event
        .end_time
        .as_deref()
        .and_then(parse_hms_time);

    let beijing_tz = FixedOffset::east_opt(BEIJING_OFFSET_SECONDS).expect("valid +08:00 offset");

    match (parsed_date, parsed_start_time) {
        (Some(date), Some(start_t)) => {
            let start_dt = NaiveDateTime::new(date, start_t);
            let end_dt = match parsed_end_time {
                Some(end_t) if end_t > start_t => NaiveDateTime::new(date, end_t),
                _ => start_dt + Duration::hours(2),
            };

            let dtstamp_utc = beijing_tz
                .from_local_datetime(&start_dt)
                .single()
                .map(|dt| dt.to_utc().format("%Y%m%dT%H%M%SZ").to_string())
                .unwrap_or_else(|| "19700101T000000Z".to_owned());

            lines.push(format!("DTSTAMP:{dtstamp_utc}"));
            lines.push(format!(
                "DTSTART;TZID=Asia/Shanghai:{}",
                start_dt.format("%Y%m%dT%H%M%S")
            ));
            lines.push(format!(
                "DTEND;TZID=Asia/Shanghai:{}",
                end_dt.format("%Y%m%dT%H%M%S")
            ));
        }
        (Some(date), None) => {
            let midnight = NaiveDateTime::new(date, NaiveTime::MIN);
            let dtstamp_utc = beijing_tz
                .from_local_datetime(&midnight)
                .single()
                .map(|dt| dt.to_utc().format("%Y%m%dT%H%M%SZ").to_string())
                .unwrap_or_else(|| "19700101T000000Z".to_owned());
            let next_day = date + Duration::days(1);

            lines.push(format!("DTSTAMP:{dtstamp_utc}"));
            lines.push(format!("DTSTART;VALUE=DATE:{}", date.format("%Y%m%d")));
            lines.push(format!("DTEND;VALUE=DATE:{}", next_day.format("%Y%m%d")));
        }
        (None, _) => {
            lines.push("DTSTAMP:19700101T000000Z".to_owned());
        }
    }

    lines.push(format!("SUMMARY:{}", escape_ics_text(&event.title)));

    if let Some(loc) = event
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("LOCATION:{}", escape_ics_text(loc)));
    }

    let description = build_ics_description(event);
    if !description.is_empty() {
        lines.push(format!("DESCRIPTION:{}", escape_ics_text(&description)));
    }

    let mut categories = Vec::new();
    if let Some(cat) = event
        .category_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        categories.push(escape_ics_text(cat));
    }
    for tag in &event.tags {
        let trimmed = tag.trim();
        if !trimmed.is_empty() {
            categories.push(escape_ics_text(trimmed));
        }
    }
    if !categories.is_empty() {
        lines.push(format!("CATEGORIES:{}", categories.join(",")));
    }

    if !event.id.trim().is_empty() {
        lines.push(format!(
            "URL:https://info.tsinghua.edu.cn{EVENTS_DETAIL_PATH}?hdrc_id={}",
            event.id.trim()
        ));
    }

    lines.push("END:VEVENT".to_owned());
    lines.push("END:VCALENDAR".to_owned());

    let mut out = String::new();
    for line in lines {
        out.push_str(&fold_ics_line(&line));
        out.push_str("\r\n");
    }
    out
}

fn build_ics_description(event: &InfoEventItem) -> String {
    let mut parts = Vec::new();
    if let Some(speaker) = event
        .speaker
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("主讲人: {speaker}"));
    }
    if let Some(organizer) = event
        .organizer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("主办单位: {organizer}"));
    }
    if let Some(summary) = event
        .summary_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(summary.to_owned());
    }
    parts.join("\n")
}

fn sanitize_ics_uid(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if cleaned.is_empty() {
        "unknown".to_owned()
    } else {
        cleaned
    }
}

/// Escapes RFC 5545 §3.3.11 `TEXT` characters (`\`, `;`, `,`, and newlines).
fn escape_ics_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Folds a logical content line at 75 octets on UTF-8 character boundaries
/// using `\r\n ` continuation lines (RFC 5545 §3.1).
fn fold_ics_line(line: &str) -> String {
    if line.len() <= ICS_MAX_LINE_OCTETS {
        return line.to_owned();
    }

    let mut out = String::with_capacity(line.len() + 16);
    let mut current_octets = 0usize;

    for ch in line.chars() {
        let ch_len = ch.len_utf8();
        if current_octets + ch_len > ICS_MAX_LINE_OCTETS && current_octets > 0 {
            out.push_str("\r\n ");
            current_octets = 1; // leading single space counts toward line octets
        }
        out.push(ch);
        current_octets += ch_len;
    }
    out
}

fn parse_hms_time(raw: &str) -> Option<NaiveTime> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    NaiveTime::parse_from_str(trimmed, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(trimmed, "%H:%M"))
        .ok()
}

// ---------------------------------------------------------------------------
// Internal parsing helpers
// ---------------------------------------------------------------------------

fn malformed(context: &'static str, detail: impl Into<String>) -> InfoEventsError {
    InfoEventsError::MalformedPayload {
        context,
        detail: detail.into(),
    }
}

fn parse_json_envelope(body: &str, ctx: &'static str) -> Result<Value, InfoEventsError> {
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PAYLOAD_BYTES {
        return Err(malformed(ctx, "empty or oversized payload"));
    }
    if looks_like_login_html(trimmed) {
        return Err(InfoEventsError::LoginRequired);
    }
    if looks_like_html(trimmed) {
        return Err(InfoEventsError::HtmlPage);
    }

    let value: Value = serde_json::from_str(trimmed)
        .map_err(|err| malformed(ctx, format!("invalid JSON: {err}")))?;

    if let Some(root) = value.as_object() {
        if let Some(result) = root.get("result").and_then(Value::as_str) {
            let lower = result.trim().to_ascii_lowercase();
            if lower == "error" || lower == "fail" || lower == "false" {
                let message = extract_str(root, &["msg", "message", "errorMsg"])
                    .map(|s| clean_plain_text(&s))
                    .unwrap_or_else(|| "request failed".to_owned());
                if message_indicates_login_required(&message) {
                    return Err(InfoEventsError::LoginRequired);
                }
                return Err(InfoEventsError::BusinessFailure { message });
            }
        }
        if let Some(code) = root.get("code").and_then(Value::as_i64) {
            if code == 401 || code == 403 {
                return Err(InfoEventsError::LoginRequired);
            }
        }
        if let Some(msg) = extract_str(root, &["msg", "message"]) {
            if root.get("object").is_none()
                && root.get("resultList").is_none()
                && root.get("daylist").is_none()
                && message_indicates_login_required(&msg)
            {
                return Err(InfoEventsError::LoginRequired);
            }
        }
    }

    Ok(value)
}

fn unwrap_object_container(root: &Value) -> &Value {
    root.as_object()
        .and_then(|obj| obj.get("object").or_else(|| obj.get("data")))
        .filter(|v| !v.is_null())
        .unwrap_or(root)
}

fn parse_date_groups_or_flat_items(
    entries: &[Value],
    is_grouped_hint: bool,
    ctx: &'static str,
) -> Result<Vec<InfoEventDateGroup>, InfoEventsError> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }

    let first_is_group = entries.first().and_then(Value::as_object).is_some_and(|o| {
        o.contains_key("hdrcList")
            || o.contains_key("hdList")
            || o.contains_key("eventList")
            || o.contains_key("list")
            || o.contains_key("events")
            || (is_grouped_hint && o.contains_key("date"))
    });

    if first_is_group {
        let mut groups = Vec::with_capacity(entries.len());
        for entry in entries {
            let obj = entry
                .as_object()
                .ok_or_else(|| malformed(ctx, "date group entry must be an object"))?;
            let date_label = extract_str(obj, &["date", "hdrq", "rq", "dateLabel"])
                .map(|s| normalize_date_str(&s).unwrap_or(s))
                .unwrap_or_default();
            let raw_items = obj
                .get("hdrcList")
                .or_else(|| obj.get("hdList"))
                .or_else(|| obj.get("list"))
                .or_else(|| obj.get("eventList"))
                .or_else(|| obj.get("events"))
                .or_else(|| obj.get("resultList"))
                .and_then(Value::as_array)
                .ok_or_else(|| malformed(ctx, "date group missing nested event list"))?;

            let mut events = Vec::with_capacity(raw_items.len());
            for item_val in raw_items {
                let mut item = parse_event_or_wrapped_item(item_val, &date_label, ctx)?;
                if item.date.is_empty() && !date_label.is_empty() {
                    item.date = date_label.clone();
                }
                events.push(item);
            }
            groups.push(InfoEventDateGroup { date_label, events });
        }
        return Ok(groups);
    }

    // Flat array of event objects — group by `date` while preserving order.
    let mut groups: Vec<InfoEventDateGroup> = Vec::new();
    let mut index_by_date: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();

    for entry in entries {
        let item = parse_event_or_wrapped_item(entry, "", ctx)?;
        let key = item.date.clone();
        if let Some(&idx) = index_by_date.get(&key) {
            groups[idx].events.push(item);
        } else {
            let idx = groups.len();
            index_by_date.insert(key.clone(), idx);
            groups.push(InfoEventDateGroup {
                date_label: key,
                events: vec![item],
            });
        }
    }

    Ok(groups)
}

/// Parses either a flat event JSON object or a wrapper object containing a
/// nested `tipitem` object (e.g. `week/calendar` `items[].tipitem`), merging
/// outer fields such as `onlineUrl`, `handOutUrl`, `start`, `end`, `title`,
/// and `hdrcid` when absent from the inner object.
fn parse_event_or_wrapped_item(
    value: &Value,
    fallback_date: &str,
    ctx: &'static str,
) -> Result<InfoEventItem, InfoEventsError> {
    let obj = value
        .as_object()
        .ok_or_else(|| malformed(ctx, "event item must be a JSON object"))?;

    if let Some(tip_obj) = obj.get("tipitem").and_then(Value::as_object) {
        let mut merged = tip_obj.clone();
        if extract_str(&merged, &["hdrcid", "id", "hdid"]).is_none() {
            if let Some(id) = extract_str(obj, &["hdrcid", "id", "hdid"]) {
                merged.insert("hdrcid".to_owned(), Value::String(id));
            }
        }
        if extract_str(&merged, &["bt", "title"]).is_none() {
            if let Some(title) = extract_str(obj, &["bt", "title"]) {
                merged.insert("bt".to_owned(), Value::String(title));
            }
        }
        let mut item = parse_event_item(&Value::Object(merged), ctx)?;
        if item.date.is_empty() {
            if let Some(d) = extract_str(obj, &["hdrq", "date", "start", "kssj"])
                .and_then(|s| normalize_date_str(&s))
            {
                item.date = d;
            } else if !fallback_date.is_empty() {
                item.date = fallback_date.to_owned();
            }
        }
        if item.start_time.is_none() {
            item.start_time = extract_str(obj, &["kssj", "start", "startTime"])
                .and_then(|s| normalize_time_str(&s));
        }
        if item.end_time.is_none() {
            item.end_time = extract_str(obj, &["jssj", "end", "endTime"])
                .and_then(|s| normalize_time_str(&s));
        }
        if item.online_url.is_none() {
            item.online_url = extract_str(obj, &["onlineUrl", "online_url", "zblj", "liveUrl"]);
        }
        if item.handout_url.is_none() {
            item.handout_url =
                extract_str(obj, &["handOutUrl", "handoutUrl", "handout_url", "zllj"]);
        }
        return Ok(item);
    }

    let mut item = parse_event_item(value, ctx)?;
    if item.date.is_empty() && !fallback_date.is_empty() {
        item.date = fallback_date.to_owned();
    }
    Ok(item)
}

fn parse_event_item(value: &Value, ctx: &'static str) -> Result<InfoEventItem, InfoEventsError> {
    let obj = value
        .as_object()
        .ok_or_else(|| malformed(ctx, "event item must be a JSON object"))?;

    let id = extract_str(obj, &["hdrcid", "id", "hdid"])
        .ok_or_else(|| malformed(ctx, "event item missing `hdrcid`/`id`"))?;
    let title_raw = extract_str(obj, &["bt", "title"])
        .ok_or_else(|| malformed(ctx, "event item missing `bt`/`title`"))?;
    let title = clean_plain_text(&title_raw);

    let title_en = extract_str(obj, &["bt_en", "btEn", "titleEn", "title_en"])
        .map(|s| clean_plain_text(&s))
        .filter(|s| !s.is_empty());

    let category_code = extract_str(obj, &["hdlxm", "categoryCode"]);
    let category_name = extract_str(obj, &["hdlxmc", "categoryName"])
        .map(|s| clean_plain_text(&s))
        .filter(|s| !s.is_empty());
    let event_type_en = extract_str(
        obj,
        &[
            "hdlxmc_en",
            "hdlxmcEn",
            "hdlxEn",
            "eventTypeEn",
            "event_type_en",
            "categoryNameEn",
        ],
    )
    .map(|s| clean_plain_text(&s))
    .filter(|s| !s.is_empty());

    let date = extract_str(obj, &["hdrq", "date", "kssj_rq", "start"])
        .map(|s| normalize_date_str(&s).unwrap_or(s))
        .unwrap_or_default();

    let start_time = extract_str(obj, &["kssj", "startTime", "start"])
        .and_then(|s| normalize_time_str(&s));
    let end_time =
        extract_str(obj, &["jssj", "endTime", "end"]).and_then(|s| normalize_time_str(&s));

    let location = extract_str(obj, &["hddd", "location"])
        .map(|s| clean_plain_text(&s))
        .filter(|s| !s.is_empty());
    let speaker = extract_str(obj, &["bgr", "speaker"])
        .map(|s| clean_plain_text(&s))
        .filter(|s| !s.is_empty());
    let organizer = extract_str(obj, &["zbdw", "organizer"])
        .map(|s| clean_plain_text(&s))
        .filter(|s| !s.is_empty());
    let publisher_code = extract_str(obj, &["fbdwnm", "publisherCode"]);
    let publisher_name = extract_str(obj, &["fbdwmc", "publisherName"])
        .map(|s| clean_plain_text(&s))
        .filter(|s| !s.is_empty());
    let department_en = extract_str(
        obj,
        &[
            "fbdwmc_en",
            "fbdwmcEn",
            "zbdw_en",
            "zbdwEn",
            "departmentEn",
            "department_en",
            "publisherNameEn",
        ],
    )
    .map(|s| clean_plain_text(&s))
    .filter(|s| !s.is_empty());

    let summary_text = extract_str(obj, &["jj_ch", "jjCh", "summary"])
        .map(|raw| html_fragment_to_plain_text(&unescape_html_entities(&raw)))
        .filter(|s| !s.is_empty());

    let tags = extract_tags_from_json(obj);

    let is_favorited = obj
        .get("sfgz")
        .or_else(|| obj.get("isFavorited"))
        .and_then(value_as_bool)
        .unwrap_or(false);
    let is_subscribed = obj
        .get("sfdy")
        .or_else(|| obj.get("isSubscribed"))
        .and_then(value_as_bool)
        .unwrap_or(false);

    let cover_file_id = extract_str(obj, &["btwjid", "coverFileId"]);
    let online_url = extract_str(obj, &["onlineUrl", "online_url", "zblj", "liveUrl"]);
    let handout_url = extract_str(obj, &["handOutUrl", "handoutUrl", "handout_url", "zllj"]);

    Ok(InfoEventItem {
        id,
        title,
        title_en,
        category_code,
        category_name,
        event_type_en,
        date,
        start_time,
        end_time,
        location,
        speaker,
        organizer,
        publisher_code,
        publisher_name,
        department_en,
        summary_text,
        tags,
        is_favorited,
        is_subscribed,
        cover_file_id,
        online_url,
        handout_url,
    })
}

fn extract_str(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for &key in keys {
        if let Some(val) = obj.get(key) {
            match val {
                Value::String(s) => {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_owned());
                    }
                }
                Value::Number(n) => return Some(n.to_string()),
                _ => {}
            }
        }
    }
    None
}

fn extract_u64(obj: &Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for &key in keys {
        if let Some(val) = obj.get(key) {
            match val {
                Value::Number(n) => {
                    if let Some(v) = n.as_u64() {
                        return Some(v);
                    }
                }
                Value::String(s) => {
                    if let Ok(v) = s.trim().parse::<u64>() {
                        return Some(v);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn extract_string_list(obj: &Map<String, Value>, keys: &[&str]) -> Vec<String> {
    for &key in keys {
        if let Some(val) = obj.get(key) {
            match val {
                Value::Array(arr) => {
                    return arr
                        .iter()
                        .filter_map(|v| match v {
                            Value::String(s) => {
                                let clean = clean_plain_text(s);
                                (!clean.is_empty()).then_some(clean)
                            }
                            Value::Object(inner) => extract_str(inner, &["mc", "name", "text", "bqmc"])
                                .map(|s| clean_plain_text(&s))
                                .filter(|s| !s.is_empty()),
                            _ => None,
                        })
                        .collect();
                }
                Value::String(s) => {
                    let parts = split_tags(s);
                    if !parts.is_empty() {
                        return parts;
                    }
                }
                _ => {}
            }
        }
    }
    Vec::new()
}

fn extract_tags_from_json(obj: &Map<String, Value>) -> Vec<String> {
    extract_string_list(obj, &["bqArray", "bqList", "bq", "tags"])
}

fn value_as_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|v| v != 0),
        Value::String(s) => Some(str_as_bool(s)),
        _ => None,
    }
}

fn str_as_bool(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "y" | "是"
    )
}

fn looks_like_html(text: &str) -> bool {
    let trimmed = text.trim_start();
    trimmed.starts_with("<!DOCTYPE")
        || trimmed.starts_with("<!doctype")
        || trimmed.starts_with("<html")
        || trimmed.starts_with("<HTML")
}

fn looks_like_login_html(text: &str) -> bool {
    if !looks_like_html(text) && !text.contains("<form") && !text.contains("<title") {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    lower.contains("id.tsinghua.edu.cn")
        || lower.contains("j_username")
        || lower.contains("i_user")
        || lower.contains("loginform")
        || text.contains("清华大学身份认证")
        || text.contains("统一身份认证")
}

fn message_indicates_login_required(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    msg.contains("登录")
        || msg.contains("会话过期")
        || msg.contains("超时")
        || lower.contains("login")
        || lower.contains("unauthorized")
        || lower.contains("session expired")
}

fn normalize_date_str(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Extract first YYYY-MM-DD or YYYY/MM/DD or YYYY.MM.DD occurrence.
    let bytes = trimmed.as_bytes();
    for start in 0..bytes.len() {
        if start + 10 <= bytes.len()
            && bytes[start..start + 4].iter().all(u8::is_ascii_digit)
            && matches!(bytes[start + 4], b'-' | b'/' | b'.')
            && bytes[start + 5..start + 7].iter().all(u8::is_ascii_digit)
            && matches!(bytes[start + 7], b'-' | b'/' | b'.')
            && bytes[start + 8..start + 10].iter().all(u8::is_ascii_digit)
        {
            let candidate = format!(
                "{}-{}-{}",
                &trimmed[start..start + 4],
                &trimmed[start + 5..start + 7],
                &trimmed[start + 8..start + 10]
            );
            if NaiveDate::parse_from_str(&candidate, "%Y-%m-%d").is_ok() {
                return Some(candidate);
            }
        }
    }
    // Also handle Chinese date format YYYY年M月D日.
    if let Some(y_pos) = trimmed.find('年') {
        let before_y = &trimmed[..y_pos];
        let year_str: String = before_y
            .chars()
            .rev()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if year_str.len() == 4 {
            let after_y = &trimmed[y_pos + '年'.len_utf8()..];
            if let Some(m_pos) = after_y.find('月') {
                let month_str = after_y[..m_pos].trim();
                let after_m = &after_y[m_pos + '月'.len_utf8()..];
                let day_str: String = after_m
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if let (Ok(y), Ok(m), Ok(d)) = (
                    year_str.parse::<i32>(),
                    month_str.parse::<u32>(),
                    day_str.parse::<u32>(),
                ) {
                    if let Some(date) = NaiveDate::from_ymd_opt(y, m, d) {
                        return Some(date.format("%Y-%m-%d").to_string());
                    }
                }
            }
        }
    }
    None
}

fn normalize_time_str(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Find HH:MM or HH:MM:SS inside the string (handles full datetime strings too).
    let bytes = trimmed.as_bytes();
    for start in 0..bytes.len() {
        if start + 5 <= bytes.len()
            && bytes[start].is_ascii_digit()
            && bytes[start + 1].is_ascii_digit()
            && bytes[start + 2] == b':'
            && bytes[start + 3].is_ascii_digit()
            && bytes[start + 4].is_ascii_digit()
        {
            if start + 8 <= bytes.len()
                && bytes[start + 5] == b':'
                && bytes[start + 6].is_ascii_digit()
                && bytes[start + 7].is_ascii_digit()
            {
                let cand = &trimmed[start..start + 8];
                if NaiveTime::parse_from_str(cand, "%H:%M:%S").is_ok() {
                    return Some(cand.to_owned());
                }
            }
            let cand = &trimmed[start..start + 5];
            if NaiveTime::parse_from_str(cand, "%H:%M").is_ok() {
                return Some(cand.to_owned());
            }
        }
    }
    None
}

fn parse_datetime_range(text: &str) -> (Option<String>, Option<String>, Option<String>) {
    let date = normalize_date_str(text);
    let mut times = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 5 <= bytes.len() {
        if bytes[i].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2] == b':'
            && bytes[i + 3].is_ascii_digit()
            && bytes[i + 4].is_ascii_digit()
        {
            if i + 8 <= bytes.len()
                && bytes[i + 5] == b':'
                && bytes[i + 6].is_ascii_digit()
                && bytes[i + 7].is_ascii_digit()
            {
                let cand = &text[i..i + 8];
                if NaiveTime::parse_from_str(cand, "%H:%M:%S").is_ok() {
                    times.push(cand.to_owned());
                    i += 8;
                    continue;
                }
            }
            let cand = &text[i..i + 5];
            if NaiveTime::parse_from_str(cand, "%H:%M").is_ok() {
                times.push(cand.to_owned());
                i += 5;
                continue;
            }
        }
        i += 1;
    }
    let start_time = times.first().cloned();
    let end_time = times.get(1).cloned();
    (date, start_time, end_time)
}

// ---------------------------------------------------------------------------
// HTML entity unescaping & DOM helpers
// ---------------------------------------------------------------------------

/// Unescapes HTML entities (named, decimal, and hex), performing up to two
/// passes to handle Info Portal's double-escaped rich text (`&amp;lt;p&amp;gt;`
/// or `&lt;p&gt;`).
pub fn unescape_html_entities(input: &str) -> String {
    let once = unescape_html_entities_once(input);
    if once != input && once.contains('&') {
        unescape_html_entities_once(&once)
    } else {
        once
    }
}

fn unescape_html_entities_once(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        if let Some(semi_idx) = after_amp.find(';') {
            if semi_idx > 0 && semi_idx <= 12 {
                let entity = &after_amp[..semi_idx];
                if let Some(decoded) = decode_html_entity(entity) {
                    out.push_str(&decoded);
                    rest = &after_amp[semi_idx + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

fn decode_html_entity(entity: &str) -> Option<String> {
    if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
        let code = u32::from_str_radix(hex, 16).ok()?;
        let ch = char::from_u32(code)?;
        return Some(ch.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let code = dec.parse::<u32>().ok()?;
        let ch = char::from_u32(code)?;
        return Some(ch.to_string());
    }
    let replacement = match entity {
        "lt" => "<",
        "gt" => ">",
        "amp" => "&",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "ldquo" => "\u{201c}",
        "rdquo" => "\u{201d}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "hellip" => "…",
        "middot" => "·",
        "copy" => "©",
        "reg" => "®",
        "times" => "×",
        "divide" => "÷",
        _ => return None,
    };
    Some(replacement.to_owned())
}

fn clean_plain_text(raw: &str) -> String {
    let unescaped = unescape_html_entities(raw);
    collapse_inline_whitespace(&unescaped)
}

fn collapse_inline_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn html_fragment_to_plain_text(html_fragment: &str) -> String {
    let fragment = Html::parse_fragment(html_fragment);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();

    collect_node_text(fragment.root_element(), &mut current, &mut lines);
    let tail = collapse_inline_whitespace(&current);
    if !tail.is_empty() {
        lines.push(tail);
    }
    lines.join("\n")
}

fn collect_node_text(element: ElementRef<'_>, current: &mut String, lines: &mut Vec<String>) {
    for child in element.children() {
        match child.value() {
            scraper::Node::Text(text) => {
                current.push_str(text);
            }
            scraper::Node::Element(el) => {
                let name = el.name();
                if matches!(name, "script" | "style" | "noscript") {
                    continue;
                }
                if name == "br" {
                    flush_line(current, lines);
                    continue;
                }
                let is_block = matches!(
                    name,
                    "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote"
                );
                if is_block {
                    flush_line(current, lines);
                }
                if let Some(child_ref) = ElementRef::wrap(child) {
                    collect_node_text(child_ref, current, lines);
                }
                if is_block {
                    flush_line(current, lines);
                }
            }
            _ => {}
        }
    }
}

fn flush_line(current: &mut String, lines: &mut Vec<String>) {
    let normalized = collapse_inline_whitespace(current);
    current.clear();
    if !normalized.is_empty() {
        lines.push(normalized);
    }
}

fn select_first_text(document: &Html, selectors: &[&str]) -> Option<String> {
    for sel_str in selectors {
        let Ok(selector) = Selector::parse(sel_str) else {
            continue;
        };
        if let Some(el) = document.select(&selector).next() {
            let text = clean_plain_text(&el.text().collect::<Vec<_>>().join(" "));
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn select_first_attr(document: &Html, selectors: &[&str], attrs: &[&str]) -> Option<String> {
    for sel_str in selectors {
        let Ok(selector) = Selector::parse(sel_str) else {
            continue;
        };
        for el in document.select(&selector) {
            for attr in attrs {
                if let Some(val) = el.value().attr(attr) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_owned());
                    }
                }
            }
        }
    }
    None
}

fn strip_site_title_suffix(title: &str) -> String {
    for sep in [" - ", " — ", " | ", "_"] {
        if let Some((head, _)) = title.split_once(sep) {
            let trimmed = head.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    title.trim().to_owned()
}

fn extract_html_tags(document: &Html) -> Vec<String> {
    let mut tags = Vec::new();
    let mut seen = HashSet::new();
    for sel_str in [
        ".type .tags span",
        ".tag-item",
        ".bq-item",
        ".hd-tags span",
        ".event-tags span",
    ] {
        let Ok(selector) = Selector::parse(sel_str) else {
            continue;
        };
        for el in document.select(&selector) {
            let tag = clean_plain_text(&el.text().collect::<Vec<_>>().join(" "));
            if !tag.is_empty() && seen.insert(tag.clone()) {
                tags.push(tag);
            }
        }
    }
    tags
}

fn extract_labeled_metadata(document: &Html) -> Vec<(String, String)> {
    let mut pairs = Vec::new();

    // 0. Info Portal SSR detail card items:
    //    `<div class="items ..."><div class="item ..."><div class="name">...</div><div class="name_inf">...</div></div></div>`
    if let (Ok(item_sel), Ok(name_sel), Ok(val_sel)) = (
        Selector::parse(".items .item"),
        Selector::parse(".name"),
        Selector::parse(".name_inf"),
    ) {
        for item in document.select(&item_sel) {
            let label = item
                .select(&name_sel)
                .next()
                .map(|el| clean_plain_text(&el.text().collect::<Vec<_>>().join(" ")))
                .map(|s| s.trim_end_matches([':', '：']).trim().to_owned())
                .unwrap_or_default();
            let value = item
                .select(&val_sel)
                .next()
                .map(|el| clean_plain_text(&el.text().collect::<Vec<_>>().join(" ")))
                .unwrap_or_default();
            if !label.is_empty() && !value.is_empty() {
                pairs.push((label, value));
            }
        }
    }

    // 1. Table rows with <th>/<td> or <td>/<td> pairs.
    if let Ok(tr_sel) = Selector::parse("tr") {
        if let Ok(cell_sel) = Selector::parse("th, td") {
            for tr in document.select(&tr_sel) {
                let cells: Vec<String> = tr
                    .select(&cell_sel)
                    .map(|c| clean_plain_text(&c.text().collect::<Vec<_>>().join(" ")))
                    .collect();
                if cells.len() == 2 && !cells[0].is_empty() && !cells[1].is_empty() {
                    let label = cells[0].trim_end_matches([':', '：']).trim().to_owned();
                    pairs.push((label, cells[1].clone()));
                }
            }
        }
    }

    // 2. Inline label/value lines in metadata containers.
    if let Ok(item_sel) = Selector::parse(".detail-info li, .detail-info p, .hd-info li, .hd-info p, .event-meta li, .event-meta p, .info-item") {
        for el in document.select(&item_sel) {
            let text = clean_plain_text(&el.text().collect::<Vec<_>>().join(" "));
            if let Some((label, value)) = split_label_value(&text) {
                pairs.push((label, value));
            }
        }
    }

    pairs
}

fn extract_detail_attachments(document: &Html) -> Vec<InfoEventAttachment> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let Ok(a_sel) = Selector::parse("dl.accessori dd a, dl.accessori a") else {
        return out;
    };

    for a in document.select(&a_sel) {
        let name = clean_plain_text(&a.text().collect::<Vec<_>>().join(" "));
        let name = if name.is_empty() {
            a.value()
                .attr("title")
                .map(clean_plain_text)
                .unwrap_or_default()
        } else {
            name
        };
        if name.is_empty() {
            continue;
        }

        let href = a.value().attr("href").map(str::trim).unwrap_or("");
        let url = if !href.is_empty()
            && href != "#"
            && !href.to_ascii_lowercase().starts_with("javascript:")
        {
            Some(href.to_owned())
        } else {
            None
        };

        let wjid = ["data-wjid", "wjid", "data-id"]
            .iter()
            .find_map(|attr| {
                a.value()
                    .attr(attr)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            })
            .or_else(|| extract_query_param(href, "wjid"))
            .or_else(|| {
                a.value()
                    .attr("onclick")
                    .and_then(extract_first_js_string_arg)
            });

        let dedup_key = (name.clone(), wjid.clone(), url.clone());
        if seen.insert(dedup_key) {
            out.push(InfoEventAttachment { name, wjid, url });
        }
    }

    out
}

fn extract_first_js_string_arg(onclick: &str) -> Option<String> {
    for quote in ['\'', '"'] {
        if let Some(start) = onclick.find(quote) {
            let rest = &onclick[start + 1..];
            if let Some(end) = rest.find(quote) {
                let candidate = rest[..end].trim();
                if !candidate.is_empty()
                    && candidate.len() <= 128
                    && !candidate.chars().any(char::is_whitespace)
                {
                    return Some(candidate.to_owned());
                }
            }
        }
    }
    None
}

fn split_label_value(text: &str) -> Option<(String, String)> {
    for sep in ['：', ':'] {
        if let Some((label, value)) = text.split_once(sep) {
            let l = label.trim();
            let v = value.trim();
            if !l.is_empty() && !v.is_empty() && l.chars().count() <= 16 {
                return Some((l.to_owned(), v.to_owned()));
            }
        }
    }
    None
}

fn matches_any_label(label: &str, candidates: &[&str]) -> bool {
    let normalized = label.trim_end_matches([':', '：']).trim();
    candidates
        .iter()
        .any(|c| normalized.eq_ignore_ascii_case(c) || normalized.contains(c))
}

fn split_tags(raw: &str) -> Vec<String> {
    raw.split([',', '，', ';', '；', '、', '|'])
        .map(clean_plain_text)
        .filter(|s| !s.is_empty())
        .collect()
}

fn extract_detail_body(document: &Html) -> (String, String) {
    for sel_str in ["#jj_ch", ".jj_ch", ".detail-content", ".hd-content", ".article-content"] {
        let Ok(selector) = Selector::parse(sel_str) else {
            continue;
        };
        if let Some(el) = document.select(&selector).next() {
            let raw_inner = el.inner_html();
            let trimmed_inner = raw_inner.trim();
            if trimmed_inner.is_empty() {
                continue;
            }
            // If Info SSR escaped or double-escaped the HTML inside `#jj_ch`
            // (e.g. `&lt;p&gt;...` or `&amp;lt;p&amp;gt;...`), unescape it so both
            // `body_html` and `body_text` reflect the real markup.
            let body_html = if (trimmed_inner.contains("&lt;") || trimmed_inner.contains("&amp;lt;"))
                && !trimmed_inner.contains('<')
            {
                unescape_html_entities(trimmed_inner)
            } else {
                trimmed_inner.to_owned()
            };
            let body_text = html_fragment_to_plain_text(&body_html);
            return (body_html, body_text);
        }
    }
    (String::new(), String::new())
}

fn extract_external_links(body_html: &str, body_text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut seen = HashSet::new();

    // 1. Anchor hrefs inside body HTML.
    let fragment = Html::parse_fragment(body_html);
    if let Ok(a_sel) = Selector::parse("a[href]") {
        for a in fragment.select(&a_sel) {
            if let Some(href) = a.value().attr("href") {
                if let Some(url) = clean_http_url(href) {
                    if seen.insert(url.clone()) {
                        links.push(url);
                    }
                }
            }
        }
    }

    // 2. Bare http(s):// URLs in plain text.
    for token in body_text.split_whitespace() {
        let mut rest = token;
        while let Some(pos) = rest.find("http://").or_else(|| rest.find("https://")) {
            let candidate = &rest[pos..];
            let end = candidate
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(c, '<' | '>' | '"' | '\'' | '（' | '）' | '【' | '】' | '，' | '。' | '；')
                })
                .unwrap_or(candidate.len());
            if let Some(url) = clean_http_url(&candidate[..end]) {
                if seen.insert(url.clone()) {
                    links.push(url);
                }
            }
            rest = &candidate[end..];
        }
    }

    links
}

fn clean_http_url(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_end_matches(['.', ',', ';', ')', ']', '}', '。', '，', '；', '）']);
    if (trimmed.starts_with("https://") || trimmed.starts_with("http://")) && trimmed.len() > 10 {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn extract_related_events(document: &Html, current_id: &str) -> Vec<InfoEventRelatedLink> {
    let mut related = Vec::new();
    let mut seen = HashSet::new();

    let Ok(a_sel) = Selector::parse("a[href]") else {
        return related;
    };

    for a in document.select(&a_sel) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let Some(id) = extract_query_param(href, "hdrc_id") else {
            continue;
        };
        if id == current_id || !seen.insert(id.clone()) {
            continue;
        }
        let raw_text = clean_plain_text(&a.text().collect::<Vec<_>>().join(" "));
        if raw_text.is_empty() {
            continue;
        }
        let date = normalize_date_str(&raw_text).or_else(|| {
            a.parent()
                .and_then(ElementRef::wrap)
                .and_then(|parent| {
                    let parent_text = clean_plain_text(&parent.text().collect::<Vec<_>>().join(" "));
                    normalize_date_str(&parent_text)
                })
        });
        let title = match &date {
            Some(d) => raw_text.replace(d, "").trim().to_owned(),
            None => raw_text,
        };
        let title = if title.is_empty() {
            id.clone()
        } else {
            title
        };
        related.push(InfoEventRelatedLink { id, title, date });
    }

    related
}

fn extract_query_param(href: &str, key: &str) -> Option<String> {
    let (_, query) = href.split_once('?')?;
    let query = query.split('#').next().unwrap_or(query);
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k.trim() == key {
                let val = v.trim();
                if !val.is_empty() {
                    return Some(val.to_owned());
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Extended INFO Events endpoints: week calendar, attachment URL, media, favorites
// ---------------------------------------------------------------------------

/// A single day entry returned by [`EVENTS_WEEK_CALENDAR_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventWeekDay {
    pub date: String,
    pub count: u64,
    pub weekday: Option<String>,
    pub events: Vec<InfoEventItem>,
}

/// Resolved attachment download URL returned by [`EVENTS_ATTACHMENT_URL_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventAttachmentUrl {
    pub wjid: String,
    pub url: String,
    pub file_name: Option<String>,
}

/// Image or video media metadata returned by [`EVENTS_MEDIA_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoEventMediaItem {
    pub hdrc_id: String,
    pub media_type: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub title: Option<String>,
    /// Underlying file identifier (`btwjid`) when returned by `getHdrcImageOrVideo`.
    #[serde(default)]
    pub file_id: Option<String>,
    /// Raw file type code (`btwjlx`, where `"2"` denotes video and other values denote poster image).
    #[serde(default)]
    pub raw_file_type: Option<String>,
}

fn validate_event_path_token(field: &str, raw: &str) -> Result<String, InfoEventsError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(InfoEventsError::InvalidInput {
            field: field.to_owned(),
            reason: "must not be empty".to_owned(),
        });
    }
    if trimmed.len() > 128
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#' | '&'))
    {
        return Err(InfoEventsError::InvalidInput {
            field: field.to_owned(),
            reason: "contains forbidden characters or exceeds length limit".to_owned(),
        });
    }
    Ok(trimmed.to_owned())
}

/// Builds `/b/info/gxfw_fg/common/queryFavoriteEventList/day/{day}`.
pub fn build_favorite_events_day_path(day: &str) -> Result<String, InfoEventsError> {
    let day = validate_event_path_token("day", day)?;
    Ok(format!("{EVENTS_FAVORITE_DAY_PREFIX}/{day}"))
}

/// Builds `/b/info/gxfw_fg/common/queryFavoriteEventList/month/{month}`.
pub fn build_favorite_events_month_path(month: &str) -> Result<String, InfoEventsError> {
    let month = validate_event_path_token("month", month)?;
    Ok(format!("{EVENTS_FAVORITE_MONTH_PREFIX}/{month}"))
}

fn parse_week_day_entry(
    item: &Value,
    ctx: &'static str,
) -> Result<InfoEventWeekDay, InfoEventsError> {
    let obj = item
        .as_object()
        .ok_or_else(|| malformed(ctx, "week calendar entry must be an object"))?;
    let raw_date = extract_str(obj, &["date", "rq", "day", "hdDate", "kssj"])
        .ok_or_else(|| malformed(ctx, "week calendar entry missing date"))?;
    let date = normalize_date_str(&raw_date).unwrap_or(raw_date);
    let weekday = extract_str(obj, &["week", "weekday", "xq", "weekDay"]);
    let mut events = Vec::new();
    for list_key in ["items", "hdrcList", "list", "hdList", "dataList", "events"] {
        if let Some(arr_val) = obj.get(list_key).and_then(Value::as_array) {
            for ev in arr_val {
                events.push(parse_event_or_wrapped_item(ev, &date, ctx)?);
            }
            break;
        }
    }
    let count = extract_u64(obj, &["count", "num", "total", "hdCount", "sl"])
        .unwrap_or(events.len() as u64);
    Ok(InfoEventWeekDay {
        date,
        count,
        weekday,
        events,
    })
}

/// Parses weekly calendar entries from [`EVENTS_WEEK_CALENDAR_PATH`].
pub fn parse_events_week_calendar(body: &str) -> Result<Vec<InfoEventWeekDay>, InfoEventsError> {
    const CTX: &str = "events_week_calendar";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    let mut out = Vec::new();
    match container {
        Value::Array(arr) => {
            for item in arr {
                out.push(parse_week_day_entry(item, CTX)?);
            }
        }
        Value::Object(map) => {
            if let Some(arr) = map
                .get("weekList")
                .or_else(|| map.get("dataList"))
                .or_else(|| map.get("resultList"))
                .or_else(|| map.get("list"))
                .or_else(|| map.get("days"))
                .and_then(Value::as_array)
            {
                for item in arr {
                    out.push(parse_week_day_entry(item, CTX)?);
                }
            } else {
                // Map keyed by date string -> count or list of events.
                let mut entries: Vec<(String, &Value)> = map
                    .iter()
                    .filter_map(|(k, v)| normalize_date_str(k).map(|d| (d, v)))
                    .collect();
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                for (date, val) in entries {
                    match val {
                        Value::Array(arr) => {
                            let mut events = Vec::with_capacity(arr.len());
                            for ev in arr {
                                events.push(parse_event_or_wrapped_item(ev, &date, CTX)?);
                            }
                            let count = events.len() as u64;
                            out.push(InfoEventWeekDay {
                                date,
                                count,
                                weekday: None,
                                events,
                            });
                        }
                        Value::Number(n) => {
                            let count = n.as_u64().unwrap_or(0);
                            out.push(InfoEventWeekDay {
                                date,
                                count,
                                weekday: None,
                                events: Vec::new(),
                            });
                        }
                        Value::Object(obj) => {
                            let weekday = extract_str(obj, &["week", "weekday", "xq"]);
                            let mut events = Vec::new();
                            for list_key in ["items", "hdrcList", "list", "hdList", "events"] {
                                if let Some(arr_val) = obj.get(list_key).and_then(Value::as_array) {
                                    for ev in arr_val {
                                        events.push(parse_event_or_wrapped_item(ev, &date, CTX)?);
                                    }
                                    break;
                                }
                            }
                            let count = extract_u64(obj, &["count", "num", "total"])
                                .unwrap_or(events.len() as u64);
                            out.push(InfoEventWeekDay {
                                date,
                                count,
                                weekday,
                                events,
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
        _ => return Err(malformed(CTX, "expected array or object for week calendar")),
    }
    Ok(out)
}

/// Parses an attachment download URL from [`EVENTS_ATTACHMENT_URL_PATH`].
pub fn parse_event_attachment_url(
    body: &str,
    fallback_wjid: &str,
) -> Result<InfoEventAttachmentUrl, InfoEventsError> {
    const CTX: &str = "event_attachment_url";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);

    match container {
        Value::String(raw) => {
            let url = raw.trim();
            if url.is_empty() {
                return Err(malformed(CTX, "attachment url string is empty"));
            }
            Ok(InfoEventAttachmentUrl {
                wjid: fallback_wjid.trim().to_owned(),
                url: url.to_owned(),
                file_name: None,
            })
        }
        Value::Object(obj) => {
            let url = extract_str(obj, &["url", "fileUrl", "wjlj", "downloadUrl", "path"])
                .ok_or_else(|| malformed(CTX, "attachment payload missing url"))?;
            let wjid = extract_str(obj, &["wjid", "wjId", "fileId", "id"])
                .unwrap_or_else(|| fallback_wjid.trim().to_owned());
            let file_name = extract_str(obj, &["wjmc", "fileName", "name", "filename"]);
            Ok(InfoEventAttachmentUrl {
                wjid,
                url,
                file_name,
            })
        }
        _ => Err(malformed(CTX, "expected string or object for attachment url")),
    }
}

fn push_event_media_entry(
    out: &mut Vec<InfoEventMediaItem>,
    fallback_id: Option<&str>,
    entry: &Value,
) -> Result<(), InfoEventsError> {
    const CTX: &str = "event_media";
    let obj = entry
        .as_object()
        .ok_or_else(|| malformed(CTX, "media item must be an object"))?;
    let hdrc_id = extract_str(obj, &["hdrcId", "hdrcid", "hdrc_id", "ywId", "id"])
        .or_else(|| fallback_id.map(str::to_owned))
        .unwrap_or_default();
    let file_id = extract_str(obj, &["btwjid", "wjid", "fileId"]);
    let raw_file_type = extract_str(obj, &["btwjlx", "wjlx", "fileType"]);
    let explicit_url = extract_str(
        obj,
        &[
            "url",
            "wjlj",
            "tplj",
            "videoUrl",
            "imgUrl",
            "src",
            "path",
            "fileUrl",
        ],
    );

    let (url, inferred_type) = if let Some(u) = explicit_url {
        let lower = u.to_ascii_lowercase();
        let kind = if raw_file_type.as_deref() == Some("2")
            || lower.ends_with(".mp4")
            || lower.ends_with(".m3u8")
            || lower.contains("video")
        {
            "video"
        } else {
            "image"
        };
        (u, kind)
    } else if let Some(ref fid) = file_id {
        if raw_file_type.as_deref() == Some("2") {
            // Stage-1 video entry: `wjlj` must be resolved via
            // `POST /b/hdrc_fg/hd_hdrcb/uploadFile/getUrl?wjid={btwjid}&id={id}`.
            (String::new(), "video")
        } else {
            // Poster image: directly served at `/f/image/{btwjid}`.
            (format!("/f/image/{fid}"), "image")
        }
    } else {
        // Events without a poster image or video may still appear with empty
        // `btwjid` / `url` fields in batch media lookups; skip rather than fail.
        return Ok(());
    };

    let media_type = if raw_file_type.as_deref() == Some("2") {
        "video".to_owned()
    } else {
        extract_str(obj, &["mediaType", "type", "lx"]).unwrap_or_else(|| inferred_type.to_owned())
    };
    let cover_url = extract_str(obj, &["coverUrl", "fmtp", "poster", "thumbUrl", "slt"]);
    let title = extract_str(obj, &["bt", "title", "wjmc", "name"]);
    out.push(InfoEventMediaItem {
        hdrc_id,
        media_type,
        url,
        cover_url,
        title,
        file_id,
        raw_file_type,
    });
    Ok(())
}

/// Parses batch event image/video media metadata from [`EVENTS_MEDIA_PATH`].
pub fn parse_event_media(body: &str) -> Result<Vec<InfoEventMediaItem>, InfoEventsError> {
    const CTX: &str = "event_media";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);
    let mut out = Vec::new();

    match container {
        Value::Array(arr) => {
            for entry in arr {
                push_event_media_entry(&mut out, None, entry)?;
            }
        }
        Value::Object(map) => {
            if let Some(arr) = map
                .get("mediaList")
                .or_else(|| map.get("dataList"))
                .or_else(|| map.get("list"))
                .or_else(|| map.get("files"))
                .and_then(Value::as_array)
            {
                for entry in arr {
                    push_event_media_entry(&mut out, None, entry)?;
                }
            } else {
                for (key, value) in map {
                    match value {
                        Value::Array(items) => {
                            for entry in items {
                                push_event_media_entry(&mut out, Some(key), entry)?;
                            }
                        }
                        Value::Object(_) => push_event_media_entry(&mut out, Some(key), value)?,
                        Value::String(url) if !url.trim().is_empty() => {
                            out.push(InfoEventMediaItem {
                                hdrc_id: key.clone(),
                                media_type: "image".to_owned(),
                                url: url.trim().to_owned(),
                                cover_url: None,
                                title: None,
                                file_id: None,
                                raw_file_type: None,
                            });
                        }
                        Value::Null => {}
                        _ => return Err(malformed(CTX, "unexpected media map entry type")),
                    }
                }
            }
        }
        _ => return Err(malformed(CTX, "expected array or object for event media")),
    }
    Ok(out)
}

/// Parses favorited events returned by `queryFavoriteEventList/day/{day}` or
/// `queryFavoriteEventList/month/{month}`.
pub fn parse_favorite_events_list(body: &str) -> Result<Vec<InfoEventItem>, InfoEventsError> {
    const CTX: &str = "favorite_events_list";
    let root = parse_json_envelope(body, CTX)?;
    let container = unwrap_object_container(&root);
    let arr: &[Value] = if let Some(a) = container.as_array() {
        a.as_slice()
    } else if let Some(obj) = container.as_object() {
        obj.get("dataList")
            .or_else(|| obj.get("resultsList"))
            .or_else(|| obj.get("list"))
            .or_else(|| obj.get("rows"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| malformed(CTX, "missing favorite events list array"))?
    } else {
        return Err(malformed(CTX, "expected array or object for favorite events"));
    };
    let groups = parse_date_groups_or_flat_items(arr, false, CTX)?;
    Ok(groups.into_iter().flat_map(|g| g.events).collect())
}

/// Fetches paginated all-events listing via `POST /b/hdrc_fg/index/all`,
/// supporting optional `cjf` (defaults to `"-1"`), `hdlxm`, and `fbdwnm`.
pub async fn fetch_events_all(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    page: u32,
    filter: &InfoEventFilter,
) -> Result<InfoEventPage, InfoEventsError> {
    let params = build_events_all_params(page, filter)?;
    let query_refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_form(coordinator, EVENTS_ALL_PATH, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_events_page(&body)
}

/// Fetches single-day campus events via `POST /b/hdrc_fg/index/day?day=YYYY-MM-DD`.
pub async fn fetch_events_day(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    day: &str,
    filter: &InfoEventFilter,
) -> Result<Vec<InfoEventItem>, InfoEventsError> {
    let params = build_events_day_params(day, filter)?;
    let query_refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_form(coordinator, EVENTS_DAY_PATH, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_events_day(&body)
}

/// Fetches the weekly campus events calendar via `/b/hdrc_fg/index/week/calendar`,
/// automatically computing the Monday–Sunday range containing `date_str`.
pub async fn fetch_week_calendar(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    date_str: &str,
) -> Result<Vec<InfoEventWeekDay>, InfoEventsError> {
    let (week_start, week_end) = week_bounds_for_date(date_str)?;
    fetch_week_calendar_range(
        session,
        coordinator,
        &week_start,
        &week_end,
        &InfoEventFilter::default(),
    )
    .await
}

/// Fetches the weekly campus events calendar via
/// `POST /b/hdrc_fg/index/week/calendar?weekStart=YYYY-MM-DD&weekEnd=YYYY-MM-DD`.
pub async fn fetch_week_calendar_range(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    week_start: &str,
    week_end: &str,
    filter: &InfoEventFilter,
) -> Result<Vec<InfoEventWeekDay>, InfoEventsError> {
    let params = build_week_calendar_params(week_start, week_end, filter)?;
    let query_refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_form(coordinator, EVENTS_WEEK_CALENDAR_PATH, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_events_week_calendar(&body)
}

/// Fetches the monthly calendar view via
/// `POST /b/hdrc_fg/index/month/calendar?cjf={cjf}&month={YYYY-MM}`.
pub async fn fetch_events_month_calendar(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    month: &str,
    filter: &InfoEventFilter,
) -> Result<Vec<InfoEventMonthDay>, InfoEventsError> {
    let params = build_events_month_params(month, filter)?;
    let query_refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_form(coordinator, EVENTS_MONTH_CALENDAR_PATH, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_events_month_calendar(&body)
}

/// Fetches the flat single-month event list via
/// `POST /b/hdrc_fg/index/month?cjf={cjf}&month={YYYY-MM}&hdlxm=...&fbdwnm=...`.
pub async fn fetch_events_month_flat(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    month: &str,
    filter: &InfoEventFilter,
) -> Result<Vec<InfoEventItem>, InfoEventsError> {
    let params = build_events_month_params(month, filter)?;
    let query_refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_form(coordinator, EVENTS_MONTH_FLAT_PATH, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_events_month_flat(&body)
}

/// Fetches view-scoped category (`hdlx`) and department (`fbdw`) filter options
/// via `POST /b/hdrc_fg/index/{all,month,week,day}/condition/{hdlx,fbdw}`.
pub async fn fetch_view_event_filters(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    view: InfoEventViewKind,
) -> Result<InfoEventViewFilters, InfoEventsError> {
    let (hdlx_path, fbdw_path) = build_view_filter_paths(view);
    let params = build_view_filter_params(&InfoEventFilter::default())?;
    let query_refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let hdlx_body = session
        .post_portal_form(coordinator, &hdlx_path, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    let fbdw_body = session
        .post_portal_form(coordinator, &fbdw_path, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    Ok(InfoEventViewFilters {
        categories: parse_event_categories(&hdlx_body)?,
        departments: parse_event_departments(&fbdw_body)?,
    })
}

/// Fetches paginated favorited events via `queryFavoriteEventPageList/{future,past}`
/// using `currentPage`.
pub async fn fetch_favorite_events_page(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    past: bool,
    page: u32,
) -> Result<InfoEventPage, InfoEventsError> {
    let params = build_favorite_events_page_params(page)?;
    let query_refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let path = if past {
        EVENTS_FAVORITE_PAST_PATH
    } else {
        EVENTS_FAVORITE_FUTURE_PATH
    };
    let body = session
        .post_portal_form(coordinator, path, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_events_page(&body)
}

/// Fetches paginated subscribed events via `querySubscribeEventPageList/{future,past}`
/// using `currentPage` and optional `dyid` filter.
pub async fn fetch_subscribed_events_page(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    past: bool,
    page: u32,
    dyid: Option<&str>,
) -> Result<InfoEventPage, InfoEventsError> {
    let params = build_subscribed_events_page_params(page, dyid)?;
    let query_refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let path = if past {
        EVENTS_SUBSCRIBE_PAST_PATH
    } else {
        EVENTS_SUBSCRIBE_FUTURE_PATH
    };
    let body = session
        .post_portal_form(coordinator, path, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_events_page(&body)
}

/// Fetches a downloadable URL for an event attachment via
/// `POST /b/hdrc_fg/hd_hdrcb/uploadFile/getUrl?wjid={wjid}` (with GET fallback).
pub async fn fetch_event_attachment_url(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    wjid: &str,
) -> Result<InfoEventAttachmentUrl, InfoEventsError> {
    fetch_event_attachment_url_with_id(session, coordinator, wjid, None).await
}

/// Fetches a downloadable URL for an event attachment or video via
/// `POST /b/hdrc_fg/hd_hdrcb/uploadFile/getUrl?wjid={wjid}&id={id}` (with GET fallback).
pub async fn fetch_event_attachment_url_with_id(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    wjid: &str,
    event_id: Option<&str>,
) -> Result<InfoEventAttachmentUrl, InfoEventsError> {
    let wjid = validate_event_path_token("wjid", wjid)?;
    let clean_event_id = match event_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => Some(validate_event_path_token("id", id)?),
        None => None,
    };
    let mut query: Vec<(&str, &str)> = vec![("wjid", wjid.as_str())];
    if let Some(ref id) = clean_event_id {
        query.push(("id", id.as_str()));
    }
    let body = match session
        .post_portal_form(coordinator, EVENTS_ATTACHMENT_URL_PATH, &[], &query)
        .await
    {
        Ok(body) => body,
        Err(_) => session
            .get_portal_page(coordinator, EVENTS_ATTACHMENT_URL_PATH, &query)
            .await
            .map_err(|err| InfoEventsError::Session {
                message: err.to_string(),
            })?,
    };
    parse_event_attachment_url(&body, &wjid)
}

/// Checks whether the authenticated user has liked an event via
/// `POST /b/info/gxfw_fg/common/isLike/HDRC/{id}`.
pub async fn check_event_is_like(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    event_id: &str,
) -> Result<bool, InfoEventsError> {
    let clean_id = validate_event_path_token("event_id", event_id)?;
    let path = format!("{EVENTS_IS_LIKE_PREFIX}/{clean_id}");
    let body = session
        .post_portal_form(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_event_is_like(&body)
}

/// Parses `isLike/HDRC/{id}` JSON response (`msg == "是"` or `object == true`).
pub fn parse_event_is_like(body: &str) -> Result<bool, InfoEventsError> {
    const CTX: &str = "event_is_like";
    let value = parse_json_envelope(body, CTX)?;
    let root = value
        .as_object()
        .ok_or_else(|| malformed(CTX, "expected JSON object"))?;
    if let Some(msg) = root.get("msg").and_then(Value::as_str) {
        let trimmed = msg.trim();
        if trimmed == "是" || trimmed.eq_ignore_ascii_case("true") || trimmed == "1" {
            return Ok(true);
        }
        if trimmed == "否" || trimmed.eq_ignore_ascii_case("false") || trimmed == "0" {
            return Ok(false);
        }
    }
    if let Some(obj) = root.get("object") {
        if let Some(b) = obj.as_bool() {
            return Ok(b);
        }
        if let Some(s) = obj.as_str() {
            let trimmed = s.trim();
            return Ok(trimmed == "是" || trimmed.eq_ignore_ascii_case("true") || trimmed == "1");
        }
        if let Some(n) = obj.as_i64() {
            return Ok(n != 0);
        }
    }
    Ok(false)
}

/// Translates an event description to English via
/// `POST /b/info/common/translate/hdrcTranslate?hdrcid={id}`.
pub async fn ai_translate_event(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    event_id: &str,
) -> Result<String, InfoEventsError> {
    let clean_id = validate_event_path_token("event_id", event_id)?;
    let body = session
        .post_portal_form(
            coordinator,
            EVENTS_AI_TRANSLATE_PATH,
            &[],
            &[("hdrcid", clean_id.as_str())],
        )
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_event_ai_translation(&body)
}

/// Parses `hdrcTranslate` response (`object.content_eng` or `object` string).
pub fn parse_event_ai_translation(body: &str) -> Result<String, InfoEventsError> {
    const CTX: &str = "event_ai_translate";
    let value = parse_json_envelope(body, CTX)?;
    let payload = unwrap_object_container(&value);
    if let Some(s) = payload.as_str() {
        let cleaned = clean_plain_text(s);
        if !cleaned.is_empty() {
            return Ok(cleaned);
        }
    }
    if let Some(obj) = payload.as_object() {
        if let Some(text) = extract_str(obj, &["content_eng", "contentEng", "translated", "content", "nr"]) {
            let cleaned = html_fragment_to_plain_text(&unescape_html_entities(&text));
            if !cleaned.is_empty() {
                return Ok(cleaned);
            }
            return Ok(clean_plain_text(&text));
        }
    }
    Err(malformed(CTX, "missing translated event content"))
}

/// Fetches batch plain-text summaries for event IDs via
/// `POST /b/info/gxfw_fg/common/getHdNr?hdIds={csv}`.
pub async fn fetch_event_summaries(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    event_ids: &[String],
) -> Result<BTreeMap<String, String>, InfoEventsError> {
    let mut clean_ids = Vec::with_capacity(event_ids.len());
    for id in event_ids {
        let trimmed = validate_event_path_token("hdIds", id)?;
        clean_ids.push(trimmed);
    }
    if clean_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let csv = clean_ids.join(",");
    let body = session
        .post_portal_form(
            coordinator,
            EVENTS_SUMMARIES_PATH,
            &[],
            &[("hdIds", csv.as_str())],
        )
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_event_summaries(&body)
}

/// Parses `getHdNr` response mapping event IDs to plain-text summaries.
pub fn parse_event_summaries(body: &str) -> Result<BTreeMap<String, String>, InfoEventsError> {
    const CTX: &str = "event_summaries";
    let value = parse_json_envelope(body, CTX)?;
    let payload = unwrap_object_container(&value);
    let mut out = BTreeMap::new();
    match payload {
        Value::Object(map) => {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    let text = html_fragment_to_plain_text(&unescape_html_entities(s));
                    if !text.is_empty() {
                        out.insert(k.clone(), text);
                    }
                }
            }
        }
        Value::Array(arr) => {
            for entry in arr {
                if let Some(obj) = entry.as_object() {
                    if let (Some(id), Some(nr)) = (
                        extract_str(obj, &["hdrcid", "hdid", "id"]),
                        extract_str(obj, &["jj_ch", "nr", "jj", "summary", "content"]),
                    ) {
                        let text = html_fragment_to_plain_text(&unescape_html_entities(&nr));
                        if !text.is_empty() {
                            out.insert(id, text);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

/// Fetches image/video media metadata for one or more event IDs via
/// `POST /b/hdrc_fg/index/getHdrcImageOrVideo?hdrcIds={csv}`.
///
/// For poster images (`btwjlx != "2"`), the URL is constructed directly as
/// `/f/image/{btwjid}`. For videos (`btwjlx == "2"`), stage 2 resolves `wjlj`
/// via `POST /b/hdrc_fg/hd_hdrcb/uploadFile/getUrl?wjid={btwjid}&id={id}`.
pub async fn fetch_event_media(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    hdrc_ids: &[&str],
) -> Result<Vec<InfoEventMediaItem>, InfoEventsError> {
    if hdrc_ids.is_empty() {
        return Err(InfoEventsError::InvalidInput {
            field: "hdrc_ids".to_owned(),
            reason: "must provide at least one hdrc_id".to_owned(),
        });
    }
    let mut cleaned = Vec::with_capacity(hdrc_ids.len());
    for raw in hdrc_ids {
        cleaned.push(validate_event_path_token("hdrc_id", raw)?);
    }
    let csv = cleaned.join(",");
    let body = session
        .post_portal_form(
            coordinator,
            EVENTS_MEDIA_PATH,
            &[],
            &[("hdrcIds", csv.as_str())],
        )
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    let mut items = parse_event_media(&body)?;
    for item in &mut items {
        if item.url.is_empty() && item.raw_file_type.as_deref() == Some("2") {
            if let Some(wjid) = item.file_id.as_deref() {
                let id_opt = (!item.hdrc_id.is_empty()).then_some(item.hdrc_id.as_str());
                if let Ok(resolved) =
                    fetch_event_attachment_url_with_id(session, coordinator, wjid, id_opt).await
                {
                    if !resolved.url.is_empty() {
                        item.url = resolved.url;
                    }
                }
            }
        }
    }
    Ok(items)
}

/// Fetches subscribable event types via
/// `POST /b/info/gxfw_fg/common/querySubscribeEventTypeList?fbdw={code}`
/// (always includes `fbdw=`, even when `department_code` is `None`).
pub async fn fetch_subscribe_event_types(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    department_code: Option<&str>,
) -> Result<Vec<InfoEventCategoryOption>, InfoEventsError> {
    let query = build_subscribe_event_types_query(department_code)?;
    let query_refs: [(&str, &str); 1] = [(query[0].0, query[0].1.as_str())];
    let body = session
        .post_portal_form(coordinator, EVENTS_SUBSCRIBE_TYPES_PATH, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_event_categories(&body)
}

/// Fetches subscribable publisher units via
/// `POST /b/info/gxfw_fg/common/querySubscribeUnitList?hdlxm={code}`
/// (always includes `hdlxm=`, even when `category_code` is `None`).
pub async fn fetch_subscribe_event_units(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    category_code: Option<&str>,
) -> Result<Vec<InfoEventDepartmentOption>, InfoEventsError> {
    let query = build_subscribe_event_units_query(category_code)?;
    let query_refs: [(&str, &str); 1] = [(query[0].0, query[0].1.as_str())];
    let body = session
        .post_portal_form(coordinator, EVENTS_SUBSCRIBE_UNITS_PATH, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_event_departments(&body)
}

/// Fetches hot event tags via
/// `POST /b/info/gxfw_fg/common/queryHotBq?hdlxm={code}`
/// (always includes `hdlxm=`, even when `category_code` is `None`).
pub async fn fetch_event_hot_tags(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    category_code: Option<&str>,
) -> Result<Vec<String>, InfoEventsError> {
    let query = build_event_hot_tags_query(category_code)?;
    let query_refs: [(&str, &str); 1] = [(query[0].0, query[0].1.as_str())];
    let body = session
        .post_portal_form(coordinator, EVENTS_SUBSCRIBE_HOT_TAGS_PATH, &[], &query_refs)
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_event_hot_tags(&body)
}

/// Edits an existing campus-event subscription rule via
/// `POST /b/info/gxfw_fg/common/editSubscribeCondition` (`dyid` + `dygz`).
pub async fn edit_event_subscription(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    dyid: &str,
    category_code: Option<&str>,
    department_code: Option<&str>,
    keyword: Option<&str>,
) -> Result<InfoEventWriteResult, InfoEventsError> {
    let clean_dyid = validate_event_path_token("dyid", dyid)?;
    let dygz = build_event_subscription_dygz(category_code, department_code, keyword)?;
    let body = session
        .post_portal_write(
            coordinator,
            EVENTS_EDIT_SUBSCRIBE_PATH,
            &[("dyid", clean_dyid.as_str()), ("dygz", dygz.as_str())],
            &[],
        )
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_event_write_result(&body)
}

/// Fetches favorited events on a specific day via
/// `/b/info/gxfw_fg/common/queryFavoriteEventList/day/{day}`.
pub async fn fetch_favorite_events_by_day(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    day: &str,
) -> Result<Vec<InfoEventItem>, InfoEventsError> {
    let path = build_favorite_events_day_path(day)?;
    let body = session
        .post_portal_form(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_favorite_events_list(&body)
}

/// Fetches favorited events in a specific month via
/// `/b/info/gxfw_fg/common/queryFavoriteEventList/month/{month}`.
pub async fn fetch_favorite_events_by_month(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    month: &str,
) -> Result<Vec<InfoEventItem>, InfoEventsError> {
    let path = build_favorite_events_month_path(month)?;
    let body = session
        .post_portal_form(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoEventsError::Session {
            message: err.to_string(),
        })?;
    parse_favorite_events_list(&body)
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_event() -> InfoEventItem {
        InfoEventItem {
            id: "20261020001".to_owned(),
            title: "人工智能前沿讲座：大模型与科学计算".to_owned(),
            title_en: Some("AI Frontier Lecture: LLMs and Scientific Computing".to_owned()),
            category_code: Some("01".to_owned()),
            category_name: Some("学术讲座".to_owned()),
            event_type_en: Some("Academic Lecture".to_owned()),
            date: "2026-10-20".to_owned(),
            start_time: Some("14:00".to_owned()),
            end_time: Some("16:00".to_owned()),
            location: Some("主楼后厅, 报告厅; A区".to_owned()),
            speaker: Some("张三 教授".to_owned()),
            organizer: Some("计算机系".to_owned()),
            publisher_code: Some("1001".to_owned()),
            publisher_name: Some("计算机科学与技术系".to_owned()),
            department_en: Some("Department of Computer Science and Technology".to_owned()),
            summary_text: Some("探讨大语言模型在基础科学研究中的应用。\n欢迎全校师生参加。".to_owned()),
            tags: vec!["AI".to_owned(), "讲座".to_owned()],
            is_favorited: true,
            is_subscribed: false,
            cover_file_id: Some("file-998".to_owned()),
            online_url: None,
            handout_url: None,
        }
    }

    #[test]
    fn parse_events_page_handles_grouped_result_list_and_html_entities() {
        let json = r#"{
            "result": "success",
            "object": {
                "currentPage": 1,
                "totalPages": 3,
                "totalRows": 25,
                "resultList": [
                    {
                        "date": "2026-10-20",
                        "hdList": [
                            {
                                "hdrcid": "ev-100",
                                "bt": "量子计算 &amp; 信息前沿",
                                "bt_en": "Quantum Computing &amp; Info",
                                "hdlxm": "01",
                                "hdlxmc": "学术讲座",
                                "hdrq": "2026-10-20",
                                "kssj": "14:00",
                                "jssj": "16:30",
                                "hddd": "FIT楼多功能厅",
                                "bgr": "李四",
                                "zbdw": "交叉信息研究院",
                                "fbdwnm": "2001",
                                "fbdwmc": "交叉信息研究院",
                                "jj_ch": "&lt;p&gt;报告介绍&lt;b&gt;量子纠错&lt;/b&gt;最新进展。&lt;/p&gt;&lt;p&gt;欢迎参加！&lt;/p&gt;",
                                "bqArray": ["量子", "学术"],
                                "sfgz": "1",
                                "sfdy": 0,
                                "btwjid": "cover-1"
                            }
                        ]
                    }
                ]
            }
        }"#;

        let page = parse_events_page(json).expect("should parse grouped resultList");
        assert_eq!(page.page, 1);
        assert_eq!(page.total_pages, 3);
        assert_eq!(page.total_rows, 25);
        assert!(page.has_more);
        assert_eq!(page.groups.len(), 1);
        assert_eq!(page.groups[0].date_label, "2026-10-20");

        let ev = &page.groups[0].events[0];
        assert_eq!(ev.id, "ev-100");
        assert_eq!(ev.title, "量子计算 & 信息前沿");
        assert_eq!(ev.title_en.as_deref(), Some("Quantum Computing & Info"));
        assert_eq!(ev.category_code.as_deref(), Some("01"));
        assert_eq!(ev.category_name.as_deref(), Some("学术讲座"));
        assert_eq!(ev.start_time.as_deref(), Some("14:00"));
        assert_eq!(ev.end_time.as_deref(), Some("16:30"));
        assert_eq!(
            ev.summary_text.as_deref(),
            Some("报告介绍量子纠错最新进展。\n欢迎参加！")
        );
        assert_eq!(ev.tags, vec!["量子", "学术"]);
        assert!(ev.is_favorited);
        assert!(!ev.is_subscribed);
        assert_eq!(ev.cover_file_id.as_deref(), Some("cover-1"));
    }

    #[test]
    fn parse_events_page_handles_es_search_daylist_and_flat_favorites() {
        let es_json = r#"{
            "result": "success",
            "object": {
                "pageNumber": 2,
                "totalPages": 2,
                "totalCount": 12,
                "daylist": [
                    {
                        "date": "2026-10-21",
                        "list": [
                            {
                                "id": "es-200",
                                "bt": "校园音乐会",
                                "hdrq": "2026-10-21",
                                "kssj": "19:30",
                                "hddd": "新清华学堂",
                                "sfgz": false,
                                "sfdy": true
                            }
                        ]
                    }
                ]
            }
        }"#;

        let es_page = parse_events_page(es_json).expect("should parse ES daylist");
        assert_eq!(es_page.page, 2);
        assert_eq!(es_page.total_pages, 2);
        assert_eq!(es_page.total_rows, 12);
        assert!(!es_page.has_more);
        assert_eq!(es_page.groups.len(), 1);
        assert_eq!(es_page.groups[0].events[0].id, "es-200");
        assert!(es_page.groups[0].events[0].is_subscribed);

        let flat_json = r#"{
            "result": "success",
            "object": {
                "currentPage": 1,
                "totalPages": 1,
                "resultList": [
                    {"hdrcid": "f-1", "bt": "活动A", "hdrq": "2026-10-22", "sfgz": true},
                    {"hdrcid": "f-2", "bt": "活动B", "hdrq": "2026-10-22", "sfgz": true},
                    {"hdrcid": "f-3", "bt": "活动C", "hdrq": "2026-10-23", "sfgz": true}
                ]
            }
        }"#;

        let flat_page = parse_events_page(flat_json).expect("should parse flat resultList");
        assert_eq!(flat_page.groups.len(), 2);
        assert_eq!(flat_page.groups[0].date_label, "2026-10-22");
        assert_eq!(flat_page.groups[0].events.len(), 2);
        assert_eq!(flat_page.groups[1].date_label, "2026-10-23");
        assert_eq!(flat_page.groups[1].events.len(), 1);
    }

    #[test]
    fn parse_events_day_and_month_calendar() {
        let day_json = r#"{
            "result": "success",
            "object": [
                {"hdrcid": "d-1", "bt": "晨跑活动", "hdrq": "2026-10-25", "kssj": "07:00"}
            ]
        }"#;
        let items = parse_events_day(day_json).expect("should parse day list");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "d-1");

        let cal_json = r#"{
            "result": "success",
            "object": [
                {"rq": "2026-10-25", "sl": 4},
                {"rq": "2026-10-01", "sl": 0}
            ]
        }"#;
        let cal = parse_events_month_calendar(cal_json).expect("should parse month calendar");
        assert_eq!(cal.len(), 2);
        assert_eq!(cal[0].date, "2026-10-01");
        assert!(!cal[0].has_events);
        assert_eq!(cal[1].date, "2026-10-25");
        assert_eq!(cal[1].count, 4);
        assert!(cal[1].has_events);
    }

    #[test]
    fn parse_categories_departments_and_subscription_rules() {
        let cat_json = r#"{
            "result": "success",
            "object": [
                {
                    "code": "01",
                    "name": "学术活动",
                    "count": 42,
                    "children": [
                        {"code": "0101", "name": "前沿讲座", "count": 15}
                    ]
                }
            ]
        }"#;
        let cats = parse_event_categories(cat_json).expect("should parse categories");
        assert_eq!(cats.len(), 1);
        assert_eq!(cats[0].children.len(), 1);
        assert_eq!(cats[0].children[0].code, "0101");

        let dept_json = r#"{
            "result": "success",
            "object": [
                {"id": "1001", "text": "计算机系"},
                {"id": "1002", "text": "自动化系"}
            ]
        }"#;
        let depts = parse_event_departments(dept_json).expect("should parse departments");
        assert_eq!(depts.len(), 2);
        assert_eq!(depts[0].code, "1001");
        assert_eq!(depts[0].name, "计算机系");

        let rules_json = r#"{
            "result": "success",
            "object": [
                {
                    "dyid": "rule-9",
                    "hdlxmcList": ["学术讲座"],
                    "fbdwmcList": ["计算机系"],
                    "bt": "人工智能"
                }
            ]
        }"#;
        let rules = parse_event_subscription_rules(rules_json).expect("should parse rules");
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].id, "rule-9");
        assert_eq!(rules[0].categories, vec!["学术讲座"]);
        assert_eq!(rules[0].departments, vec!["计算机系"]);
        assert_eq!(rules[0].keyword.as_deref(), Some("人工智能"));
    }

    #[test]
    fn parse_event_detail_html_extracts_metadata_body_links_and_related() {
        let html = r#"<!DOCTYPE html>
        <html>
        <head><title>大模型专题研讨会 - 清华大学信息门户</title></head>
        <body>
            <h1 class="detail-title">大模型专题研讨会</h1>
            <div class="detail-info">
                <p>活动时间：2026-10-28 14:30-16:30</p>
                <p>活动地点：主楼接待厅</p>
                <p>主讲人：王五 教授</p>
                <p>主办单位：人工智能研究院</p>
                <p>发布单位：科研院</p>
                <p>活动类型：学术会议</p>
            </div>
            <div class="hd-tags"><span>AI</span><span>研讨会</span></div>
            <div id="jj_ch">&lt;p&gt;本次研讨会聚焦大模型推理加速。&lt;/p&gt;&lt;p&gt;请通过 &lt;a href="https://wenjuan.tsinghua.edu.cn/s/abc123"&gt;报名链接&lt;/a&gt; 登记，更多资料见 https://ai.tsinghua.edu.cn/docs/2026。&lt;/p&gt;</div>
            <div class="related-events">
                <ul>
                    <li><a href="/f/info/hdrc_fg/common/detail?hdrc_id=ev-777">相关讲座一 2026-10-29</a></li>
                    <li><a href="/f/info/hdrc_fg/common/detail?hdrc_id=ev-555">当前活动自身</a></li>
                </ul>
            </div>
        </body>
        </html>"#;

        let detail = parse_event_detail_html("ev-555", html).expect("should parse SSR detail HTML");
        assert_eq!(detail.event.id, "ev-555");
        assert_eq!(detail.event.title, "大模型专题研讨会");
        assert_eq!(detail.event.date, "2026-10-28");
        assert_eq!(detail.event.start_time.as_deref(), Some("14:30"));
        assert_eq!(detail.event.end_time.as_deref(), Some("16:30"));
        assert_eq!(detail.event.location.as_deref(), Some("主楼接待厅"));
        assert_eq!(detail.event.speaker.as_deref(), Some("王五 教授"));
        assert_eq!(detail.event.organizer.as_deref(), Some("人工智能研究院"));
        assert_eq!(detail.event.publisher_name.as_deref(), Some("科研院"));
        assert_eq!(detail.event.category_name.as_deref(), Some("学术会议"));
        assert_eq!(detail.event.tags, vec!["AI", "研讨会"]);
        assert!(detail.body_text.contains("本次研讨会聚焦大模型推理加速。"));
        assert!(detail.body_html.contains("<p>本次研讨会聚焦大模型推理加速。</p>"));
        assert_eq!(
            detail.external_links,
            vec![
                "https://wenjuan.tsinghua.edu.cn/s/abc123",
                "https://ai.tsinghua.edu.cn/docs/2026",
            ]
        );
        assert_eq!(detail.related_events.len(), 1);
        assert_eq!(detail.related_events[0].id, "ev-777");
        assert_eq!(detail.related_events[0].title, "相关讲座一");
        assert_eq!(detail.related_events[0].date.as_deref(), Some("2026-10-29"));
    }

    #[test]
    fn build_search_payload_and_subscription_dygz() {
        let payload_str =
            build_events_search_payload("人工智能", "future", 2).expect("valid search payload");
        let parsed: Value = serde_json::from_str(&payload_str).expect("valid JSON");
        assert_eq!(parsed["params"]["bt"], "人工智能");
        assert_eq!(parsed["filter"]["scope"], "future");
        assert_eq!(parsed["order"]["hdrq"], "asc");
        assert_eq!(parsed["pageNumber"], 2);

        assert_eq!(
            build_events_search_payload("AI", "all", 0),
            Err(InfoEventsError::InvalidPage)
        );

        let dygz = build_event_subscription_dygz(Some("01"), Some("1001"), Some("AI's\\Lab"))
            .expect("valid dygz");
        assert_eq!(dygz, "{'hdlxm':'01','zbdwm':'1001','bt':'AI\\'s\\\\Lab'}");

        assert_eq!(
            build_event_subscription_dygz(None, None, None),
            Err(InfoEventsError::EmptySubscriptionCondition)
        );
        assert!(matches!(
            build_event_subscription_dygz(Some("01';DROP"), None, None),
            Err(InfoEventsError::InvalidInput { .. })
        ));
    }

    #[test]
    fn parse_write_result_and_login_detection() {
        let ok = parse_event_write_result(r#"{"result":"success","msg":"收藏成功","object":"42"}"#)
            .expect("valid write ok");
        assert!(ok.accepted);
        assert_eq!(ok.message.as_deref(), Some("收藏成功"));
        assert_eq!(ok.object_id.as_deref(), Some("42"));

        let fail = parse_event_write_result(r#"{"result":"error","msg":"已存在相同订阅"}"#)
            .expect("valid write refusal");
        assert!(!fail.accepted);
        assert_eq!(fail.message.as_deref(), Some("已存在相同订阅"));

        let login_html = "<!DOCTYPE html><html><body><form action=\"https://id.tsinghua.edu.cn/do/off/ui/auth/login/check\"><input name=\"i_user\"></form></body></html>";
        assert_eq!(
            parse_events_page(login_html),
            Err(InfoEventsError::LoginRequired)
        );
        assert_eq!(
            parse_event_detail_html("ev-1", login_html),
            Err(InfoEventsError::LoginRequired)
        );
    }

    #[test]
    fn export_event_to_ics_formats_rfc5545_and_defaults_two_hour_duration() {
        let mut ev = sample_event();
        ev.end_time = None; // Should default to +2h -> 16:00

        let ics = export_event_to_ics(&ev);
        assert!(ics.contains("\r\n"));
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        assert!(ics.contains("TZID:Asia/Shanghai\r\n"));
        assert!(ics.contains("UID:hdrc-20261020001@info.tsinghua.edu.cn\r\n"));
        assert!(ics.contains("DTSTAMP:20261020T060000Z\r\n"));
        assert!(ics.contains("DTSTART;TZID=Asia/Shanghai:20261020T140000\r\n"));
        assert!(ics.contains("DTEND;TZID=Asia/Shanghai:20261020T160000\r\n"));
        assert!(ics.contains("LOCATION:主楼后厅\\, 报告厅\\; A区\r\n"));

        // Verify RFC 5545 §3.1 75-octet physical line limit.
        for physical_line in ics.split("\r\n") {
            assert!(
                physical_line.len() <= 75,
                "line exceeds 75 octets ({}): {physical_line}",
                physical_line.len()
            );
        }

        // Unfold and verify DESCRIPTION contains speaker, organizer, and summary.
        let unfolded = ics.replace("\r\n ", "");
        assert!(unfolded.contains("DESCRIPTION:主讲人: 张三 教授\\n主办单位: 计算机系\\n探讨大语言模型在基础科学研究中的应用。\\n欢迎全校师生参加。"));
    }

    #[test]
    fn unescape_html_entities_handles_double_encoding_and_numeric_refs() {
        assert_eq!(
            unescape_html_entities("&amp;lt;p&amp;gt;A &amp; B&#39;s &#x2014; C&amp;lt;/p&amp;gt;"),
            "<p>A & B's — C</p>"
        );
    }

    #[test]
    fn parses_week_calendar_array_and_map_shapes() {
        let arr_body = r#"{
            "result": "success",
            "object": [
                {
                    "rq": "2026-04-06",
                    "week": "周一",
                    "count": 2,
                    "list": [
                        {"hdrcid": "EV-1", "bt": "AI Seminar", "kssj": "2026-04-06 14:00"}
                    ]
                },
                {"rq": "2026-04-07", "week": "周二", "count": 0}
            ]
        }"#;
        let days = parse_events_week_calendar(arr_body).expect("week calendar");
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].date, "2026-04-06");
        assert_eq!(days[0].count, 2);
        assert_eq!(days[0].weekday.as_deref(), Some("周一"));
        assert_eq!(days[0].events.len(), 1);
        assert_eq!(days[1].count, 0);

        let map_body = r#"{
            "result": "success",
            "object": {
                "2026-04-08": 3,
                "2026-04-09": 1
            }
        }"#;
        let mapped = parse_events_week_calendar(map_body).expect("week map");
        assert_eq!(mapped.len(), 2);
        assert_eq!(mapped[0].date, "2026-04-08");
        assert_eq!(mapped[0].count, 3);
    }

    #[test]
    fn parses_event_attachment_url_string_and_object() {
        let str_body = r#"{"result": "success", "object": "https://info.tsinghua.edu.cn/file/a.pdf"}"#;
        let parsed = parse_event_attachment_url(str_body, "WJ-01").expect("attachment str");
        assert_eq!(parsed.wjid, "WJ-01");
        assert_eq!(parsed.url, "https://info.tsinghua.edu.cn/file/a.pdf");

        let obj_body = r#"{
            "result": "success",
            "object": {"wjid": "WJ-02", "url": "/download/b.docx", "wjmc": "Schedule.docx"}
        }"#;
        let parsed_obj = parse_event_attachment_url(obj_body, "FALLBACK").expect("attachment obj");
        assert_eq!(parsed_obj.wjid, "WJ-02");
        assert_eq!(parsed_obj.file_name.as_deref(), Some("Schedule.docx"));
    }

    #[test]
    fn parses_event_media_and_favorite_paths() {
        let media_body = r#"{
            "result": "success",
            "object": {
                "EV-10": [{"url": "/media/poster.jpg", "title": "Poster"}],
                "EV-11": {"url": "/media/clip.mp4", "coverUrl": "/media/thumb.jpg"}
            }
        }"#;
        let media = parse_event_media(media_body).expect("event media");
        assert_eq!(media.len(), 2);
        assert!(media.iter().any(|m| m.hdrc_id == "EV-10" && m.media_type == "image"));
        assert!(media.iter().any(|m| m.hdrc_id == "EV-11" && m.media_type == "video"));

        assert_eq!(
            build_favorite_events_day_path("2026-04-06").unwrap(),
            "/b/info/gxfw_fg/common/queryFavoriteEventList/day/2026-04-06"
        );
        assert_eq!(
            build_favorite_events_month_path("2026-04").unwrap(),
            "/b/info/gxfw_fg/common/queryFavoriteEventList/month/2026-04"
        );
        assert!(build_favorite_events_day_path("../bad").is_err());

        let fav_body = r#"{
            "result": "success",
            "object": [
                {"hdrcid": "FAV-1", "bt": "Concert", "kssj": "2026-04-06 19:00"}
            ]
        }"#;
        let favs = parse_favorite_events_list(fav_body).expect("favorite events");
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].id, "FAV-1");
    }

    #[test]
    fn parses_event_is_like_ai_translation_and_summaries() {
        assert!(parse_event_is_like(r#"{"result":"success","msg":"是","object":null}"#).unwrap());
        assert!(!parse_event_is_like(r#"{"result":"success","msg":"否","object":null}"#).unwrap());
        assert!(parse_event_is_like(r#"{"result":"success","object":true}"#).unwrap());

        let trans = parse_event_ai_translation(
            r#"{"result":"success","object":{"content_eng":"<p>Welcome to <b>AI</b> talk.</p>"}}"#,
        )
        .unwrap();
        assert_eq!(trans, "Welcome to AI talk.");

        let summaries = parse_event_summaries(
            r#"{"result":"success","object":{"ev1":"<p>Summary 1</p>","ev2":"Summary 2"}}"#,
        )
        .unwrap();
        assert_eq!(summaries.get("ev1").map(String::as_str), Some("Summary 1"));
        assert_eq!(summaries.get("ev2").map(String::as_str), Some("Summary 2"));
    }

    #[test]
    fn parse_events_page_handles_hdrc_list_and_enriched_item_fields() {
        let json = r#"{
            "result": "success",
            "object": {
                "currentPage": 1,
                "totalPages": 2,
                "totalRows": 10,
                "resultList": [
                    {
                        "date": "2026-11-05",
                        "hdrcList": [
                            {
                                "hdrcid": "hdrc-901",
                                "bt": "清华论坛",
                                "bt_en": "Tsinghua Forum",
                                "hdlxm": "01",
                                "hdlxmc": "学术讲座",
                                "hdlxmc_en": "Academic Lecture",
                                "fbdwnm": "1001",
                                "fbdwmc": "计算机系",
                                "fbdwmc_en": "Dept. of CS",
                                "kssj": "15:00",
                                "jssj": "17:00",
                                "sfdy": "1",
                                "onlineUrl": "https://meeting.tsinghua.edu.cn/j/123",
                                "handOutUrl": "https://info.tsinghua.edu.cn/handout/901.pdf"
                            }
                        ]
                    }
                ]
            }
        }"#;
        let page = parse_events_page(json).expect("should parse hdrcList groups");
        assert_eq!(page.groups.len(), 1);
        assert_eq!(page.groups[0].date_label, "2026-11-05");
        let ev = &page.groups[0].events[0];
        assert_eq!(ev.id, "hdrc-901");
        assert_eq!(ev.date, "2026-11-05");
        assert_eq!(ev.title_en.as_deref(), Some("Tsinghua Forum"));
        assert_eq!(ev.event_type_en.as_deref(), Some("Academic Lecture"));
        assert_eq!(ev.department_en.as_deref(), Some("Dept. of CS"));
        assert!(ev.is_subscribed);
        assert_eq!(
            ev.online_url.as_deref(),
            Some("https://meeting.tsinghua.edu.cn/j/123")
        );
        assert_eq!(
            ev.handout_url.as_deref(),
            Some("https://info.tsinghua.edu.cn/handout/901.pdf")
        );

        let default_params =
            build_events_all_params(1, &InfoEventFilter::default()).expect("default all params");
        assert_eq!(
            default_params,
            vec![
                ("currentPage".to_owned(), "1".to_owned()),
                ("cjf".to_owned(), "-1".to_owned()),
            ]
        );
    }

    #[test]
    fn day_week_month_params_and_parsers_handle_production_shapes() {
        let filter = InfoEventFilter {
            cjf: Some("1".to_owned()),
            category_code: Some("01".to_owned()),
            department_code: Some("1001".to_owned()),
        };

        // Day params
        let day_params = build_events_day_params("2026-04-08", &filter).expect("day params");
        assert_eq!(
            day_params,
            vec![
                ("day".to_owned(), "2026-04-08".to_owned()),
                ("cjf".to_owned(), "1".to_owned()),
                ("hdlxm".to_owned(), "01".to_owned()),
                ("fbdwnm".to_owned(), "1001".to_owned()),
            ]
        );

        // Week bounds (2026-04-08 is Wednesday -> Mon 2026-04-06 .. Sun 2026-04-12)
        let (ws, we) = week_bounds_for_date("2026-04-08").expect("week bounds");
        assert_eq!(ws, "2026-04-06");
        assert_eq!(we, "2026-04-12");
        assert_eq!(
            week_bounds_for_date("2026-04-12").expect("sunday bounds"),
            ("2026-04-06".to_owned(), "2026-04-12".to_owned())
        );

        let week_params =
            build_week_calendar_params(&ws, &we, &InfoEventFilter::default()).expect("week params");
        assert_eq!(
            week_params,
            vec![
                ("weekStart".to_owned(), "2026-04-06".to_owned()),
                ("weekEnd".to_owned(), "2026-04-12".to_owned()),
                ("cjf".to_owned(), "-1".to_owned()),
            ]
        );

        // Week calendar with items[].tipitem + onlineUrl / handOutUrl
        let week_json = r#"{
            "result": "success",
            "object": [
                {
                    "date": "2026-04-08",
                    "week": "周三",
                    "items": [
                        {
                            "onlineUrl": "https://zoom.us/j/999",
                            "handOutUrl": "https://info.tsinghua.edu.cn/slides.pdf",
                            "tipitem": {
                                "hdrcid": "wk-1",
                                "bt": "系统结构研讨",
                                "kssj": "14:00",
                                "jssj": "15:30",
                                "hddd": "FIT 1-312"
                            }
                        }
                    ]
                }
            ]
        }"#;
        let week_days = parse_events_week_calendar(week_json).expect("week tipitem");
        assert_eq!(week_days.len(), 1);
        assert_eq!(week_days[0].events.len(), 1);
        let wk_ev = &week_days[0].events[0];
        assert_eq!(wk_ev.id, "wk-1");
        assert_eq!(wk_ev.date, "2026-04-08");
        assert_eq!(wk_ev.online_url.as_deref(), Some("https://zoom.us/j/999"));
        assert_eq!(
            wk_ev.handout_url.as_deref(),
            Some("https://info.tsinghua.edu.cn/slides.pdf")
        );

        // Month params
        let month_params = build_events_month_params("2026-04", &filter).expect("month params");
        assert_eq!(
            month_params,
            vec![
                ("cjf".to_owned(), "1".to_owned()),
                ("month".to_owned(), "2026-04".to_owned()),
                ("hdlxm".to_owned(), "01".to_owned()),
                ("fbdwnm".to_owned(), "1001".to_owned()),
            ]
        );

        // FullCalendar month calendar array aggregated by date
        let fc_json = r#"{
            "result": "success",
            "object": [
                {
                    "start": "2026-04-10 10:00:00",
                    "end": "2026-04-10 12:00:00",
                    "title": "报告一",
                    "hdrcid": "fc-1",
                    "content": {
                        "hddd": "主楼327",
                        "bgr": "赵六",
                        "onlineUrl": "https://live.tsinghua.edu.cn/1"
                    }
                },
                {
                    "start": "2026-04-10 14:30:00",
                    "end": "2026-04-10 16:00:00",
                    "title": "报告二",
                    "hdrcid": "fc-2",
                    "content": {
                        "hddd": "六教6A201"
                    }
                },
                {
                    "start": "2026-04-12 09:00:00",
                    "title": "报告三",
                    "hdrcid": "fc-3"
                }
            ]
        }"#;
        let cal = parse_events_month_calendar(fc_json).expect("FullCalendar month");
        assert_eq!(cal.len(), 2);
        assert_eq!(cal[0].date, "2026-04-10");
        assert_eq!(cal[0].count, 2);
        assert!(cal[0].has_events);
        assert_eq!(cal[0].events.len(), 2);
        assert_eq!(cal[0].events[0].id, "fc-1");
        assert_eq!(cal[0].events[0].start_time.as_deref(), Some("10:00:00"));
        assert_eq!(cal[0].events[0].end_time.as_deref(), Some("12:00:00"));
        assert_eq!(cal[0].events[0].location.as_deref(), Some("主楼327"));
        assert_eq!(
            cal[0].events[0].online_url.as_deref(),
            Some("https://live.tsinghua.edu.cn/1")
        );
        assert_eq!(cal[1].date, "2026-04-12");
        assert_eq!(cal[1].count, 1);
        assert_eq!(cal[1].events[0].id, "fc-3");
    }

    #[test]
    fn parse_event_detail_html_supports_ssr_items_thesis_defense_attachments_tags_and_double_escape()
    {
        // 1. Academic event with `.items .item .name/.name_inf`, `<dl class="accessori">`,
        //    `.type .tags span`, `.fbtn.collect.focus`, and double-escaped `#jj_ch`.
        let academic_html = r#"<!DOCTYPE html>
        <html>
        <body>
            <h1 class="detail-title">计算机前沿论坛</h1>
            <div class="type">
                <div class="tags"><span>系统</span><span>AI</span></div>
            </div>
            <a class="fbtn collect focus" href="javascript:void(0)">已收藏</a>
            <div class="items detail-card">
                <div class="item"><div class="name">报告人</div><div class="name_inf">陈教授</div></div>
                <div class="item"><div class="name">主办单位</div><div class="name_inf">计算机系</div></div>
                <div class="item"><div class="name">发布单位</div><div class="name_inf">信息学院</div></div>
                <div class="item"><div class="name">报告地点</div><div class="name_inf">FIT楼二层</div></div>
                <div class="item"><div class="name">报告时间</div><div class="name_inf">2026-05-10 14:00-16:00</div></div>
            </div>
            <dl class="accessori">
                <dt>附件</dt>
                <dd><a href="/b/hdrc_fg/hd_hdrcb/uploadFile/getUrl?wjid=att-101">会议议程.pdf</a></dd>
                <dd><a href="javascript:void(0)" onclick="downloadFile('att-102')">海报.png</a></dd>
            </dl>
            <div id="jj_ch">&amp;lt;p&amp;gt;双重转义正文内容&amp;lt;/p&amp;gt;&amp;lt;p&amp;gt;欢迎参加&amp;lt;/p&amp;gt;</div>
        </body>
        </html>"#;

        let detail = parse_event_detail_html("ev-ssr-1", academic_html).expect("ssr academic");
        assert_eq!(detail.event.speaker.as_deref(), Some("陈教授"));
        assert_eq!(detail.event.organizer.as_deref(), Some("计算机系"));
        assert_eq!(detail.event.publisher_name.as_deref(), Some("信息学院"));
        assert_eq!(detail.event.location.as_deref(), Some("FIT楼二层"));
        assert_eq!(detail.event.date, "2026-05-10");
        assert_eq!(detail.event.start_time.as_deref(), Some("14:00"));
        assert_eq!(detail.event.end_time.as_deref(), Some("16:00"));
        assert_eq!(detail.event.tags, vec!["系统", "AI"]);
        assert!(detail.event.is_favorited);
        assert_eq!(detail.attachments.len(), 2);
        assert_eq!(detail.attachments[0].name, "会议议程.pdf");
        assert_eq!(detail.attachments[0].wjid.as_deref(), Some("att-101"));
        assert_eq!(detail.attachments[1].name, "海报.png");
        assert_eq!(detail.attachments[1].wjid.as_deref(), Some("att-102"));
        assert_eq!(detail.body_html, "<p>双重转义正文内容</p><p>欢迎参加</p>");
        assert_eq!(detail.body_text, "双重转义正文内容\n欢迎参加");

        // 2. Thesis defense event labels: 答辩人 / 培养单位 / 答辩地点 / 答辩时间
        let defense_html = r#"<!DOCTYPE html>
        <html>
        <body>
            <h1>博士学位论文答辩</h1>
            <div class="items">
                <div class="item"><div class="name">答辩人：</div><div class="name_inf">林同学</div></div>
                <div class="item"><div class="name">培养单位：</div><div class="name_inf">自动化系</div></div>
                <div class="item"><div class="name">答辩地点：</div><div class="name_inf">中央主楼511</div></div>
                <div class="item"><div class="name">答辩时间：</div><div class="name_inf">2026年5月18日 09:00-11:30</div></div>
            </div>
        </body>
        </html>"#;

        let defense = parse_event_detail_html("ev-def-1", defense_html).expect("ssr defense");
        assert_eq!(defense.event.speaker.as_deref(), Some("林同学"));
        assert_eq!(defense.event.organizer.as_deref(), Some("自动化系"));
        assert_eq!(defense.event.location.as_deref(), Some("中央主楼511"));
        assert_eq!(defense.event.date, "2026-05-18");
        assert_eq!(defense.event.start_time.as_deref(), Some("09:00"));
        assert_eq!(defense.event.end_time.as_deref(), Some("11:30"));
        assert!(!defense.event.is_favorited);
    }

    #[test]
    fn parses_two_stage_media_and_wave2_builders_and_parsers() {
        // Two-stage media: poster image (`btwjlx != "2"`) -> `/f/image/{btwjid}`,
        // video (`btwjlx == "2"`) -> empty url with `file_id` + `raw_file_type == "2"` for stage-2 `getUrl`.
        let media_json = r#"{
            "result": "success",
            "object": [
                {"hdrcid": "ev-img", "btwjid": "img-file-1", "btwjlx": "1", "bt": "Poster"},
                {"hdrcid": "ev-vid", "btwjid": "vid-file-2", "btwjlx": "2", "bt": "Promo"}
            ]
        }"#;
        let media = parse_event_media(media_json).expect("two-stage media");
        assert_eq!(media.len(), 2);
        assert_eq!(media[0].hdrc_id, "ev-img");
        assert_eq!(media[0].media_type, "image");
        assert_eq!(media[0].url, "/f/image/img-file-1");
        assert_eq!(media[0].file_id.as_deref(), Some("img-file-1"));

        assert_eq!(media[1].hdrc_id, "ev-vid");
        assert_eq!(media[1].media_type, "video");
        assert_eq!(media[1].url, "");
        assert_eq!(media[1].file_id.as_deref(), Some("vid-file-2"));
        assert_eq!(media[1].raw_file_type.as_deref(), Some("2"));

        // Favorite & subscribe pagination params (`currentPage` + optional `dyid`)
        assert_eq!(
            build_favorite_events_page_params(2).unwrap(),
            vec![("currentPage".to_owned(), "2".to_owned())]
        );
        assert_eq!(
            build_subscribed_events_page_params(3, Some("dy-99")).unwrap(),
            vec![
                ("currentPage".to_owned(), "3".to_owned()),
                ("dyid".to_owned(), "dy-99".to_owned()),
            ]
        );
        assert_eq!(
            build_subscribed_events_page_params(1, None).unwrap(),
            vec![("currentPage".to_owned(), "1".to_owned())]
        );

        // View filter paths
        assert_eq!(
            build_view_filter_paths(InfoEventViewKind::Month),
            (
                "/b/hdrc_fg/index/month/condition/hdlx".to_owned(),
                "/b/hdrc_fg/index/month/condition/fbdw".to_owned(),
            )
        );
        assert_eq!(
            build_view_filter_paths(InfoEventViewKind::Week),
            (
                "/b/hdrc_fg/index/week/condition/hdlx".to_owned(),
                "/b/hdrc_fg/index/week/condition/fbdw".to_owned(),
            )
        );
        assert_eq!(
            build_view_filter_paths(InfoEventViewKind::Day),
            (
                "/b/hdrc_fg/index/day/condition/hdlx".to_owned(),
                "/b/hdrc_fg/index/day/condition/fbdw".to_owned(),
            )
        );

        // Subscription dictionary queries must include key even when empty
        assert_eq!(
            build_subscribe_event_types_query(None).unwrap(),
            [("fbdw", "".to_owned())]
        );
        assert_eq!(
            build_subscribe_event_types_query(Some("1001")).unwrap(),
            [("fbdw", "1001".to_owned())]
        );
        assert_eq!(
            build_subscribe_event_units_query(None).unwrap(),
            [("hdlxm", "".to_owned())]
        );
        assert_eq!(
            build_event_hot_tags_query(None).unwrap(),
            [("hdlxm", "".to_owned())]
        );

        // Hot tags parser
        let hot_tags = parse_event_hot_tags(
            r#"{"result":"success","object":[{"bq":"人工智能"},{"bqmc":"讲座"},"音乐会"]}"#,
        )
        .expect("hot tags");
        assert_eq!(hot_tags, vec!["人工智能", "讲座", "音乐会"]);

        // Month flat parser
        let flat = parse_events_month_flat(
            r#"{"result":"success","object":[{"hdrcid":"m-1","bt":"月度活动","hdrq":"2026-04-15"}]}"#,
        )
        .expect("month flat");
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].id, "m-1");
        assert_eq!(flat[0].date, "2026-04-15");
    }

    #[test]
    fn events_all_and_view_filter_params_include_default_cjf_and_parse_variants() {
        let all_params = build_events_all_params(1, &InfoEventFilter::default()).unwrap();
        assert_eq!(
            all_params,
            vec![
                ("currentPage".to_owned(), "1".to_owned()),
                ("cjf".to_owned(), "-1".to_owned()),
            ]
        );

        let filter_params = build_view_filter_params(&InfoEventFilter::default()).unwrap();
        assert_eq!(filter_params, vec![("cjf".to_owned(), "-1".to_owned())]);

        let page_rows = parse_events_page(
            r#"{"result":"success","object":{"currentPage":1,"totalRows":1,"rows":[{"hdrcid":"r-1","bt":"学术报告","hdrq":"2026-12-16"}]}}"#,
        )
        .expect("rows page");
        assert_eq!(page_rows.total_rows, 1);
        assert_eq!(page_rows.groups.len(), 1);
        assert_eq!(page_rows.groups[0].events[0].id, "r-1");

        let page_null = parse_events_page(
            r#"{"result":"success","object":{"currentPage":1,"totalRows":0,"resultList":null}}"#,
        )
        .expect("null resultList page");
        assert!(page_null.groups.is_empty());
        assert_eq!(page_null.total_rows, 0);

        let cats = parse_event_categories(
            r#"{"result":"success","object":{"hdlxList":[{"hdlxm":"01","hdlxmc":"学术讲座"}]}}"#,
        )
        .expect("wrapped hdlxList");
        assert_eq!(cats.len(), 1);
        assert_eq!(cats[0].code, "01");

        let depts = parse_event_departments(
            r#"{"result":"success","object":{"fbdwList":[{"fbdwnm":"100","fbdwmc":"计算机系"}]}}"#,
        )
        .expect("wrapped fbdwList");
        assert_eq!(depts.len(), 1);
        assert_eq!(depts[0].code, "100");
    }
}
