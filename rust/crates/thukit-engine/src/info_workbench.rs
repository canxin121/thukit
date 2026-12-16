//! Tsinghua INFO Portal (`gxfw_fg`) Workbench endpoint constants, DTOs,
//! input validators, and strict JSON/HTML parsers.
//!
//! This module is intentionally transport-free: it defines the relative route
//! paths, validates caller inputs, and strictly parses upstream JSON envelopes
//! and HTML documents into typed DTOs without ever silently converting
//! malformed JSON, HTML login redirects, or envelope errors into empty lists.

use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::info_session::InfoSessionAdapter;
use crate::session::SessionCoordinator;

// ---------------------------------------------------------------------------
// Endpoint path constants
// ---------------------------------------------------------------------------

pub const WORKBENCH_CALENDAR_PATH: &str = "/b/info/gxfw_fg/common/xl";
pub const WORKBENCH_TODO_LIST_PATH: &str = "/b/info/gxfw_fg/common/todo/xtList";
pub const WORKBENCH_TODO_MORE_PATH: &str = "/b/info/gxfw_fg/common/todo/xtList/more";
pub const WORKBENCH_TODO_DONE_PATH: &str = "/b/info/gxfw_fg/common/todo/pageList";
pub const WORKBENCH_TODO_CLEAR_CACHE_PATH: &str = "/b/info/gxfw_fg/common/todo/clearCache";
pub const WORKBENCH_DEADLINE_LIST_PATH: &str = "/b/info/gxfw_fg/common/deadline/list";
pub const WORKBENCH_MSG_UNREAD_COUNT_PATH: &str = "/b/info/gxfw_fg/common/msg/unReadCount";
pub const WORKBENCH_MSG_UNREAD_FIVE_PATH: &str = "/b/info/gxfw_fg/common/msg/unReadlist/five";
pub const WORKBENCH_MSG_PAGE_LIST_PATH: &str = "/b/info/gxfw_fg/common/msg/pageList";
pub const WORKBENCH_MSG_VIEW_PREFIX: &str = "/f/info/gxfw_fg/common/msg/view";
pub const WORKBENCH_MSG_MARK_READ_PATH: &str = "/b/info/gxfw_fg/common/msg/updateRead";
pub const WORKBENCH_FREQUENT_APPS_PATH: &str = "/b/info/gxfw_fg/common/cyfw";
pub const WORKBENCH_FAVORITE_APPS_PATH: &str = "/b/info/gxfw_fg/common/queryFavoriteAppList";
pub const WORKBENCH_UPDATE_FAVORITE_SORT_PATH: &str = "/b/info/gxfw_fg/common/updateFavoriteSort";
pub const WORKBENCH_FAVORITE_DEPS_PATH: &str = "/b/info/gxfw_fg/common/queryFavoriteDepInfo";
pub const WORKBENCH_LAST_LOGIN_PATH: &str = "/b/info/gxfw_fg/common/zjdlsj";
pub const WORKBENCH_LOGIN_LOG_PATH: &str = "/f/info/gxfw_fg/common/loginLog";
pub const WORKBENCH_SET_PROFILE_PREFIX: &str = "/b/info/gxfw_fg/common/setProfile";
pub const WORKBENCH_LANGUAGE_UPDATE_PATH: &str = "/b/languageproperty/update";
pub const WORKBENCH_LANG_CHANGE_PATH: &str = "/f/lang/change";
pub const WORKBENCH_LANG_SYNC_PATH: &str = "/b/info/tagsuggest/syncLanguage2Info";
pub const WORKBENCH_COMMON_SERVICES_LIST_PATH: &str = "/b/info/gxfw_fg/common/cyfwList";
pub const WORKBENCH_EDIT_SUBSCRIBE_PATH: &str = "/b/info/gxfw_fg/common/editSubscribeCondition";
pub const WORKBENCH_IC_CARD_PICTURE_PATH: &str = "/f/info/gxfw_fg/common/cardRoaming/icCardPicture";
pub const WORKBENCH_FAVORITE_NEWS_PREVIEW_PATH: &str =
    "/b/info/gxfw_fg/common/queryFavoriteXxfbList";
pub const WORKBENCH_SUBSCRIBED_NEWS_PREVIEW_PATH: &str =
    "/b/info/gxfw_fg/common/querySubscribeInfomationList/five";
pub const WORKBENCH_FAVORITE_EVENT_COUNT_PREFIX: &str =
    "/b/info/gxfw_fg/common/queryFavoriteEventCount";
pub const WORKBENCH_SUBSCRIBED_EVENTS_PREVIEW_PATH: &str =
    "/b/info/gxfw_fg/common/querySubscribeEventList/six";

pub const SEARCH_ALL_SUM_SIZE_PATH: &str = "/b/all/search/info/all/common/getSearchAllSumSize";
pub const SEARCH_XNZX_TYPE_PATH: &str = "/b/xnzx/search/info/xxfb_fg/teacher/getXnzxType";
pub const SEARCH_XNZX_FBDW_TYPE_PATH: &str = "/b/xnzx/search/info/xxfb_fg/teacher/getXnzxFbdwType";
pub const SEARCH_HDRC_SUM_SIZE_PATH: &str =
    "/b/hdrc/search/info/hdrc_fg/teacher/getSearchHdrcSumSize";
pub const SEARCH_HDRC_TYPE_PATH: &str = "/b/hdrc/search/info/hdrc_fg/teacher/getHdrcSearchType";
pub const SEARCH_HDRC_FBDW_TYPE_PATH: &str =
    "/b/hdrc/search/info/hdrc_fg/teacher/getHdrcSearchFbdwType";
pub const SEARCH_YYFW_SUM_SIZE_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getSearchYyfwSumSize";
pub const SEARCH_YYFW_TYPE_COUNT_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwTypeCount";
pub const SEARCH_YYFW_FBDW_TYPE_COUNT_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwFbdwTypeCountData";
pub const SEARCH_PERSONAL_TYPE_PATH: &str = "/b/search/personal/getPersonalType";
pub const SEARCH_PERSONAL_FBDW_PATH: &str = "/b/search/personal/getPersonalFbdw";
pub const SEARCH_DEPARTMENT_TABS_CONFIG_PATH: &str = "/b/info/common/bmwz_csb/getByDwhWithYyfw";

/// Upper bound on accepted JSON/HTML workbench response payloads.
pub const MAX_WORKBENCH_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
/// Upper bound on accepted write-endpoint JSON response payloads.
pub const MAX_WORKBENCH_WRITE_RESPONSE_BYTES: usize = 64 * 1024;

const MAX_IDENTIFIER_LEN: usize = 128;
const MAX_FAVORITE_SORT_ITEMS: usize = 200;
const MAX_COLLECTION_ITEMS: usize = 2_000;
const WRITE_SUCCESS_RESULT: &str = "success";

// ---------------------------------------------------------------------------
// Error types
// ---------------------------------------------------------------------------

/// Errors produced when validating workbench inputs or parsing INFO workbench
/// JSON/HTML responses.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InfoWorkbenchError {
    #[error("invalid workbench input `{field}`: {reason}")]
    InvalidInput { field: &'static str, reason: String },

    #[error("workbench response exceeds maximum size of {max_bytes} bytes")]
    ResponseTooLarge { max_bytes: usize },

    #[error("workbench response is an HTML login page")]
    HtmlLoginPage,

    #[error("workbench response indicates that INFO login or session is required")]
    LoginRequired,

    #[error("workbench response is HTML instead of expected JSON")]
    HtmlPage,

    #[error("workbench response JSON is malformed: {message}")]
    MalformedJson { message: String },

    #[error("workbench service returned a business failure: {message:?}")]
    BusinessFailure { message: Option<String> },

    #[error("workbench {context} payload is malformed at `{field}`: {reason}")]
    MalformedPayload {
        context: &'static str,
        field: String,
        reason: String,
    },

    #[error("workbench {context} HTML is malformed: {reason}")]
    HtmlMalformed {
        context: &'static str,
        reason: String,
    },

    #[error("workbench session request failed: {message}")]
    Session { message: String },
}

// ---------------------------------------------------------------------------
// Typed DTOs
// ---------------------------------------------------------------------------

/// Academic calendar state returned by `/b/info/gxfw_fg/common/xl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoAcademicCalendarState {
    pub term_code: String,
    pub term_name: String,
    pub term_name_en: String,
    pub week_label: String,
    pub weekday_label: String,
    pub date: String,
    pub date_label: String,
    pub term_start_date: String,
}

/// One pending todo entry inside a workbench todo group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchTodoItem {
    pub title: String,
    pub url: String,
    pub created_at: String,
}

/// A grouped application todo bucket returned by `/b/info/gxfw_fg/common/todo/xtList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchTodoGroup {
    pub id: String,
    pub app_id: String,
    pub yyfw_id: String,
    pub app_name: String,
    pub department: String,
    pub count: u32,
    pub updated_at: String,
    pub items: Vec<InfoWorkbenchTodoItem>,
    /// Todo routing type (`"1"` portal inline detail vs `"2"` external roaming).
    #[serde(default)]
    pub todo_type: String,
    /// Portal module identifier (e.g. `XNZX`, `HDRC`).
    #[serde(default)]
    pub module_id: String,
    /// Icon identifier (`tb`).
    #[serde(default)]
    pub icon_id: String,
}

/// One completed todo entry returned by `/b/info/gxfw_fg/common/todo/pageList?status=1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchDoneTodo {
    pub title: String,
    pub url: String,
    pub created_at: String,
}

/// Paginated completed-todo response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchDonePage {
    pub page: u32,
    pub total_pages: u32,
    pub total_rows: u32,
    pub items: Vec<InfoWorkbenchDoneTodo>,
}

/// A countdown/deadline entry returned by `/b/info/gxfw_fg/common/deadline/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchDeadline {
    pub title: String,
    pub url: String,
    pub content_text: String,
    pub days_remaining: i32,
    pub date_prefix: String,
    pub date_suffix: String,
    /// Deadline identifier (`djsid`).
    #[serde(default)]
    pub id: String,
    /// English title (`djsywbt`).
    #[serde(default)]
    pub title_en: String,
    /// English content text (`djsywnr`, HTML stripped & unescaped).
    #[serde(default)]
    pub content_en: String,
    /// English target URL (`djsywurl`).
    #[serde(default)]
    pub url_en: String,
    /// Department code (`dwh`).
    #[serde(default)]
    pub department_code: String,
    /// Start reminder timestamp in epoch milliseconds (`djskstxsj`).
    #[serde(default)]
    pub start_remind_at_ms: Option<i64>,
    /// Start timestamp in epoch milliseconds (`djskssj`).
    #[serde(default)]
    pub start_at_ms: Option<i64>,
    /// In-progress deadline timestamp in epoch milliseconds (`djsjxzjzsj`).
    #[serde(default)]
    pub in_progress_deadline_ms: Option<i64>,
    /// Final deadline timestamp in epoch milliseconds (`djsjzsj`).
    #[serde(default)]
    pub deadline_ms: Option<i64>,
}

/// One portal message summary entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPortalMessage {
    pub id: String,
    pub title: String,
    pub source: String,
    pub created_at: String,
    pub is_read: bool,
}

/// Paginated portal message list response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPortalMessagePage {
    pub page: u32,
    pub total_pages: u32,
    pub total_rows: u32,
    pub items: Vec<InfoPortalMessage>,
}

/// Parsed portal message detail page from `/f/info/gxfw_fg/common/msg/view/{msg_id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPortalMessageDetail {
    pub id: String,
    pub title: String,
    pub source: String,
    pub created_at: String,
    pub content_text: String,
    pub content_html: String,
}

/// A frequent or favorite workbench application entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchApp {
    pub favorite_id: String,
    pub yyfw_id: String,
    pub name: String,
    pub name_en: String,
    pub category: String,
    pub department: String,
    pub url: String,
    pub mobile_friendly: bool,
}

/// A favorite department entry returned by `/b/info/gxfw_fg/common/queryFavoriteDepInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoFavoriteDepartment {
    pub code: String,
    pub name: String,
}

/// One login log row parsed from `/f/info/gxfw_fg/common/loginLog`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoLoginLogEntry {
    pub login_time: String,
    pub ip_address: String,
    pub location_or_note: String,
}

/// Aggregated workbench snapshot assembled from individual workbench endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchSummary {
    pub calendar: Option<InfoAcademicCalendarState>,
    pub todo_groups: Vec<InfoWorkbenchTodoGroup>,
    pub total_todo_count: u32,
    pub deadlines: Vec<InfoWorkbenchDeadline>,
    pub unread_message_count: u32,
    pub recent_unread_messages: Vec<InfoPortalMessage>,
    pub last_login_time: Option<String>,
}

impl InfoWorkbenchSummary {
    /// Builds a summary and computes `total_todo_count` from `todo_groups`
    /// using saturating addition.
    pub fn from_parts(
        calendar: Option<InfoAcademicCalendarState>,
        todo_groups: Vec<InfoWorkbenchTodoGroup>,
        deadlines: Vec<InfoWorkbenchDeadline>,
        unread_message_count: u32,
        recent_unread_messages: Vec<InfoPortalMessage>,
        last_login_time: Option<String>,
    ) -> Self {
        let total_todo_count = todo_groups
            .iter()
            .fold(0u32, |acc, group| acc.saturating_add(group.count));
        Self {
            calendar,
            todo_groups,
            total_todo_count,
            deadlines,
            unread_message_count,
            recent_unread_messages,
            last_login_time,
        }
    }
}

// ---------------------------------------------------------------------------
// Input validation & request parameter builders
// ---------------------------------------------------------------------------

/// Validates a portal message identifier before embedding it in a path or form
/// parameter. Rejects empty strings, whitespace, control characters, path
/// traversal, and URL/query delimiters.
pub fn validate_message_id(msg_id: &str) -> Result<String, InfoWorkbenchError> {
    validate_safe_identifier("msg_id", msg_id)
}

/// Validates a comma-separated `scids` string for `updateFavoriteSort`.
///
/// Requires at least one non-empty identifier, rejects empty segments (such as
/// leading, trailing, or consecutive commas), rejects duplicate IDs, and
/// restricts each ID to safe identifier characters (`[A-Za-z0-9_-]`).
pub fn validate_favorite_sort_scids(scids: &str) -> Result<String, InfoWorkbenchError> {
    let trimmed = scids.trim();
    if trimmed.is_empty() {
        return Err(invalid_input("scids", "must not be empty"));
    }
    let parts: Vec<&str> = trimmed.split(',').collect();
    validate_favorite_sort_ids(&parts)
}

/// Validates a slice of favorite IDs (`scid`) and formats them as a canonical
/// comma-separated `scids` value for `updateFavoriteSort`.
pub fn validate_favorite_sort_ids(scids: &[&str]) -> Result<String, InfoWorkbenchError> {
    if scids.is_empty() {
        return Err(invalid_input("scids", "must contain at least one scid"));
    }
    if scids.len() > MAX_FAVORITE_SORT_ITEMS {
        return Err(invalid_input(
            "scids",
            format!("must contain at most {MAX_FAVORITE_SORT_ITEMS} items"),
        ));
    }

    let mut normalized = Vec::with_capacity(scids.len());
    for raw in scids {
        let id = validate_safe_identifier("scids", raw)?;
        if normalized.contains(&id) {
            return Err(invalid_input("scids", format!("duplicate scid `{id}`")));
        }
        normalized.push(id);
    }
    Ok(normalized.join(","))
}

/// Validates a 1-based page number.
pub fn validate_page(page: u32) -> Result<u32, InfoWorkbenchError> {
    if page == 0 {
        return Err(invalid_input("page", "must be at least 1"));
    }
    Ok(page)
}

/// Builds the relative path `/f/info/gxfw_fg/common/msg/view/{msg_id}` after
/// validating `msg_id`.
pub fn message_view_path(msg_id: &str) -> Result<String, InfoWorkbenchError> {
    let id = validate_message_id(msg_id)?;
    Ok(format!("{WORKBENCH_MSG_VIEW_PREFIX}/{id}"))
}

/// Builds the query parameters for `WORKBENCH_MSG_PAGE_LIST_PATH`.
pub fn message_page_query(
    is_read: bool,
    page: u32,
) -> Result<Vec<(String, String)>, InfoWorkbenchError> {
    let page = validate_page(page)?;
    Ok(vec![
        (
            "status".to_owned(),
            if is_read { "1" } else { "0" }.to_owned(),
        ),
        ("page".to_owned(), page.to_string()),
    ])
}

/// Builds the query parameters for `WORKBENCH_TODO_DONE_PATH` (`status=1`).
pub fn done_todo_page_query(page: u32) -> Result<Vec<(String, String)>, InfoWorkbenchError> {
    let page = validate_page(page)?;
    Ok(vec![
        ("status".to_owned(), "1".to_owned()),
        ("page".to_owned(), page.to_string()),
    ])
}

/// Builds the query parameters for `WORKBENCH_FAVORITE_APPS_PATH` (`lx=2`).
pub fn favorite_apps_query() -> Vec<(String, String)> {
    vec![("lx".to_owned(), "2".to_owned())]
}

/// Builds the form/query parameters for `WORKBENCH_UPDATE_FAVORITE_SORT_PATH`.
pub fn update_favorite_sort_params(
    scids: &str,
) -> Result<Vec<(String, String)>, InfoWorkbenchError> {
    let validated = validate_favorite_sort_scids(scids)?;
    Ok(vec![("scids".to_owned(), validated)])
}

/// Builds the form/query parameters for `WORKBENCH_MSG_MARK_READ_PATH`.
pub fn mark_message_read_params(
    msg_id: &str,
) -> Result<Vec<(String, String)>, InfoWorkbenchError> {
    let validated = validate_message_id(msg_id)?;
    Ok(vec![("msgId".to_owned(), validated)])
}

/// Builds the query parameters for grouped favorite apps (`lx=1`).
pub fn favorite_apps_grouped_query() -> Vec<(String, String)> {
    vec![("lx".to_owned(), "1".to_owned())]
}

fn validate_safe_identifier(field: &'static str, raw: &str) -> Result<String, InfoWorkbenchError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(invalid_input(field, "must not be empty"));
    }
    if trimmed.len() > MAX_IDENTIFIER_LEN {
        return Err(invalid_input(
            field,
            format!("must be at most {MAX_IDENTIFIER_LEN} bytes"),
        ));
    }
    if !trimmed
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(invalid_input(
            field,
            "must contain only ASCII alphanumeric, `_`, or `-` characters",
        ));
    }
    Ok(trimmed.to_owned())
}

fn invalid_input(field: &'static str, reason: impl Into<String>) -> InfoWorkbenchError {
    InfoWorkbenchError::InvalidInput {
        field,
        reason: reason.into(),
    }
}

// ---------------------------------------------------------------------------
// Strict JSON parsers
// ---------------------------------------------------------------------------

/// Parses `/b/info/gxfw_fg/common/xl` into [`InfoAcademicCalendarState`].
pub fn parse_academic_calendar_state(
    body: &str,
) -> Result<InfoAcademicCalendarState, InfoWorkbenchError> {
    const CTX: &str = "academic_calendar";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let object = require_object_field(&root, "object", CTX)?;

    let term_code = required_string(object, "xnxq", CTX)?;
    let term_name = optional_string(object, "xnxqmc", CTX)?;
    let term_name_en = optional_string(object, "xnxqywmc", CTX)?;
    let week_label = optional_string(object, "zcmc", CTX)?;
    let weekday_label = optional_string(object, "xqmc", CTX)?;
    let date = required_string(object, "rq", CTX)?;
    let date_label = optional_string(object, "rqmc", CTX)?;
    let term_start_date = optional_string(object, "jyzdyt", CTX)?;

    Ok(InfoAcademicCalendarState {
        term_code,
        term_name,
        term_name_en,
        week_label,
        weekday_label,
        date,
        date_label,
        term_start_date,
    })
}

/// Parses `/b/info/gxfw_fg/common/todo/xtList` (and `/more`) into grouped todo
/// buckets.
pub fn parse_workbench_todo_groups(
    body: &str,
) -> Result<Vec<InfoWorkbenchTodoGroup>, InfoWorkbenchError> {
    const CTX: &str = "todo_groups";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let rows = require_object_array(&root, CTX)?;

    let mut groups = Vec::with_capacity(rows.len());
    for (index, row_value) in rows.iter().enumerate() {
        let row = row_value.as_object().ok_or_else(|| {
            malformed_payload(CTX, format!("object[{index}]"), "must be an object")
        })?;

        let id = optional_string(row, "id", CTX)?;
        let app_id = optional_string(row, "apiappid", CTX)?;
        let yyfw_id = optional_string(row, "yyfwid", CTX)?;
        let app_name = required_indexed_string(row, index, "yyfwmc", CTX)?;
        let department = optional_string(row, "fzbmmc", CTX)?;
        let count = required_indexed_u32(row, index, "dbs", CTX)?;
        let updated_at = optional_string(row, "gxsj", CTX)?;
        let todo_type = optional_indexed_id_string(row, index, "type", CTX)?;
        let module_id = optional_indexed_string(row, index, "moduleid", CTX)?;
        let icon_id = optional_indexed_string(row, index, "tb", CTX)?;

        let items = parse_nested_todo_items(row, index, CTX)?;

        groups.push(InfoWorkbenchTodoGroup {
            id,
            app_id,
            yyfw_id,
            app_name,
            department,
            count,
            updated_at,
            items,
            todo_type,
            module_id,
            icon_id,
        });
    }

    Ok(groups)
}

fn parse_nested_todo_items(
    row: &Map<String, Value>,
    group_index: usize,
    ctx: &'static str,
) -> Result<Vec<InfoWorkbenchTodoItem>, InfoWorkbenchError> {
    let candidates = ["dbList", "todoList", "list", "dataList", "items"];
    let Some((field_name, field_value)) = candidates
        .iter()
        .find_map(|key| row.get(*key).map(|v| (*key, v)))
    else {
        return Ok(Vec::new());
    };

    if field_value.is_null() {
        return Ok(Vec::new());
    }

    let array = field_value.as_array().ok_or_else(|| {
        malformed_payload(
            ctx,
            format!("object[{group_index}].{field_name}"),
            "must be an array or null",
        )
    })?;
    if array.len() > MAX_COLLECTION_ITEMS {
        return Err(malformed_payload(
            ctx,
            format!("object[{group_index}].{field_name}"),
            "exceeds maximum item count",
        ));
    }

    let mut items = Vec::with_capacity(array.len());
    for (item_index, item_value) in array.iter().enumerate() {
        let item = item_value.as_object().ok_or_else(|| {
            malformed_payload(
                ctx,
                format!("object[{group_index}].{field_name}[{item_index}]"),
                "must be an object",
            )
        })?;
        let title_raw = required_string_at(
            item,
            "dbbt",
            ctx,
            &format!("object[{group_index}].{field_name}[{item_index}].dbbt"),
        )?;
        let title = clean_plain_text(&title_raw);
        if title.is_empty() {
            return Err(malformed_payload(
                ctx,
                format!("object[{group_index}].{field_name}[{item_index}].dbbt"),
                "title must not be empty",
            ));
        }
        let url = optional_string_at(
            item,
            "dburl",
            ctx,
            &format!("object[{group_index}].{field_name}[{item_index}].dburl"),
        )?;
        let created_at = optional_string_at(
            item,
            "cjsjStr",
            ctx,
            &format!("object[{group_index}].{field_name}[{item_index}].cjsjStr"),
        )?;
        items.push(InfoWorkbenchTodoItem {
            title,
            url,
            created_at,
        });
    }

    Ok(items)
}

/// Parses `/b/info/gxfw_fg/common/todo/pageList` (`status=1`) into
/// [`InfoWorkbenchDonePage`].
pub fn parse_workbench_done_page(
    body: &str,
) -> Result<InfoWorkbenchDonePage, InfoWorkbenchError> {
    const CTX: &str = "todo_done_page";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let page_obj = require_object_field(&root, "object", CTX)?;

    let (page, total_pages, total_rows, rows) = extract_paged_collection(page_obj, CTX)?;
    let mut items = Vec::with_capacity(rows.len());

    for (index, row_value) in rows.iter().enumerate() {
        let row = row_value.as_object().ok_or_else(|| {
            malformed_payload(CTX, format!("items[{index}]"), "must be an object")
        })?;
        let title_raw = required_indexed_string(row, index, "dbbt", CTX)?;
        let title = clean_plain_text(&title_raw);
        if title.is_empty() {
            return Err(malformed_payload(
                CTX,
                format!("items[{index}].dbbt"),
                "title must not be empty",
            ));
        }
        let url = optional_indexed_string(row, index, "yburl", CTX)?;
        let created_at = optional_indexed_string(row, index, "cjsjStr", CTX)?;

        items.push(InfoWorkbenchDoneTodo {
            title,
            url,
            created_at,
        });
    }

    if total_pages == 0 && !items.is_empty() {
        return Err(malformed_payload(
            CTX,
            "object.totalPages",
            "totalPages cannot be 0 when items are non-empty",
        ));
    }

    Ok(InfoWorkbenchDonePage {
        page,
        total_pages,
        total_rows,
        items,
    })
}

/// Parses `/b/info/gxfw_fg/common/deadline/list` into countdown items.
///
/// Strips HTML markup and decodes HTML entities from `djsnr` into
/// `content_text`.
pub fn parse_workbench_deadlines(
    body: &str,
) -> Result<Vec<InfoWorkbenchDeadline>, InfoWorkbenchError> {
    const CTX: &str = "deadlines";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let rows = require_object_array(&root, CTX)?;

    let mut deadlines = Vec::with_capacity(rows.len());
    for (index, row_value) in rows.iter().enumerate() {
        let row = row_value.as_object().ok_or_else(|| {
            malformed_payload(CTX, format!("object[{index}]"), "must be an object")
        })?;
        let title_raw = required_indexed_string(row, index, "djsbt", CTX)?;
        let title = clean_plain_text(&title_raw);
        if title.is_empty() {
            return Err(malformed_payload(
                CTX,
                format!("object[{index}].djsbt"),
                "title must not be empty",
            ));
        }
        let url = optional_indexed_string(row, index, "djsurl", CTX)?;
        let raw_content = optional_indexed_string_allow_multiline(row, index, "djsnr", CTX)?;
        let content_text = strip_html_and_unescape(&raw_content);
        let days_remaining = if row.get("days").is_some_and(|v| !v.is_null()) {
            required_indexed_i32(row, index, "days", CTX)?
        } else if row.get("ts").is_some_and(|v| !v.is_null()) {
            required_indexed_i32(row, index, "ts", CTX)?
        } else {
            0
        };
        let date_prefix = optional_indexed_string(row, index, "jzrqqms", CTX)?;
        let date_suffix = optional_indexed_string(row, index, "jzrqhms", CTX)?;
        let id = optional_indexed_id_string(row, index, "djsid", CTX)?;
        let title_en_raw = optional_indexed_string(row, index, "djsywbt", CTX)?;
        let title_en = if title_en_raw.is_empty() {
            String::new()
        } else {
            clean_plain_text(&title_en_raw)
        };
        let raw_content_en = optional_indexed_string_allow_multiline(row, index, "djsywnr", CTX)?;
        let content_en = strip_html_and_unescape(&raw_content_en);
        let url_en = optional_indexed_string(row, index, "djsywurl", CTX)?;
        let department_code = optional_indexed_id_string(row, index, "dwh", CTX)?;
        let start_remind_at_ms = optional_indexed_i64(row, index, "djskstxsj", CTX)?;
        let start_at_ms = optional_indexed_i64(row, index, "djskssj", CTX)?;
        let in_progress_deadline_ms = optional_indexed_i64(row, index, "djsjxzjzsj", CTX)?;
        let deadline_ms = optional_indexed_i64(row, index, "djsjzsj", CTX)?;

        deadlines.push(InfoWorkbenchDeadline {
            title,
            url,
            content_text,
            days_remaining,
            date_prefix,
            date_suffix,
            id,
            title_en,
            content_en,
            url_en,
            department_code,
            start_remind_at_ms,
            start_at_ms,
            in_progress_deadline_ms,
            deadline_ms,
        });
    }

    Ok(deadlines)
}

/// Parses `/b/info/gxfw_fg/common/msg/unReadCount` into an unread message count.
pub fn parse_unread_message_count(body: &str) -> Result<u32, InfoWorkbenchError> {
    const CTX: &str = "unread_message_count";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let object = root
        .get("object")
        .ok_or_else(|| malformed_payload(CTX, "object", "missing required field"))?;

    match object {
        Value::Number(_) | Value::String(_) => parse_u32_value(object, CTX, "object"),
        Value::Object(map) => {
            for key in ["unReadCount", "unreadCount", "count", "total"] {
                if let Some(value) = map.get(key) {
                    return parse_u32_value(value, CTX, &format!("object.{key}"));
                }
            }
            Err(malformed_payload(
                CTX,
                "object",
                "expected integer count or object with count field",
            ))
        }
        _ => Err(malformed_payload(
            CTX,
            "object",
            "must be a non-negative integer, numeric string, or count object",
        )),
    }
}

/// Parses `/b/info/gxfw_fg/common/msg/unReadlist/five` into unread messages.
pub fn parse_unread_messages_five(
    body: &str,
) -> Result<Vec<InfoPortalMessage>, InfoWorkbenchError> {
    const CTX: &str = "unread_messages_five";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let rows = require_object_array(&root, CTX)?;

    rows.iter()
        .enumerate()
        .map(|(index, row)| parse_portal_message_row(row, index, false, CTX))
        .collect()
}

/// Parses `/b/info/gxfw_fg/common/msg/pageList` (`status=0|1`, `page=1..`) into
/// [`InfoPortalMessagePage`].
pub fn parse_message_page(
    body: &str,
    is_read: bool,
) -> Result<InfoPortalMessagePage, InfoWorkbenchError> {
    const CTX: &str = "message_page";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let page_obj = require_object_field(&root, "object", CTX)?;

    let (page, total_pages, total_rows, rows) = extract_paged_collection(page_obj, CTX)?;
    let items = rows
        .iter()
        .enumerate()
        .map(|(index, row)| parse_portal_message_row(row, index, is_read, CTX))
        .collect::<Result<Vec<_>, _>>()?;

    if total_pages == 0 && !items.is_empty() {
        return Err(malformed_payload(
            CTX,
            "object.totalPages",
            "totalPages cannot be 0 when items are non-empty",
        ));
    }

    Ok(InfoPortalMessagePage {
        page,
        total_pages,
        total_rows,
        items,
    })
}

fn parse_portal_message_row(
    value: &Value,
    index: usize,
    is_read: bool,
    ctx: &'static str,
) -> Result<InfoPortalMessage, InfoWorkbenchError> {
    let row = value
        .as_object()
        .ok_or_else(|| malformed_payload(ctx, format!("items[{index}]"), "must be an object"))?;

    let id = if let Some(raw_xxid) = row.get("xxid") {
        parse_non_empty_id_value(raw_xxid, ctx, &format!("items[{index}].xxid"))?
    } else if let Some(raw_id) = row.get("id") {
        parse_non_empty_id_value(raw_id, ctx, &format!("items[{index}].id"))?
    } else {
        return Err(malformed_payload(
            ctx,
            format!("items[{index}].xxid"),
            "missing required `xxid` or `id` field",
        ));
    };

    let title_raw = required_indexed_string(row, index, "xxbt", ctx)?;
    let title = clean_plain_text(&title_raw);
    if title.is_empty() {
        return Err(malformed_payload(
            ctx,
            format!("items[{index}].xxbt"),
            "title must not be empty",
        ));
    }
    let source = optional_indexed_string(row, index, "xxly", ctx)?;
    let created_at = optional_indexed_string(row, index, "cjsjStr", ctx)?;

    Ok(InfoPortalMessage {
        id,
        title,
        source,
        created_at,
        is_read,
    })
}

/// Parses `/b/info/gxfw_fg/common/cyfw` and
/// `/b/info/gxfw_fg/common/queryFavoriteAppList` into [`InfoWorkbenchApp`] items.
pub fn parse_workbench_apps(body: &str) -> Result<Vec<InfoWorkbenchApp>, InfoWorkbenchError> {
    const CTX: &str = "workbench_apps";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let rows = require_object_array(&root, CTX)?;

    let mut apps = Vec::with_capacity(rows.len());
    for (index, row_value) in rows.iter().enumerate() {
        let row = row_value.as_object().ok_or_else(|| {
            malformed_payload(CTX, format!("object[{index}]"), "must be an object")
        })?;
        let favorite_id = optional_indexed_string(row, index, "scid", CTX)?;
        let yyfw_id = optional_indexed_string(row, index, "yyfwid", CTX)?;
        let name = required_indexed_string(row, index, "yyfwmc", CTX)?;
        let name_en = optional_indexed_string(row, index, "yyfwywmc", CTX)?;
        let category = optional_indexed_string(row, index, "fwlbmc", CTX)?;
        let department = optional_indexed_string(row, index, "fzbmmc", CTX)?;
        let url = optional_indexed_string(row, index, "url", CTX)?;
        let mobile_friendly = parse_optional_bool_flag(row, index, "sbsp", CTX)?;

        apps.push(InfoWorkbenchApp {
            favorite_id,
            yyfw_id,
            name,
            name_en,
            category,
            department,
            url,
            mobile_friendly,
        });
    }

    Ok(apps)
}

/// Parses `/b/info/gxfw_fg/common/queryFavoriteDepInfo` into favorite
/// departments.
pub fn parse_favorite_departments(
    body: &str,
) -> Result<Vec<InfoFavoriteDepartment>, InfoWorkbenchError> {
    const CTX: &str = "favorite_departments";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let rows = require_object_array(&root, CTX)?;

    let mut departments = Vec::with_capacity(rows.len());
    for (index, row_value) in rows.iter().enumerate() {
        let row = row_value.as_object().ok_or_else(|| {
            malformed_payload(CTX, format!("object[{index}]"), "must be an object")
        })?;
        let code = required_indexed_string(row, index, "id", CTX)?;
        let name = required_indexed_string(row, index, "dwmc", CTX)?;
        departments.push(InfoFavoriteDepartment { code, name });
    }

    Ok(departments)
}

/// Parses `/b/info/gxfw_fg/common/zjdlsj` into the optional last-login time
/// string.
pub fn parse_last_login_time(body: &str) -> Result<Option<String>, InfoWorkbenchError> {
    const CTX: &str = "last_login_time";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let Some(object) = root.get("object") else {
        return Err(malformed_payload(CTX, "object", "missing required field"));
    };

    match object {
        Value::Null => Ok(None),
        Value::String(raw) => normalize_optional_timestamp(raw, CTX, "object"),
        Value::Object(map) => {
            for key in ["zjdlsj", "lastLoginTime", "loginTime", "time"] {
                if let Some(value) = map.get(key) {
                    return match value {
                        Value::Null => Ok(None),
                        Value::String(raw) => {
                            normalize_optional_timestamp(raw, CTX, &format!("object.{key}"))
                        }
                        _ => Err(malformed_payload(
                            CTX,
                            format!("object.{key}"),
                            "must be a string or null",
                        )),
                    };
                }
            }
            Err(malformed_payload(
                CTX,
                "object",
                "expected timestamp string, null, or object with zjdlsj/loginTime field",
            ))
        }
        _ => Err(malformed_payload(
            CTX,
            "object",
            "must be a string, null, or timestamp object",
        )),
    }
}

fn normalize_optional_timestamp(
    raw: &str,
    ctx: &'static str,
    field: &str,
) -> Result<Option<String>, InfoWorkbenchError> {
    if raw.chars().any(char::is_control) {
        return Err(malformed_payload(
            ctx,
            field,
            "must not contain control characters",
        ));
    }
    let trimmed = collapse_whitespace(raw);
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed))
    }
}

/// Verifies a workbench write response (`clearCache`, `updateRead`,
/// `updateFavoriteSort`, etc.) strictly returned `result == "success"`.
pub fn parse_write_result(body: &str) -> Result<(), InfoWorkbenchError> {
    const CTX: &str = "write_result";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_WRITE_RESPONSE_BYTES)?;
    match root.get("result") {
        Some(Value::String(result)) if result == WRITE_SUCCESS_RESULT => Ok(()),
        Some(Value::String(other)) => Err(InfoWorkbenchError::BusinessFailure {
            message: Some(other.clone()),
        }),
        Some(_) => Err(malformed_payload(CTX, "result", "must be a string")),
        None => Err(malformed_payload(
            CTX,
            "result",
            "missing required `result` field",
        )),
    }
}

// ---------------------------------------------------------------------------
// Strict HTML parsers
// ---------------------------------------------------------------------------

/// Parses `/f/info/gxfw_fg/common/msg/view/{msg_id}` HTML into
/// [`InfoPortalMessageDetail`].
pub fn parse_message_detail_html(
    id: &str,
    html: &str,
) -> Result<InfoPortalMessageDetail, InfoWorkbenchError> {
    const CTX: &str = "message_detail";
    let id = validate_message_id(id)?;
    ensure_non_login_html(html, CTX)?;

    let document = Html::parse_document(html);

    let title = select_first_text(
        &document,
        &[
            ".msg-title",
            ".xx-title",
            ".detail-title",
            ".article-title",
            "#xxbt",
            "[data-field='xxbt']",
            "h1",
            "h2",
            "h3",
            ".title",
            "title",
        ],
    )
    .ok_or_else(|| InfoWorkbenchError::HtmlMalformed {
        context: CTX,
        reason: "message title element was not found".to_owned(),
    })?;

    let mut source = select_first_text(
        &document,
        &[
            ".msg-source",
            ".xx-source",
            ".detail-source",
            "#xxly",
            "[data-field='xxly']",
            ".source",
        ],
    )
    .unwrap_or_default();

    let mut created_at = select_first_text(
        &document,
        &[
            ".msg-time",
            ".xx-time",
            ".detail-time",
            "#cjsj",
            "[data-field='cjsj']",
            ".time",
            ".date",
        ],
    )
    .unwrap_or_default();

    if source.is_empty() || created_at.is_empty() {
        let meta_text = select_first_text(
            &document,
            &[".msg-meta", ".xx-meta", ".detail-meta", ".meta", ".info"],
        )
        .unwrap_or_default();
        if source.is_empty() {
            source = extract_labeled_value(&meta_text, &["来源：", "来源:", "发布单位：", "发送人："])
                .unwrap_or_default();
        }
        if created_at.is_empty() {
            created_at = extract_labeled_value(
                &meta_text,
                &["时间：", "时间:", "发布时间：", "发送时间："],
            )
            .unwrap_or_default();
        }
    }

    let content_el = select_first_element(
        &document,
        &[
            ".msg-content",
            ".xx-content",
            ".detail-content",
            ".article-content",
            "#xxnr",
            "[data-field='xxnr']",
            ".content",
            "article",
            "main",
        ],
    )
    .ok_or_else(|| InfoWorkbenchError::HtmlMalformed {
        context: CTX,
        reason: "message content element was not found".to_owned(),
    })?;

    let content_html = content_el.inner_html().trim().to_owned();
    let content_text = extract_visible_text(content_el);
    if content_text.is_empty() {
        return Err(InfoWorkbenchError::HtmlMalformed {
            context: CTX,
            reason: "message content is empty".to_owned(),
        });
    }

    Ok(InfoPortalMessageDetail {
        id,
        title,
        source,
        created_at,
        content_text,
        content_html,
    })
}

/// Parses `/f/info/gxfw_fg/common/loginLog` HTML table into login log entries.
pub fn parse_login_log_html(html: &str) -> Result<Vec<InfoLoginLogEntry>, InfoWorkbenchError> {
    const CTX: &str = "login_log";
    ensure_non_login_html(html, CTX)?;

    let document = Html::parse_document(html);
    let table_sel = static_selector("table");
    let tr_sel = static_selector("tr");
    let th_sel = static_selector("th");
    let td_sel = static_selector("td");

    let Some(table) = document.select(&table_sel).next() else {
        // Newer INFO portal `/f/info/gxfw_fg/common/loginLog` renders rows inside
        // `<div class="dlrz ..."><dl><dt>于 YYYY-MM-DD HH:MM:SS,从 IP 登录。</dt></dl></div>`.
        let dlrz_sel = static_selector("div.dlrz");
        let dt_sel = static_selector("dl dt");
        if let Some(container) = document.select(&dlrz_sel).next() {
            let mut entries = Vec::new();
            for dt in container.select(&dt_sel) {
                let text = extract_visible_text(dt);
                if text.is_empty() || is_empty_table_marker(&text) {
                    continue;
                }
                let cleaned = text.trim().trim_start_matches('于').trim();
                let (time_part, rest) = cleaned
                    .split_once(',')
                    .or_else(|| cleaned.split_once('，'))
                    .unwrap_or((cleaned, ""));
                let login_time = time_part.trim().to_owned();
                let after_from = rest.trim().trim_start_matches('从').trim();
                let mut parts = after_from.split_whitespace();
                let ip_address = parts.next().unwrap_or("").trim().to_owned();
                let location_or_note = parts.collect::<Vec<_>>().join(" ");
                if !login_time.is_empty() && !ip_address.is_empty() {
                    entries.push(InfoLoginLogEntry {
                        login_time,
                        ip_address,
                        location_or_note,
                    });
                }
            }
            return Ok(entries);
        }
        return Err(InfoWorkbenchError::HtmlMalformed {
            context: CTX,
            reason: "login log table was not found".to_owned(),
        });
    };

    let mut has_leading_index_col = false;
    let mut entries = Vec::new();

    for row in table.select(&tr_sel) {
        let headers: Vec<String> = row
            .select(&th_sel)
            .map(extract_visible_text)
            .collect();
        if !headers.is_empty() {
            if let Some(first) = headers.first() {
                let first_lower = first.to_ascii_lowercase();
                if first == "序号" || first == "#" || first_lower == "no" || first_lower == "no." {
                    has_leading_index_col = true;
                }
            }
            continue;
        }

        let td_elements: Vec<ElementRef<'_>> = row.select(&td_sel).collect();
        if td_elements.is_empty() {
            continue;
        }

        let cells: Vec<String> = td_elements.iter().copied().map(extract_visible_text).collect();

        // Explicit empty-state table row (e.g., `<td colspan="3">暂无数据</td>`).
        if cells.len() == 1 && is_empty_table_marker(&cells[0]) {
            continue;
        }

        let data_cells: &[String] = if has_leading_index_col && cells.len() >= 3 {
            &cells[1..]
        } else {
            &cells[..]
        };

        if data_cells.len() < 2 {
            return Err(InfoWorkbenchError::HtmlMalformed {
                context: CTX,
                reason: format!(
                    "expected at least 2 data columns per login log row, found {}",
                    data_cells.len()
                ),
            });
        }

        let login_time = data_cells[0].clone();
        let ip_address = data_cells[1].clone();
        let location_or_note = data_cells.get(2).cloned().unwrap_or_default();

        if login_time.is_empty() || ip_address.is_empty() {
            return Err(InfoWorkbenchError::HtmlMalformed {
                context: CTX,
                reason: "login log row has empty login_time or ip_address".to_owned(),
            });
        }

        entries.push(InfoLoginLogEntry {
            login_time,
            ip_address,
            location_or_note,
        });
    }

    Ok(entries)
}

// ---------------------------------------------------------------------------
// Internal envelope, JSON, and HTML helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HtmlClass {
    LoginPage,
    OtherHtml,
}

fn parse_json_envelope(
    body: &str,
    context: &'static str,
    max_bytes: usize,
) -> Result<Map<String, Value>, InfoWorkbenchError> {
    if body.len() > max_bytes {
        return Err(InfoWorkbenchError::ResponseTooLarge { max_bytes });
    }
    if let Some(html_class) = classify_html(body) {
        return match html_class {
            HtmlClass::LoginPage => Err(InfoWorkbenchError::HtmlLoginPage),
            HtmlClass::OtherHtml => Err(InfoWorkbenchError::HtmlPage),
        };
    }

    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(InfoWorkbenchError::MalformedJson {
            message: "response body is empty".to_owned(),
        });
    }

    let value: Value = serde_json::from_str(trimmed).map_err(|error| {
        InfoWorkbenchError::MalformedJson {
            message: error.to_string(),
        }
    })?;
    let root = value
        .as_object()
        .ok_or_else(|| malformed_payload(context, "root", "response root must be a JSON object"))?;

    inspect_envelope(root, context)?;
    Ok(root.clone())
}

fn inspect_envelope(
    root: &Map<String, Value>,
    context: &'static str,
) -> Result<(), InfoWorkbenchError> {
    if let Some(result) = root.get("result") {
        let result = result
            .as_str()
            .ok_or_else(|| malformed_payload(context, "result", "must be a string when present"))?;
        if !result.eq_ignore_ascii_case(WRITE_SUCCESS_RESULT) {
            return Err(classify_business_failure(root, result));
        }
    }

    if let Some(success) = root.get("success") {
        match success {
            Value::Bool(true) => {}
            Value::Bool(false) => return Err(classify_business_failure(root, "success=false")),
            _ => {
                return Err(malformed_payload(
                    context,
                    "success",
                    "must be a boolean when present",
                ));
            }
        }
    }

    if let Some(error) = root.get("error") {
        match error {
            Value::Null | Value::Bool(false) => {}
            Value::Bool(true) => return Err(classify_business_failure(root, "error")),
            Value::String(s) if s.trim().is_empty() => {}
            Value::String(s) => return Err(classify_business_failure(root, s)),
            _ => return Err(classify_business_failure(root, "error")),
        }
    }

    for field in ["message", "msg"] {
        let Some(message) = root.get(field).and_then(Value::as_str) else {
            continue;
        };
        if has_login_marker(message) {
            return Err(InfoWorkbenchError::LoginRequired);
        }
        if has_failure_marker(message) {
            return Err(InfoWorkbenchError::BusinessFailure {
                message: business_message(root, message),
            });
        }
    }

    Ok(())
}

/// Returns `true` when a 200 OK workbench/portal response body is actually a
/// login HTML page or a JSON envelope signaling an expired/missing INFO session
/// (e.g. `{"result":"error","msg":"请先登录"}`).
pub(crate) fn looks_like_workbench_login_response(body: &str) -> bool {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return false;
    }
    if matches!(classify_html(trimmed), Some(HtmlClass::LoginPage)) {
        return true;
    }
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(trimmed) else {
        return false;
    };
    matches!(
        inspect_envelope(&root, "login_probe"),
        Err(InfoWorkbenchError::LoginRequired)
    )
}

fn classify_business_failure(root: &Map<String, Value>, fallback: &str) -> InfoWorkbenchError {
    let message = business_message(root, fallback);
    let has_login = ["msg", "message", "error"].iter().any(|field| {
        root.get(*field)
            .and_then(Value::as_str)
            .is_some_and(has_login_marker)
    });
    if has_login_marker(fallback)
        || has_login
        || message.as_deref().is_some_and(has_login_marker)
    {
        InfoWorkbenchError::LoginRequired
    } else {
        InfoWorkbenchError::BusinessFailure { message }
    }
}

fn business_message(root: &Map<String, Value>, fallback: &str) -> Option<String> {
    for field in ["msg", "message", "error", "result"] {
        if let Some(value) = root.get(field).and_then(Value::as_str) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    let fallback = fallback.trim();
    (!fallback.is_empty()).then(|| fallback.to_owned())
}

fn classify_html(body: &str) -> Option<HtmlClass> {
    let trimmed = body.trim_start_matches('\u{feff}').trim_start();
    if matches!(trimmed.as_bytes().first(), Some(b'{' | b'[' | b'"')) {
        return None;
    }
    if !trimmed.starts_with('<') {
        return has_login_marker(trimmed).then_some(HtmlClass::LoginPage);
    }
    let lower = trimmed.to_ascii_lowercase();
    let compact: String = lower
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .collect();
    let identity_form = contains_input_name(&compact, "i_user")
        && contains_input_name(&compact, "i_pass")
        && (compact.contains("password") || compact.contains("i_pass") || compact.contains("登录"));
    let generic_login_form = lower.contains("<form")
        && (lower.contains("password") || lower.contains("username") || lower.contains("登录"));
    let webvpn_login = trimmed.contains("清华大学WebVPN") || trimmed.contains("您即将登录");

    Some(
        if identity_form || generic_login_form || webvpn_login || has_login_marker(&lower) {
            HtmlClass::LoginPage
        } else {
            HtmlClass::OtherHtml
        },
    )
}

fn ensure_non_login_html(html: &str, context: &'static str) -> Result<(), InfoWorkbenchError> {
    if html.len() > MAX_WORKBENCH_RESPONSE_BYTES {
        return Err(InfoWorkbenchError::ResponseTooLarge {
            max_bytes: MAX_WORKBENCH_RESPONSE_BYTES,
        });
    }
    let trimmed = html.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(InfoWorkbenchError::HtmlMalformed {
            context,
            reason: "HTML document is empty".to_owned(),
        });
    }
    match classify_html(trimmed) {
        Some(HtmlClass::LoginPage) => Err(InfoWorkbenchError::HtmlLoginPage),
        Some(HtmlClass::OtherHtml) => Ok(()),
        None => Err(InfoWorkbenchError::HtmlMalformed {
            context,
            reason: "response does not appear to be an HTML document".to_owned(),
        }),
    }
}

fn contains_input_name(compact_html: &str, name: &str) -> bool {
    [
        format!("name=\"{name}\""),
        format!("name='{name}'"),
        format!("name={name}"),
    ]
    .iter()
    .any(|pattern| compact_html.contains(pattern))
}

fn has_login_marker(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "/do/off/ui/auth/login",
        "登录失效",
        "登录已失效",
        "登录超时",
        "登陆超时",
        "会话已过期",
        "会话已失效",
        "请先登录",
        "请重新登录",
        "未登录",
        "请登录",
        "session expired",
        "not logged in",
        "session invalid",
        "login required",
        "authentication required",
        "unauthorized",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn has_failure_marker(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "系统异常",
        "系统错误",
        "内部错误",
        "操作失败",
        "请求失败",
        "查询失败",
        "无权限",
        "没有权限",
        "非法请求",
        "参数错误",
        "forbidden",
        "internal server error",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn require_object_field<'a>(
    root: &'a Map<String, Value>,
    field: &str,
    context: &'static str,
) -> Result<&'a Map<String, Value>, InfoWorkbenchError> {
    root.get(field)
        .and_then(Value::as_object)
        .ok_or_else(|| malformed_payload(context, field, "must be a JSON object"))
}

fn require_object_array<'a>(
    root: &'a Map<String, Value>,
    context: &'static str,
) -> Result<&'a [Value], InfoWorkbenchError> {
    let object = root
        .get("object")
        .ok_or_else(|| malformed_payload(context, "object", "missing required field"))?;

    let slice = match object {
        Value::Array(items) => items.as_slice(),
        Value::Object(map) => {
            let mut found = None;
            for key in ["dataList", "resultList", "list", "rows"] {
                if let Some(val) = map.get(key) {
                    let arr = val.as_array().ok_or_else(|| {
                        malformed_payload(context, format!("object.{key}"), "must be an array")
                    })?;
                    found = Some(arr.as_slice());
                    break;
                }
            }
            found.ok_or_else(|| {
                malformed_payload(
                    context,
                    "object",
                    "must be an array or an object containing dataList/resultList/list/rows",
                )
            })?
        }
        _ => {
            return Err(malformed_payload(
                context,
                "object",
                "must be an array or collection object",
            ));
        }
    };

    if slice.len() > MAX_COLLECTION_ITEMS {
        return Err(malformed_payload(
            context,
            "object",
            "collection exceeds maximum item limit",
        ));
    }
    Ok(slice)
}

fn extract_paged_collection<'a>(
    page_obj: &'a Map<String, Value>,
    context: &'static str,
) -> Result<(u32, u32, u32, &'a [Value]), InfoWorkbenchError> {
    let rows = ["resultList", "dataList", "list", "rows"]
        .iter()
        .find_map(|key| page_obj.get(*key).map(|value| (*key, value)))
        .ok_or_else(|| {
            malformed_payload(
                context,
                "object",
                "missing required list field (resultList/dataList/list/rows)",
            )
        })?;
    let rows = rows
        .1
        .as_array()
        .ok_or_else(|| malformed_payload(context, format!("object.{}", rows.0), "must be an array"))?
        .as_slice();
    if rows.len() > MAX_COLLECTION_ITEMS {
        return Err(malformed_payload(
            context,
            "object",
            "page exceeds maximum item limit",
        ));
    }

    let page = optional_u32_any(
        page_obj,
        &["currentPage", "page", "pageNo", "pageNum"],
        context,
    )?
    .unwrap_or(1);
    let total_pages = optional_u32_any(page_obj, &["totalPages", "totalPage"], context)?
        .ok_or_else(|| {
            malformed_payload(
                context,
                "object.totalPages",
                "missing required pagination field `totalPages`",
            )
        })?;
    let total_rows = optional_u32_any(
        page_obj,
        &["totalRows", "totalCount", "total", "recordsTotal"],
        context,
    )?
    .unwrap_or(rows.len() as u32);

    Ok((page, total_pages, total_rows, rows))
}

fn required_string(
    map: &Map<String, Value>,
    field: &str,
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    required_string_at(map, field, context, &format!("object.{field}"))
}

fn required_indexed_string(
    map: &Map<String, Value>,
    index: usize,
    field: &str,
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    required_string_at(map, field, context, &format!("object[{index}].{field}"))
}

fn required_string_at(
    map: &Map<String, Value>,
    field: &str,
    context: &'static str,
    path: &str,
) -> Result<String, InfoWorkbenchError> {
    let raw = map
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| malformed_payload(context, path, "must be a non-empty string"))?;
    if raw.chars().any(char::is_control) {
        return Err(malformed_payload(
            context,
            path,
            "must not contain control characters",
        ));
    }
    let trimmed = collapse_whitespace(raw);
    if trimmed.is_empty() {
        return Err(malformed_payload(context, path, "must not be empty"));
    }
    Ok(trimmed)
}

fn optional_string(
    map: &Map<String, Value>,
    field: &str,
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    optional_string_at(map, field, context, &format!("object.{field}"))
}

fn optional_indexed_string(
    map: &Map<String, Value>,
    index: usize,
    field: &str,
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    optional_string_at(map, field, context, &format!("object[{index}].{field}"))
}

fn optional_string_at(
    map: &Map<String, Value>,
    field: &str,
    context: &'static str,
    path: &str,
) -> Result<String, InfoWorkbenchError> {
    match map.get(field) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(raw)) => {
            if raw.chars().any(char::is_control) {
                return Err(malformed_payload(
                    context,
                    path,
                    "must not contain control characters",
                ));
            }
            Ok(collapse_whitespace(raw))
        }
        Some(_) => Err(malformed_payload(context, path, "must be a string or null")),
    }
}

fn optional_indexed_string_allow_multiline(
    map: &Map<String, Value>,
    index: usize,
    field: &str,
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    let path = format!("object[{index}].{field}");
    match map.get(field) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(raw)) => Ok(raw.clone()),
        Some(_) => Err(malformed_payload(context, path, "must be a string or null")),
    }
}

fn optional_indexed_id_string(
    map: &Map<String, Value>,
    index: usize,
    field: &str,
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    let path = format!("object[{index}].{field}");
    match map.get(field) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(raw)) => {
            if raw.chars().any(char::is_control) {
                return Err(malformed_payload(
                    context,
                    path,
                    "must not contain control characters",
                ));
            }
            Ok(collapse_whitespace(raw))
        }
        Some(Value::Number(num)) => Ok(num.to_string()),
        Some(_) => Err(malformed_payload(
            context,
            path,
            "must be a string, number, or null",
        )),
    }
}

fn optional_indexed_i64(
    map: &Map<String, Value>,
    index: usize,
    field: &str,
    context: &'static str,
) -> Result<Option<i64>, InfoWorkbenchError> {
    let path = format!("object[{index}].{field}");
    match map.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(num)) => num
            .as_i64()
            .map(Some)
            .ok_or_else(|| malformed_payload(context, &path, "must be a 64-bit integer")),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            trimmed
                .parse::<i64>()
                .map(Some)
                .map_err(|_| malformed_payload(context, &path, "must be a 64-bit integer string"))
        }
        Some(_) => Err(malformed_payload(
            context,
            path,
            "must be a 64-bit integer, integer string, or null",
        )),
    }
}

fn parse_usize_value(
    value: &Value,
    context: &'static str,
    path: &str,
) -> Result<usize, InfoWorkbenchError> {
    match value {
        Value::Number(num) => num
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| malformed_payload(context, path, "must be a non-negative integer")),
        Value::String(s) => s
            .trim()
            .parse::<usize>()
            .map_err(|_| malformed_payload(context, path, "must be a non-negative integer string")),
        _ => Err(malformed_payload(
            context,
            path,
            "must be a non-negative integer or numeric string",
        )),
    }
}

fn parse_non_empty_id_value(
    value: &Value,
    context: &'static str,
    path: &str,
) -> Result<String, InfoWorkbenchError> {
    let raw = match value {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => {
            return Err(malformed_payload(
                context,
                path,
                "must be a non-empty string or integer id",
            ));
        }
    };
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return Err(malformed_payload(
            context,
            path,
            "id must be non-empty and free of control characters",
        ));
    }
    Ok(raw)
}

fn required_indexed_u32(
    map: &Map<String, Value>,
    index: usize,
    field: &str,
    context: &'static str,
) -> Result<u32, InfoWorkbenchError> {
    let path = format!("object[{index}].{field}");
    let value = map
        .get(field)
        .ok_or_else(|| malformed_payload(context, &path, "missing required integer field"))?;
    parse_u32_value(value, context, &path)
}

fn required_indexed_i32(
    map: &Map<String, Value>,
    index: usize,
    field: &str,
    context: &'static str,
) -> Result<i32, InfoWorkbenchError> {
    let path = format!("object[{index}].{field}");
    let value = map
        .get(field)
        .ok_or_else(|| malformed_payload(context, &path, "missing required integer field"))?;
    parse_i32_value(value, context, &path)
}

fn optional_u32_any(
    map: &Map<String, Value>,
    fields: &[&str],
    context: &'static str,
) -> Result<Option<u32>, InfoWorkbenchError> {
    for field in fields {
        if let Some(value) = map.get(*field) {
            if value.is_null() {
                continue;
            }
            return parse_u32_value(value, context, &format!("object.{field}")).map(Some);
        }
    }
    Ok(None)
}

fn parse_u32_value(
    value: &Value,
    context: &'static str,
    path: &str,
) -> Result<u32, InfoWorkbenchError> {
    match value {
        Value::Number(num) => num
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| malformed_payload(context, path, "must be a non-negative 32-bit integer")),
        Value::String(s) => s
            .trim()
            .parse::<u32>()
            .map_err(|_| malformed_payload(context, path, "must be a non-negative integer string")),
        _ => Err(malformed_payload(
            context,
            path,
            "must be a non-negative integer or numeric string",
        )),
    }
}

fn parse_i32_value(
    value: &Value,
    context: &'static str,
    path: &str,
) -> Result<i32, InfoWorkbenchError> {
    match value {
        Value::Number(num) => num
            .as_i64()
            .or_else(|| {
                num.as_f64()
                    .filter(|f| f.is_finite())
                    .map(|f| f.round() as i64)
            })
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| malformed_payload(context, path, "must be a 32-bit integer")),
        Value::String(s) => s
            .trim()
            .parse::<i32>()
            .map_err(|_| malformed_payload(context, path, "must be an integer string")),
        _ => Err(malformed_payload(
            context,
            path,
            "must be an integer or integer string",
        )),
    }
}

fn parse_optional_bool_flag(
    map: &Map<String, Value>,
    index: usize,
    field: &str,
    context: &'static str,
) -> Result<bool, InfoWorkbenchError> {
    let path = format!("object[{index}].{field}");
    match map.get(field) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(0) => Ok(false),
            Some(1) => Ok(true),
            _ => Err(malformed_payload(context, path, "must be 0 or 1")),
        },
        Some(Value::String(s)) => {
            let lower = s.trim().to_ascii_lowercase();
            match lower.as_str() {
                "" | "0" | "false" | "no" | "否" | "n" => Ok(false),
                "1" | "true" | "yes" | "是" | "y" => Ok(true),
                _ if field == "sbsp" => {
                    Ok(lower.contains("手机")
                        || lower.contains("移动")
                        || lower.contains("mobile")
                        || lower.contains("h5")
                        || lower.contains("app"))
                }
                _ => Err(malformed_payload(
                    context,
                    path,
                    "must be a recognized boolean flag",
                )),
            }
        }
        Some(_) => Err(malformed_payload(
            context,
            path,
            "must be a boolean, 0/1, string flag, or null",
        )),
    }
}

fn malformed_payload(
    context: &'static str,
    field: impl Into<String>,
    reason: impl Into<String>,
) -> InfoWorkbenchError {
    InfoWorkbenchError::MalformedPayload {
        context,
        field: field.into(),
        reason: reason.into(),
    }
}

fn static_selector(selector: &str) -> Selector {
    Selector::parse(selector).expect("static CSS selector must be valid")
}

fn select_first_element<'a>(document: &'a Html, selectors: &[&str]) -> Option<ElementRef<'a>> {
    for raw_sel in selectors {
        let sel = static_selector(raw_sel);
        if let Some(element) = document.select(&sel).next() {
            return Some(element);
        }
    }
    None
}

fn select_first_text(document: &Html, selectors: &[&str]) -> Option<String> {
    for raw_sel in selectors {
        let sel = static_selector(raw_sel);
        for element in document.select(&sel) {
            let text = extract_visible_text(element);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn extract_visible_text(element: ElementRef<'_>) -> String {
    let mut out = String::new();
    collect_visible_text(element, &mut out);
    collapse_whitespace(&out)
}

fn collect_visible_text(element: ElementRef<'_>, out: &mut String) {
    let tag = element.value().name();
    if matches!(tag, "script" | "style" | "noscript") {
        return;
    }
    if tag == "br" {
        out.push(' ');
        return;
    }

    let is_block = matches!(
        tag,
        "p" | "div" | "li" | "tr" | "td" | "th" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            | "section" | "article" | "header" | "footer" | "blockquote"
    );
    if is_block && !out.is_empty() {
        out.push(' ');
    }

    for child in element.children() {
        match child.value() {
            Node::Text(text) => out.push_str(text),
            Node::Element(_) => {
                if let Some(child_el) = ElementRef::wrap(child) {
                    collect_visible_text(child_el, out);
                }
            }
            _ => {}
        }
    }

    if is_block {
        out.push(' ');
    }
}

fn strip_html_and_unescape(raw: &str) -> String {
    if raw.trim().is_empty() {
        return String::new();
    }
    let pass1 = html_fragment_to_text(raw);
    // Handle entity-encoded HTML such as `&lt;p&gt;Hello &amp;amp; world&lt;/p&gt;`.
    if looks_like_html_markup(&pass1) {
        html_fragment_to_text(&pass1)
    } else {
        pass1
    }
}

fn html_fragment_to_text(raw: &str) -> String {
    let fragment = Html::parse_fragment(raw);
    let mut out = String::new();
    collect_visible_text(fragment.root_element(), &mut out);
    collapse_whitespace(&out)
}

fn looks_like_html_markup(value: &str) -> bool {
    let bytes = value.as_bytes();
    for (idx, &byte) in bytes.iter().enumerate() {
        if byte == b'<' {
            if let Some(&next) = bytes.get(idx + 1) {
                if next.is_ascii_alphabetic() || next == b'/' {
                    if bytes[idx + 1..].contains(&b'>') {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn clean_plain_text(raw: &str) -> String {
    if raw.contains('&') || looks_like_html_markup(raw) {
        strip_html_and_unescape(raw)
    } else {
        collapse_whitespace(raw)
    }
}

fn collapse_whitespace(value: &str) -> String {
    value
        .split(|ch: char| ch.is_whitespace() || ch == '\u{00a0}')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn extract_labeled_value(text: &str, labels: &[&str]) -> Option<String> {
    for label in labels {
        if let Some(pos) = text.find(label) {
            let rest = text[pos + label.len()..].trim_start();
            let value = rest
                .split(['|', '｜', '\t'])
                .next()
                .unwrap_or("")
                .trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

fn is_empty_table_marker(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "暂无数据" | "暂无记录" | "没有数据" | "无数据" | "no data" | "no records"
    )
}

// ---------------------------------------------------------------------------
// Extended Workbench endpoints: profile preferences, language, cyfwList
// ---------------------------------------------------------------------------

/// Builds `/b/info/gxfw_fg/common/setProfile/{key}/{value}` after validating
/// both path segments (e.g. `p_sys_homepage`, `p_yyhdpage_tab`, `p_yyhdpage_sort`).
pub fn set_profile_preference_path(
    key: &str,
    value: &str,
) -> Result<String, InfoWorkbenchError> {
    let key = validate_safe_identifier("key", key)?;
    let value = validate_safe_identifier("value", value)?;
    Ok(format!("{WORKBENCH_SET_PROFILE_PREFIX}/{key}/{value}"))
}

/// Normalizes a portal language code (`zh`, `zh_CN`, `en`, `en_US`) and builds
/// query parameters for [`WORKBENCH_LANG_CHANGE_PATH`] (`websiteShowLanguage`).
pub fn set_portal_language_params(
    lang: &str,
) -> Result<Vec<(String, String)>, InfoWorkbenchError> {
    let raw = validate_safe_identifier("lang", lang)?;
    let normalized = match raw.to_ascii_lowercase().as_str() {
        "zh" | "zh_cn" | "zh-cn" | "cn" => "zh_CN".to_owned(),
        "en" | "en_us" | "en-us" => "en_US".to_owned(),
        _ => raw,
    };
    Ok(vec![("websiteShowLanguage".to_owned(), normalized)])
}

/// Parses common/frequent services returned by [`WORKBENCH_COMMON_SERVICES_LIST_PATH`].
///
/// Supports both flat `InfoWorkbenchApp` arrays and grouped `{ "title": ..., "children": [...] }`
/// arrays returned by `/b/info/gxfw_fg/common/cyfw/list`.
pub fn parse_common_services_list(
    body: &str,
) -> Result<Vec<InfoWorkbenchApp>, InfoWorkbenchError> {
    const CTX: &str = "common_services_list";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let rows = require_object_array(&root, CTX)?;
    const GROUP_ARRAY_KEYS: &[&str] = &[
        "children",
        "list",
        "yyfwList",
        "appList",
        "items",
        "dataList",
        "resultList",
        "rows",
        "yyfwxxList",
        "fwList",
        "apps",
        "data",
    ];
    let is_grouped = rows.iter().any(|v| {
        v.as_object().is_some_and(|o| {
            !o.contains_key("yyfwmc")
                && (GROUP_ARRAY_KEYS
                    .iter()
                    .any(|k| o.get(*k).is_some_and(|val| val.is_array() || val.is_null()))
                    || o.values().any(Value::is_array))
        })
    });
    if !is_grouped {
        if let Ok(flat) = parse_workbench_apps(body) {
            return Ok(flat);
        }
        // Fallback for flat rows that use alternate title/name keys (e.g. fwmc/sxmc/mc/title/name).
        let mut apps = Vec::new();
        for (index, item_val) in rows.iter().enumerate() {
            let Some(row) = item_val.as_object() else {
                continue;
            };
            let Some(name) = ["yyfwmc", "sxmc", "fwmc", "mc", "name", "title", "fzmc"]
                .iter()
                .find_map(|k| {
                    row.get(*k)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .map(str::to_owned)
            else {
                continue;
            };
            let favorite_id = optional_indexed_string(row, index, "scid", CTX)?;
            let mut yyfw_id = optional_indexed_string(row, index, "yyfwid", CTX)?;
            if yyfw_id.is_empty() {
                if let Some(id_val) = row
                    .get("id")
                    .or_else(|| row.get("fzid"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    yyfw_id = id_val.to_owned();
                }
            }
            let name_en = optional_indexed_string(row, index, "yyfwywmc", CTX)?;
            let category = optional_indexed_string(row, index, "fwlbmc", CTX)?;
            let department = optional_indexed_string(row, index, "fzbmmc", CTX)?;
            let url = optional_indexed_string(row, index, "url", CTX)?;
            let mobile_friendly = parse_optional_bool_flag(row, index, "sbsp", CTX)?;
            apps.push(InfoWorkbenchApp {
                favorite_id,
                yyfw_id,
                name,
                name_en,
                category,
                department,
                url,
                mobile_friendly,
            });
        }
        return Ok(apps);
    }
    let mut apps = Vec::new();
    for group in rows {
        let Some(group_obj) = group.as_object() else {
            continue;
        };
        let group_title = ["title", "fwlbmc", "flmc", "fzmc", "groupName", "mc", "name"]
            .iter()
            .find_map(|k| {
                group_obj
                    .get(*k)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .map(str::to_owned);
        let Some(children) = GROUP_ARRAY_KEYS
            .iter()
            .find_map(|k| group_obj.get(*k).and_then(Value::as_array))
            .or_else(|| group_obj.values().find_map(Value::as_array))
        else {
            continue;
        };
        for (index, child_val) in children.iter().enumerate() {
            let Some(row) = child_val.as_object() else {
                continue;
            };
            let name = ["yyfwmc", "sxmc", "fwmc", "mc", "name", "title"]
                .iter()
                .find_map(|k| row.get(*k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
                .map(str::to_owned);
            let Some(name) = name else {
                continue;
            };
            let favorite_id = optional_indexed_string(row, index, "scid", CTX)?;
            let mut yyfw_id = optional_indexed_string(row, index, "yyfwid", CTX)?;
            if yyfw_id.is_empty() {
                if let Some(id_val) = row.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    yyfw_id = id_val.to_owned();
                }
            }
            let name_en = optional_indexed_string(row, index, "yyfwywmc", CTX)?;
            let mut category = optional_indexed_string(row, index, "fwlbmc", CTX)?;
            if category.is_empty() {
                if let Some(ref gt) = group_title {
                    category = gt.clone();
                }
            }
            let department = optional_indexed_string(row, index, "fzbmmc", CTX)?;
            let url = optional_indexed_string(row, index, "url", CTX)?;
            let mobile_friendly = parse_optional_bool_flag(row, index, "sbsp", CTX)?;
            apps.push(InfoWorkbenchApp {
                favorite_id,
                yyfw_id,
                name,
                name_en,
                category,
                department,
                url,
                mobile_friendly,
            });
        }
    }
    Ok(apps)
}

/// Updates a user portal preference via
/// `/b/info/gxfw_fg/common/setProfile/{key}/{value}`.
pub async fn set_profile_preference(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    key: &str,
    value: &str,
) -> Result<(), InfoWorkbenchError> {
    let path = set_profile_preference_path(key, value)?;
    let body = session
        .post_portal_write(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_write_result(&body)
}

/// Updates the portal UI language via live `POST /f/lang/change?websiteShowLanguage=...`
/// followed by `POST /b/info/tagsuggest/syncLanguage2Info`.
pub async fn set_portal_language(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    lang: &str,
) -> Result<(), InfoWorkbenchError> {
    let params = set_portal_language_params(lang)?;
    let refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let change_body = match session
        .get_portal_page(coordinator, WORKBENCH_LANG_CHANGE_PATH, &refs)
        .await
    {
        Ok(body) => body,
        Err(_) => session
            .post_portal_write(coordinator, WORKBENCH_LANG_CHANGE_PATH, &refs, &refs)
            .await
            .map_err(|err| InfoWorkbenchError::Session {
                message: err.to_string(),
            })?,
    };
    if matches!(classify_html(&change_body), Some(HtmlClass::LoginPage)) {
        return Err(InfoWorkbenchError::HtmlLoginPage);
    }
    if let Ok(Value::Object(root)) = serde_json::from_str::<Value>(change_body.trim()) {
        inspect_envelope(&root, "lang_change")?;
    }
    let sync_body = session
        .post_portal_write(coordinator, WORKBENCH_LANG_SYNC_PATH, &[], &[])
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    if matches!(classify_html(&sync_body), Some(HtmlClass::LoginPage)) {
        return Err(InfoWorkbenchError::HtmlLoginPage);
    }
    if let Ok(Value::Object(root)) = serde_json::from_str::<Value>(sync_body.trim()) {
        inspect_envelope(&root, "lang_sync")?;
    }
    Ok(())
}

/// Edits an existing subscription condition via
/// `POST /b/info/gxfw_fg/common/editSubscribeCondition`.
pub async fn edit_subscribe_condition(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    rule_id: &str,
    module_id: &str,
    dygz: &str,
) -> Result<(), InfoWorkbenchError> {
    let rule_id = validate_safe_identifier("rule_id", rule_id)?;
    let module_id = validate_safe_identifier("module_id", module_id)?;
    let trimmed_dygz = dygz.trim();
    if trimmed_dygz.is_empty() || trimmed_dygz.chars().any(char::is_control) {
        return Err(invalid_input("dygz", "must be a non-empty condition string"));
    }
    let body = session
        .post_portal_write(
            coordinator,
            WORKBENCH_EDIT_SUBSCRIBE_PATH,
            &[],
            &[
                ("id", rule_id.as_str()),
                ("dyid", rule_id.as_str()),
                ("mkid", module_id.as_str()),
                ("dygz", trimmed_dygz),
            ],
        )
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_write_result(&body)
}

/// Fetches the user's IC card photo bytes via
/// `GET /f/info/gxfw_fg/common/cardRoaming/icCardPicture`.
pub async fn fetch_ic_card_picture_bytes(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<u8>, InfoWorkbenchError> {
    let downloaded = session
        .get_portal_bytes(coordinator, WORKBENCH_IC_CARD_PICTURE_PATH, &[], 4 * 1024 * 1024)
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    if downloaded.bytes.is_empty() {
        return Err(malformed_payload(
            "ic_card_picture",
            "body",
            "returned empty image bytes",
        ));
    }
    Ok(downloaded.bytes)
}

/// Fetches the user's grouped favorite apps (`lx=1`).
pub async fn fetch_favorite_apps_grouped(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<InfoWorkbenchApp>, InfoWorkbenchError> {
    let query = favorite_apps_grouped_query();
    let refs: Vec<(&str, &str)> = query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let body = session
        .post_portal_form(coordinator, WORKBENCH_FAVORITE_APPS_PATH, &refs, &[])
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_common_services_list(&body)
}

/// Fetches the common services list via `/b/info/gxfw_fg/common/cyfwList`.
pub async fn fetch_common_services_list(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<InfoWorkbenchApp>, InfoWorkbenchError> {
    let body = session
        .post_portal_form(coordinator, WORKBENCH_COMMON_SERVICES_LIST_PATH, &[], &[])
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_common_services_list(&body)
}

// ---------------------------------------------------------------------------
// Strongly typed profile preference helpers
// ---------------------------------------------------------------------------

/// Strongly typed keys for `/b/info/gxfw_fg/common/setProfile/{key}/{value}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InfoProfilePreferenceKey {
    /// Default portal homepage (`p_sys_homepage`).
    Homepage,
    /// Service/activity page active tab (`p_yyhdpage_tab`).
    ServiceTab,
    /// Service/activity page sort mode (`p_yyhdpage_sort`).
    ServiceSort,
    /// Custom validated preference key.
    Custom(String),
}

impl InfoProfilePreferenceKey {
    /// Returns the wire key segment used by `setProfile`.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Homepage => "p_sys_homepage",
            Self::ServiceTab => "p_yyhdpage_tab",
            Self::ServiceSort => "p_yyhdpage_sort",
            Self::Custom(key) => key.as_str(),
        }
    }

    /// Builds the validated `/b/info/gxfw_fg/common/setProfile/{key}/{value}` path.
    pub fn path_with_value(&self, value: &str) -> Result<String, InfoWorkbenchError> {
        set_profile_preference_path(self.as_str(), value)
    }
}

/// Common values for [`InfoProfilePreferenceKey::Homepage`] (`p_sys_homepage`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InfoHomepagePreference {
    /// Personal workbench (`wdgzt`).
    MyWorkbench,
    /// Student application services (`xsyyfw`).
    StudentServices,
    /// Default / classic portal homepage (`1`).
    Default,
    /// Custom validated homepage preference value.
    Custom(String),
}

impl InfoHomepagePreference {
    /// Returns the wire value segment for `p_sys_homepage`.
    pub fn as_str(&self) -> &str {
        match self {
            Self::MyWorkbench => "wdgzt",
            Self::StudentServices => "xsyyfw",
            Self::Default => "1",
            Self::Custom(value) => value.as_str(),
        }
    }
}

/// Builds `/b/info/gxfw_fg/common/setProfile/{key}/{value}` from a typed
/// [`InfoProfilePreferenceKey`].
pub fn set_typed_profile_preference_path(
    key: &InfoProfilePreferenceKey,
    value: &str,
) -> Result<String, InfoWorkbenchError> {
    key.path_with_value(value)
}

/// Builds `/b/info/gxfw_fg/common/setProfile/p_sys_homepage/{value}` from a
/// typed [`InfoHomepagePreference`].
pub fn set_homepage_preference_path(
    homepage: &InfoHomepagePreference,
) -> Result<String, InfoWorkbenchError> {
    InfoProfilePreferenceKey::Homepage.path_with_value(homepage.as_str())
}

/// Updates a user portal preference using a strongly typed
/// [`InfoProfilePreferenceKey`].
pub async fn set_typed_profile_preference(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    key: &InfoProfilePreferenceKey,
    value: &str,
) -> Result<(), InfoWorkbenchError> {
    set_profile_preference(session, coordinator, key.as_str(), value).await
}

/// Updates the portal default homepage (`p_sys_homepage`) using a strongly
/// typed [`InfoHomepagePreference`].
pub async fn set_homepage_preference(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    homepage: &InfoHomepagePreference,
) -> Result<(), InfoWorkbenchError> {
    set_profile_preference(
        session,
        coordinator,
        InfoProfilePreferenceKey::Homepage.as_str(),
        homepage.as_str(),
    )
    .await
}

// ---------------------------------------------------------------------------
// Workbench lightweight preview endpoints (Wave 2)
// ---------------------------------------------------------------------------

/// Lightweight news preview entry returned by workbench favorite/subscribed
/// news preview endpoints (`queryFavoriteXxfbList`, `querySubscribeInfomationList/five`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchNewsPreviewItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub favorite_id: String,
    pub title: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub is_top: bool,
}

/// Time window selector for `/b/info/gxfw_fg/common/queryFavoriteEventCount/{future|past}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InfoFavoriteEventWindow {
    Future,
    Past,
}

impl InfoFavoriteEventWindow {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Future => "future",
            Self::Past => "past",
        }
    }
}

/// Lightweight event preview entry returned by
/// `/b/info/gxfw_fg/common/querySubscribeEventList/six`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoWorkbenchEventPreviewItem {
    #[serde(default)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub department: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub start_time: String,
    #[serde(default)]
    pub end_time: String,
    #[serde(default)]
    pub url: String,
}

/// Builds `/b/info/gxfw_fg/common/queryFavoriteEventCount/{future|past}`.
pub fn favorite_event_count_path(window: InfoFavoriteEventWindow) -> String {
    format!("{WORKBENCH_FAVORITE_EVENT_COUNT_PREFIX}/{}", window.as_str())
}

/// Parses `/b/info/gxfw_fg/common/queryFavoriteXxfbList`.
pub fn parse_workbench_favorite_news_preview(
    body: &str,
) -> Result<Vec<InfoWorkbenchNewsPreviewItem>, InfoWorkbenchError> {
    parse_workbench_news_preview_rows(body, "favorite_news_preview")
}

/// Parses `/b/info/gxfw_fg/common/querySubscribeInfomationList/five`.
pub fn parse_workbench_subscribed_news_preview(
    body: &str,
) -> Result<Vec<InfoWorkbenchNewsPreviewItem>, InfoWorkbenchError> {
    parse_workbench_news_preview_rows(body, "subscribed_news_preview")
}

fn parse_workbench_news_preview_rows(
    body: &str,
    ctx: &'static str,
) -> Result<Vec<InfoWorkbenchNewsPreviewItem>, InfoWorkbenchError> {
    let root = parse_json_envelope(body, ctx, MAX_WORKBENCH_RESPONSE_BYTES)?;
    if root.get("object").is_none_or(Value::is_null) {
        return Ok(Vec::new());
    }
    let rows = require_object_array(&root, ctx)?;

    let mut items = Vec::with_capacity(rows.len());
    for (index, row_value) in rows.iter().enumerate() {
        let row = row_value.as_object().ok_or_else(|| {
            malformed_payload(ctx, format!("object[{index}]"), "must be an object")
        })?;
        let id = first_optional_id_string(row, index, &["xxid", "id", "infoid"], ctx)?;
        let favorite_id = first_optional_id_string(row, index, &["scid", "favoriteId"], ctx)?;
        let title_raw = first_required_string(row, index, &["bt", "xxbt", "title"], ctx)?;
        let title = clean_plain_text(&title_raw);
        if title.is_empty() {
            return Err(malformed_payload(
                ctx,
                format!("object[{index}].bt"),
                "title must not be empty",
            ));
        }
        let channel = first_optional_string(row, index, &["lmmc", "lm", "channel"], ctx)?;
        let source =
            first_optional_string(row, index, &["fbdw", "fbdwmc", "lydw", "xxly", "source"], ctx)?;
        let published_at = first_optional_id_string(
            row,
            index,
            &["fbsjStr", "fbsj", "cjsjStr", "cjsj", "time"],
            ctx,
        )?;
        let url = first_optional_string(row, index, &["url", "xxurl", "link"], ctx)?;
        let is_top = first_optional_bool_flag(row, index, &["sfzd", "isTop", "top"], ctx)?;

        items.push(InfoWorkbenchNewsPreviewItem {
            id,
            favorite_id,
            title,
            channel,
            source,
            published_at,
            url,
            is_top,
        });
    }
    Ok(items)
}

/// Parses `/b/info/gxfw_fg/common/queryFavoriteEventCount/{future|past}` into `usize`.
pub fn parse_workbench_favorite_event_count(body: &str) -> Result<usize, InfoWorkbenchError> {
    parse_search_sum_size(body, "favorite_event_count")
}

/// Parses `/b/info/gxfw_fg/common/querySubscribeEventList/six`.
pub fn parse_workbench_subscribed_events_preview(
    body: &str,
) -> Result<Vec<InfoWorkbenchEventPreviewItem>, InfoWorkbenchError> {
    const CTX: &str = "subscribed_events_preview";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    if root.get("object").is_none_or(Value::is_null) {
        return Ok(Vec::new());
    }
    let rows = require_object_array(&root, CTX)?;

    let mut items = Vec::with_capacity(rows.len());
    for (index, row_value) in rows.iter().enumerate() {
        let row = row_value.as_object().ok_or_else(|| {
            malformed_payload(CTX, format!("object[{index}]"), "must be an object")
        })?;
        let id = first_optional_id_string(row, index, &["hdid", "id", "eventId"], CTX)?;
        let title_raw = first_required_string(row, index, &["hdbt", "bt", "title"], CTX)?;
        let title = clean_plain_text(&title_raw);
        if title.is_empty() {
            return Err(malformed_payload(
                CTX,
                format!("object[{index}].hdbt"),
                "title must not be empty",
            ));
        }
        let category =
            first_optional_string(row, index, &["hdlxmc", "hdlx", "lmmc", "category"], CTX)?;
        let department = first_optional_string(
            row,
            index,
            &["fbdwmc", "fbdw", "zbdw", "fzbmmc", "department"],
            CTX,
        )?;
        let location = first_optional_string(row, index, &["hddd", "dd", "location"], CTX)?;
        let start_time = first_optional_string(
            row,
            index,
            &["kssjStr", "hdkssj", "kssj", "startTime"],
            CTX,
        )?;
        let end_time =
            first_optional_string(row, index, &["jssjStr", "hdjssj", "jssj", "endTime"], CTX)?;
        let url = first_optional_string(row, index, &["url", "hdurl", "link"], CTX)?;

        items.push(InfoWorkbenchEventPreviewItem {
            id,
            title,
            category,
            department,
            location,
            start_time,
            end_time,
            url,
        });
    }
    Ok(items)
}

/// Fetches the workbench favorite news preview via
/// `POST /b/info/gxfw_fg/common/queryFavoriteXxfbList`.
pub async fn fetch_workbench_favorite_news_preview(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<InfoWorkbenchNewsPreviewItem>, InfoWorkbenchError> {
    let body = session
        .post_portal_form(coordinator, WORKBENCH_FAVORITE_NEWS_PREVIEW_PATH, &[], &[])
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_workbench_favorite_news_preview(&body)
}

/// Fetches the workbench subscribed news preview (5 items) via
/// `POST /b/info/gxfw_fg/common/querySubscribeInfomationList/five`.
pub async fn fetch_workbench_subscribed_news_preview(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<InfoWorkbenchNewsPreviewItem>, InfoWorkbenchError> {
    let body = session
        .post_portal_form(coordinator, WORKBENCH_SUBSCRIBED_NEWS_PREVIEW_PATH, &[], &[])
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_workbench_subscribed_news_preview(&body)
}

/// Fetches the workbench favorite event count via
/// `POST /b/info/gxfw_fg/common/queryFavoriteEventCount/{future|past}`.
pub async fn fetch_workbench_favorite_event_count(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    window: InfoFavoriteEventWindow,
) -> Result<usize, InfoWorkbenchError> {
    let path = favorite_event_count_path(window);
    let body = session
        .post_portal_form(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_workbench_favorite_event_count(&body)
}

/// Fetches the workbench subscribed events preview (6 items) via
/// `POST /b/info/gxfw_fg/common/querySubscribeEventList/six`.
pub async fn fetch_workbench_subscribed_events_preview(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<InfoWorkbenchEventPreviewItem>, InfoWorkbenchError> {
    let body = session
        .post_portal_form(
            coordinator,
            WORKBENCH_SUBSCRIBED_EVENTS_PREVIEW_PATH,
            &[],
            &[],
        )
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_workbench_subscribed_events_preview(&body)
}

// ---------------------------------------------------------------------------
// Unified search form encoding (`esParamClass`) & facet aggregation endpoints
// ---------------------------------------------------------------------------

const MAX_SEARCH_KEYWORD_LEN: usize = 256;

fn default_true() -> bool {
    true
}

fn default_page_one() -> u32 {
    1
}

/// Search scope mode for INFO unified search (`btsearch` vs `fullsearch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum InfoSearchType {
    /// Title-only search (`btsearch`).
    Title,
    /// Full-text search (`fullsearch`).
    #[default]
    FullText,
}

impl InfoSearchType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Title => "btsearch",
            Self::FullText => "fullsearch",
        }
    }
}

/// Unified search parameters encoded into `esParamClass=<JSON>` for
/// `application/x-www-form-urlencoded` INFO search and facet endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoSearchQuery {
    pub keyword: String,
    #[serde(default)]
    pub match_exact: bool,
    #[serde(default)]
    pub search_type: InfoSearchType,
    #[serde(default = "default_true")]
    pub sort_by_time: bool,
    #[serde(default)]
    pub department_name: Option<String>,
    #[serde(default)]
    pub department_code: Option<String>,
    #[serde(default = "default_page_one")]
    pub current_page: u32,
}

impl InfoSearchQuery {
    /// Creates a new unified search query with default full-text search,
    /// non-exact match, time-ordered sorting, and page 1.
    pub fn new(keyword: impl Into<String>) -> Self {
        Self {
            keyword: keyword.into(),
            match_exact: false,
            search_type: InfoSearchType::FullText,
            sort_by_time: true,
            department_name: None,
            department_code: None,
            current_page: 1,
        }
    }

    pub fn with_match_exact(mut self, match_exact: bool) -> Self {
        self.match_exact = match_exact;
        self
    }

    pub fn with_search_type(mut self, search_type: InfoSearchType) -> Self {
        self.search_type = search_type;
        self
    }

    pub fn with_sort_by_time(mut self, sort_by_time: bool) -> Self {
        self.sort_by_time = sort_by_time;
        self
    }

    pub fn with_department_name(mut self, department_name: impl Into<String>) -> Self {
        self.department_name = Some(department_name.into());
        self
    }

    pub fn with_department_code(mut self, department_code: impl Into<String>) -> Self {
        self.department_code = Some(department_code.into());
        self
    }

    pub fn with_page(mut self, current_page: u32) -> Self {
        self.current_page = current_page;
        self
    }
}

/// Validates an [`InfoSearchQuery`] and encodes its `esParamClass` JSON payload.
pub fn build_es_param_class_json(query: &InfoSearchQuery) -> Result<String, InfoWorkbenchError> {
    let keyword = query.keyword.trim();
    if keyword.is_empty() {
        return Err(invalid_input("keyword", "must not be empty"));
    }
    if keyword.len() > MAX_SEARCH_KEYWORD_LEN {
        return Err(invalid_input(
            "keyword",
            format!("must be at most {MAX_SEARCH_KEYWORD_LEN} bytes"),
        ));
    }
    if keyword.chars().any(char::is_control) {
        return Err(invalid_input("keyword", "must not contain control characters"));
    }

    let current_page = validate_page(query.current_page)?;

    let mut params = Map::new();
    params.insert("bt".to_owned(), Value::String(keyword.to_owned()));
    params.insert("tag".to_owned(), Value::String(keyword.to_owned()));
    params.insert("xxfl".to_owned(), Value::String(keyword.to_owned()));
    if query.search_type == InfoSearchType::FullText {
        params.insert("nr".to_owned(), Value::String(keyword.to_owned()));
    }

    let mut filter_params = Map::new();
    if let Some(raw_fbdw) = &query.department_name {
        let trimmed = raw_fbdw.trim();
        if !trimmed.is_empty() {
            if trimmed.chars().any(char::is_control) {
                return Err(invalid_input(
                    "department_name",
                    "must not contain control characters",
                ));
            }
            filter_params.insert("fbdw".to_owned(), Value::String(trimmed.to_owned()));
        }
    }
    if let Some(raw_dwnm) = &query.department_code {
        let trimmed = raw_dwnm.trim();
        if !trimmed.is_empty() {
            let code = validate_safe_identifier("department_code", trimmed)?;
            filter_params.insert("dwnm".to_owned(), Value::String(code));
        }
    }

    let mut order_map = Map::new();
    if query.sort_by_time {
        order_map.insert("sort".to_owned(), Value::String("time".to_owned()));
    }

    let mut payload = Map::new();
    payload.insert("params".to_owned(), Value::Object(params));
    payload.insert("filterParams".to_owned(), Value::Object(filter_params));
    payload.insert("orderMap".to_owned(), Value::Object(order_map));
    payload.insert(
        "matchExact".to_owned(),
        Value::String(if query.match_exact { "是" } else { "否" }.to_owned()),
    );
    payload.insert(
        "searchType".to_owned(),
        Value::String(query.search_type.as_str().to_owned()),
    );
    payload.insert("currentPage".to_owned(), Value::Number(current_page.into()));

    serde_json::to_string(&Value::Object(payload)).map_err(|err| InfoWorkbenchError::MalformedJson {
        message: err.to_string(),
    })
}

/// Builds the `application/x-www-form-urlencoded` form field list
/// (`[("esParamClass", "<JSON>")]`) for INFO search and facet endpoints.
pub fn build_es_param_class_form(
    query: &InfoSearchQuery,
) -> Result<Vec<(String, String)>, InfoWorkbenchError> {
    let encoded = build_es_param_class_json(query)?;
    Ok(vec![("esParamClass".to_owned(), encoded)])
}

/// Builds query parameters for `/b/info/common/bmwz_csb/getByDwhWithYyfw?dwh={dwh}`.
pub fn department_search_tabs_query(
    dwh: &str,
) -> Result<Vec<(String, String)>, InfoWorkbenchError> {
    let code = validate_safe_identifier("dwh", dwh)?;
    Ok(vec![("dwh".to_owned(), code)])
}

/// One facet aggregation bucket returned by INFO search facet endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoSearchFacetBucket {
    #[serde(default)]
    pub key: String,
    pub label: String,
    pub count: usize,
}

/// Aggregated hit counts returned by `/b/all/search/info/all/common/getSearchAllSumSize`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InfoSearchAllSumSize {
    pub total: usize,
    #[serde(default)]
    pub news: usize,
    #[serde(default)]
    pub events: usize,
    #[serde(default)]
    pub services: usize,
    #[serde(default)]
    pub personal: usize,
    #[serde(default)]
    pub breakdown: Vec<InfoSearchFacetBucket>,
}

/// Department search tab visibility configuration returned by
/// `/b/info/common/bmwz_csb/getByDwhWithYyfw?dwh={dwh}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InfoDepartmentSearchTabsConfig {
    #[serde(default)]
    pub department_code: String,
    #[serde(default)]
    pub department_name: String,
    #[serde(default)]
    pub show_news: bool,
    #[serde(default)]
    pub show_events: bool,
    #[serde(default)]
    pub show_services: bool,
    #[serde(default)]
    pub show_personal: bool,
    #[serde(default)]
    pub raw_flags: Map<String, Value>,
}

/// Parses a scalar sum-size response (`getSearchHdrcSumSize`,
/// `getSearchYyfwSumSize`, `queryFavoriteEventCount`, etc.) into `usize`.
pub fn parse_search_sum_size(
    body: &str,
    context: &'static str,
) -> Result<usize, InfoWorkbenchError> {
    let root = parse_json_envelope(body, context, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let object = root
        .get("object")
        .ok_or_else(|| malformed_payload(context, "object", "missing required field"))?;

    match object {
        Value::Number(_) | Value::String(_) => parse_usize_value(object, context, "object"),
        Value::Object(map) => {
            for key in [
                "sumSize",
                "total",
                "totalRows",
                "totalCount",
                "count",
                "size",
                "num",
            ] {
                if let Some(value) = map.get(key) {
                    return parse_usize_value(value, context, &format!("object.{key}"));
                }
            }
            Err(malformed_payload(
                context,
                "object",
                "expected integer count or object with count/sumSize field",
            ))
        }
        _ => Err(malformed_payload(
            context,
            "object",
            "must be a non-negative integer, numeric string, or count object",
        )),
    }
}

/// Parses `/b/all/search/info/all/common/getSearchAllSumSize`.
pub fn parse_search_all_sum_size(body: &str) -> Result<InfoSearchAllSumSize, InfoWorkbenchError> {
    const CTX: &str = "search_all_sum_size";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let object = root
        .get("object")
        .ok_or_else(|| malformed_payload(CTX, "object", "missing required field"))?;

    match object {
        Value::Number(_) | Value::String(_) => {
            let total = parse_usize_value(object, CTX, "object")?;
            Ok(InfoSearchAllSumSize {
                total,
                ..Default::default()
            })
        }
        Value::Object(map) => {
            let news = optional_usize_any(
                map,
                &["xnzx", "news", "xxfb", "xnzxCount", "xnzxSize"],
                CTX,
            )?
            .unwrap_or(0);
            let events = optional_usize_any(
                map,
                &["hdrc", "events", "hdrcCount", "hdrcSize"],
                CTX,
            )?
            .unwrap_or(0);
            let services = optional_usize_any(
                map,
                &["yyfw", "services", "yyfwCount", "yyfwSize"],
                CTX,
            )?
            .unwrap_or(0);
            let personal = optional_usize_any(
                map,
                &["personal", "gr", "grxx", "personalCount", "personalSize"],
                CTX,
            )?
            .unwrap_or(0);

            let explicit_total = optional_usize_any(
                map,
                &["total", "all", "sum", "sumSize", "allSize", "count"],
                CTX,
            )?;

            let mut breakdown = Vec::new();
            let mut sum_components = 0usize;
            for (k, v) in map {
                if matches!(
                    k.as_str(),
                    "total" | "all" | "sum" | "sumSize" | "allSize" | "count"
                ) {
                    continue;
                }
                if v.is_null() {
                    continue;
                }
                let count = parse_usize_value(v, CTX, &format!("object.{k}"))?;
                sum_components = sum_components.saturating_add(count);
                breakdown.push(InfoSearchFacetBucket {
                    key: k.clone(),
                    label: k.clone(),
                    count,
                });
            }

            let total = explicit_total.unwrap_or_else(|| {
                if !breakdown.is_empty() {
                    sum_components
                } else {
                    news.saturating_add(events)
                        .saturating_add(services)
                        .saturating_add(personal)
                }
            });

            Ok(InfoSearchAllSumSize {
                total,
                news,
                events,
                services,
                personal,
                breakdown,
            })
        }
        _ => Err(malformed_payload(
            CTX,
            "object",
            "must be a non-negative integer, numeric string, or summary object",
        )),
    }
}

/// Parses a facet aggregation response into [`InfoSearchFacetBucket`] items.
///
/// Supports both array-of-objects (`object: [...]` or `object.dataList: [...]`)
/// and key-to-count maps (`object: {"教务处": 12, ...}`).
pub fn parse_search_facet_buckets(
    body: &str,
    context: &'static str,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let root = parse_json_envelope(body, context, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let object = root
        .get("object")
        .ok_or_else(|| malformed_payload(context, "object", "missing required field"))?;

    match object {
        Value::Array(items) => parse_facet_bucket_slice(items, context),
        Value::Object(map) => {
            for list_key in ["dataList", "resultList", "list", "rows", "buckets"] {
                if let Some(val) = map.get(list_key) {
                    let arr = val.as_array().ok_or_else(|| {
                        malformed_payload(context, format!("object.{list_key}"), "must be an array")
                    })?;
                    return parse_facet_bucket_slice(arr, context);
                }
            }
            if map.len() > MAX_COLLECTION_ITEMS {
                return Err(malformed_payload(
                    context,
                    "object",
                    "facet map exceeds maximum item limit",
                ));
            }
            let mut buckets = Vec::with_capacity(map.len());
            for (k, v) in map {
                let count = parse_usize_value(v, context, &format!("object.{k}"))?;
                buckets.push(InfoSearchFacetBucket {
                    key: k.clone(),
                    label: k.clone(),
                    count,
                });
            }
            Ok(buckets)
        }
        _ => Err(malformed_payload(
            context,
            "object",
            "must be an array or facet aggregation object",
        )),
    }
}

fn parse_facet_bucket_slice(
    rows: &[Value],
    context: &'static str,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    if rows.len() > MAX_COLLECTION_ITEMS {
        return Err(malformed_payload(
            context,
            "object",
            "collection exceeds maximum item limit",
        ));
    }
    let mut buckets = Vec::with_capacity(rows.len());
    for (index, row_value) in rows.iter().enumerate() {
        let row = row_value.as_object().ok_or_else(|| {
            malformed_payload(context, format!("object[{index}]"), "must be an object")
        })?;
        let label = first_required_string(
            row,
            index,
            &[
                "name",
                "label",
                "mc",
                "dwmc",
                "fbdw",
                "lmmc",
                "fwlbmc",
                "hdlxmc",
                "typeName",
                "key",
                "code",
                "id",
                "dwnm",
                "type",
            ],
            context,
        )?;
        let key_opt = first_optional_id_string(
            row,
            index,
            &[
                "key",
                "code",
                "id",
                "dwnm",
                "dwh",
                "lmid",
                "type",
                "name",
                "label",
                "mc",
                "dwmc",
                "fbdw",
            ],
            context,
        )?;
        let key = if key_opt.is_empty() {
            label.clone()
        } else {
            key_opt
        };
        let count = first_required_usize(
            row,
            index,
            &[
                "count",
                "docCount",
                "doc_count",
                "num",
                "size",
                "total",
                "value",
                "sl",
                "gs",
            ],
            context,
        )?;
        buckets.push(InfoSearchFacetBucket { key, label, count });
    }
    Ok(buckets)
}

/// Parses `/b/info/common/bmwz_csb/getByDwhWithYyfw?dwh={dwh}` into
/// [`InfoDepartmentSearchTabsConfig`].
pub fn parse_department_search_tabs_config(
    body: &str,
) -> Result<InfoDepartmentSearchTabsConfig, InfoWorkbenchError> {
    const CTX: &str = "department_search_tabs";
    let root = parse_json_envelope(body, CTX, MAX_WORKBENCH_RESPONSE_BYTES)?;
    let object = root
        .get("object")
        .ok_or_else(|| malformed_payload(CTX, "object", "missing required field"))?;

    let map = match object {
        Value::Object(map) => map,
        Value::Array(items) if items.len() == 1 => items[0].as_object().ok_or_else(|| {
            malformed_payload(CTX, "object[0]", "must be a JSON object")
        })?,
        _ => {
            return Err(malformed_payload(
                CTX,
                "object",
                "must be a JSON object or single-element object array",
            ));
        }
    };

    let department_code = first_optional_id_string(map, 0, &["dwh", "dwnm", "id"], CTX)?;
    let department_name = first_optional_string(map, 0, &["dwmc", "mc", "name"], CTX)?;
    let show_news = first_optional_bool_flag(
        map,
        0,
        &["xnzx", "sfxsxnzx", "showXnzx", "hasXnzx", "xxfb", "showNews"],
        CTX,
    )?;
    let show_events = first_optional_bool_flag(
        map,
        0,
        &["hdrc", "sfxshdrc", "showHdrc", "hasHdrc", "showEvents"],
        CTX,
    )?;
    let show_services = first_optional_bool_flag(
        map,
        0,
        &["yyfw", "sfxsyyfw", "showYyfw", "hasYyfw", "showServices"],
        CTX,
    )?;
    let show_personal = first_optional_bool_flag(
        map,
        0,
        &["personal", "gr", "sfxsgr", "showPersonal", "hasPersonal"],
        CTX,
    )?;

    Ok(InfoDepartmentSearchTabsConfig {
        department_code,
        department_name,
        show_news,
        show_events,
        show_services,
        show_personal,
        raw_flags: map.clone(),
    })
}

async fn post_es_search_form(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    path: &str,
    query: &InfoSearchQuery,
) -> Result<String, InfoWorkbenchError> {
    let form = build_es_param_class_form(query)?;
    let form_refs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    session
        .post_portal_form(coordinator, path, &form_refs, &[])
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })
}

/// Fetches global search hit counts across modules via
/// `POST /b/all/search/info/all/common/getSearchAllSumSize`.
pub async fn fetch_search_all_sum_size(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<InfoSearchAllSumSize, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_ALL_SUM_SIZE_PATH, query).await?;
    parse_search_all_sum_size(&body)
}

/// Fetches news (`xnzx`) category facet buckets via
/// `POST /b/xnzx/search/info/xxfb_fg/teacher/getXnzxType`.
pub async fn fetch_search_xnzx_type_facets(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_XNZX_TYPE_PATH, query).await?;
    parse_search_facet_buckets(&body, "search_xnzx_type_facets")
}

/// Fetches news (`xnzx`) department facet buckets via
/// `POST /b/xnzx/search/info/xxfb_fg/teacher/getXnzxFbdwType`.
pub async fn fetch_search_xnzx_department_facets(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_XNZX_FBDW_TYPE_PATH, query).await?;
    parse_search_facet_buckets(&body, "search_xnzx_department_facets")
}

/// Fetches events (`hdrc`) search total hit count via
/// `POST /b/hdrc/search/info/hdrc_fg/teacher/getSearchHdrcSumSize`.
pub async fn fetch_search_hdrc_sum_size(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<usize, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_HDRC_SUM_SIZE_PATH, query).await?;
    parse_search_sum_size(&body, "search_hdrc_sum_size")
}

/// Fetches events (`hdrc`) category facet buckets via
/// `POST /b/hdrc/search/info/hdrc_fg/teacher/getHdrcSearchType`.
pub async fn fetch_search_hdrc_type_facets(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_HDRC_TYPE_PATH, query).await?;
    parse_search_facet_buckets(&body, "search_hdrc_type_facets")
}

/// Fetches events (`hdrc`) department facet buckets via
/// `POST /b/hdrc/search/info/hdrc_fg/teacher/getHdrcSearchFbdwType`.
pub async fn fetch_search_hdrc_department_facets(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_HDRC_FBDW_TYPE_PATH, query).await?;
    parse_search_facet_buckets(&body, "search_hdrc_department_facets")
}

/// Fetches services (`yyfw`) search total hit count via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/teacher/getSearchYyfwSumSize`.
pub async fn fetch_search_yyfw_sum_size(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<usize, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_YYFW_SUM_SIZE_PATH, query).await?;
    parse_search_sum_size(&body, "search_yyfw_sum_size")
}

/// Fetches services (`yyfw`) category facet buckets via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwTypeCount`.
pub async fn fetch_search_yyfw_type_facets(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let body =
        post_es_search_form(session, coordinator, SEARCH_YYFW_TYPE_COUNT_PATH, query).await?;
    parse_search_facet_buckets(&body, "search_yyfw_type_facets")
}

/// Fetches services (`yyfw`) department facet buckets via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwFbdwTypeCountData`.
pub async fn fetch_search_yyfw_department_facets(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let body =
        post_es_search_form(session, coordinator, SEARCH_YYFW_FBDW_TYPE_COUNT_PATH, query).await?;
    parse_search_facet_buckets(&body, "search_yyfw_department_facets")
}

/// Fetches personal search category facet buckets via
/// `POST /b/search/personal/getPersonalType`.
pub async fn fetch_search_personal_type_facets(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_PERSONAL_TYPE_PATH, query).await?;
    parse_search_facet_buckets(&body, "search_personal_type_facets")
}

/// Fetches personal search department facet buckets via
/// `POST /b/search/personal/getPersonalFbdw`.
pub async fn fetch_search_personal_department_facets(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoSearchQuery,
) -> Result<Vec<InfoSearchFacetBucket>, InfoWorkbenchError> {
    let body = post_es_search_form(session, coordinator, SEARCH_PERSONAL_FBDW_PATH, query).await?;
    parse_search_facet_buckets(&body, "search_personal_department_facets")
}

/// Fetches department search tab visibility configuration via
/// `POST /b/info/common/bmwz_csb/getByDwhWithYyfw?dwh={dwh}`.
pub async fn fetch_department_search_tabs_config(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    dwh: &str,
) -> Result<InfoDepartmentSearchTabsConfig, InfoWorkbenchError> {
    let query = department_search_tabs_query(dwh)?;
    let query_refs: Vec<(&str, &str)> = query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let body = session
        .post_portal_form(
            coordinator,
            SEARCH_DEPARTMENT_TABS_CONFIG_PATH,
            &[],
            &query_refs,
        )
        .await
        .map_err(|err| InfoWorkbenchError::Session {
            message: err.to_string(),
        })?;
    parse_department_search_tabs_config(&body)
}

fn first_required_string(
    map: &Map<String, Value>,
    index: usize,
    fields: &[&str],
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    for field in fields {
        if let Some(value) = map.get(*field) {
            if value.is_null() {
                continue;
            }
            return required_indexed_string(map, index, field, context);
        }
    }
    Err(malformed_payload(
        context,
        format!("object[{index}].{}", fields[0]),
        format!("missing required string field (tried {})", fields.join("/")),
    ))
}

fn first_optional_string(
    map: &Map<String, Value>,
    index: usize,
    fields: &[&str],
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    for field in fields {
        if let Some(value) = map.get(*field) {
            if value.is_null() {
                continue;
            }
            let parsed = optional_indexed_string(map, index, field, context)?;
            if !parsed.is_empty() {
                return Ok(parsed);
            }
        }
    }
    Ok(String::new())
}

fn first_optional_id_string(
    map: &Map<String, Value>,
    index: usize,
    fields: &[&str],
    context: &'static str,
) -> Result<String, InfoWorkbenchError> {
    for field in fields {
        if let Some(value) = map.get(*field) {
            if value.is_null() {
                continue;
            }
            let parsed = optional_indexed_id_string(map, index, field, context)?;
            if !parsed.is_empty() {
                return Ok(parsed);
            }
        }
    }
    Ok(String::new())
}

fn first_optional_bool_flag(
    map: &Map<String, Value>,
    index: usize,
    fields: &[&str],
    context: &'static str,
) -> Result<bool, InfoWorkbenchError> {
    for field in fields {
        if let Some(value) = map.get(*field) {
            if value.is_null() {
                continue;
            }
            return parse_optional_bool_flag(map, index, field, context);
        }
    }
    Ok(false)
}

fn first_required_usize(
    map: &Map<String, Value>,
    index: usize,
    fields: &[&str],
    context: &'static str,
) -> Result<usize, InfoWorkbenchError> {
    for field in fields {
        if let Some(value) = map.get(*field) {
            if value.is_null() {
                continue;
            }
            return parse_usize_value(value, context, &format!("object[{index}].{field}"));
        }
    }
    Err(malformed_payload(
        context,
        format!("object[{index}].{}", fields[0]),
        format!("missing required count field (tried {})", fields.join("/")),
    ))
}

fn optional_usize_any(
    map: &Map<String, Value>,
    fields: &[&str],
    context: &'static str,
) -> Result<Option<usize>, InfoWorkbenchError> {
    for field in fields {
        if let Some(value) = map.get(*field) {
            if value.is_null() {
                continue;
            }
            return parse_usize_value(value, context, &format!("object.{field}")).map(Some);
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_constants_match_gxfw_fg_routes() {
        assert_eq!(WORKBENCH_CALENDAR_PATH, "/b/info/gxfw_fg/common/xl");
        assert_eq!(
            WORKBENCH_TODO_LIST_PATH,
            "/b/info/gxfw_fg/common/todo/xtList"
        );
        assert_eq!(
            WORKBENCH_TODO_MORE_PATH,
            "/b/info/gxfw_fg/common/todo/xtList/more"
        );
        assert_eq!(
            WORKBENCH_TODO_DONE_PATH,
            "/b/info/gxfw_fg/common/todo/pageList"
        );
        assert_eq!(
            WORKBENCH_TODO_CLEAR_CACHE_PATH,
            "/b/info/gxfw_fg/common/todo/clearCache"
        );
        assert_eq!(
            WORKBENCH_DEADLINE_LIST_PATH,
            "/b/info/gxfw_fg/common/deadline/list"
        );
        assert_eq!(
            WORKBENCH_MSG_UNREAD_COUNT_PATH,
            "/b/info/gxfw_fg/common/msg/unReadCount"
        );
        assert_eq!(
            WORKBENCH_MSG_UNREAD_FIVE_PATH,
            "/b/info/gxfw_fg/common/msg/unReadlist/five"
        );
        assert_eq!(
            WORKBENCH_MSG_PAGE_LIST_PATH,
            "/b/info/gxfw_fg/common/msg/pageList"
        );
        assert_eq!(
            WORKBENCH_MSG_VIEW_PREFIX,
            "/f/info/gxfw_fg/common/msg/view"
        );
        assert_eq!(
            WORKBENCH_MSG_MARK_READ_PATH,
            "/b/info/gxfw_fg/common/msg/updateRead"
        );
        assert_eq!(WORKBENCH_FREQUENT_APPS_PATH, "/b/info/gxfw_fg/common/cyfw");
        assert_eq!(
            WORKBENCH_FAVORITE_APPS_PATH,
            "/b/info/gxfw_fg/common/queryFavoriteAppList"
        );
        assert_eq!(
            WORKBENCH_UPDATE_FAVORITE_SORT_PATH,
            "/b/info/gxfw_fg/common/updateFavoriteSort"
        );
        assert_eq!(
            WORKBENCH_FAVORITE_DEPS_PATH,
            "/b/info/gxfw_fg/common/queryFavoriteDepInfo"
        );
        assert_eq!(WORKBENCH_LAST_LOGIN_PATH, "/b/info/gxfw_fg/common/zjdlsj");
        assert_eq!(WORKBENCH_LOGIN_LOG_PATH, "/f/info/gxfw_fg/common/loginLog");
    }

    #[test]
    fn input_validators_and_builders_accept_valid_and_reject_unsafe_values() {
        assert_eq!(validate_message_id(" msg_123-abc ").unwrap(), "msg_123-abc");
        assert_eq!(
            message_view_path("msg_123").unwrap(),
            "/f/info/gxfw_fg/common/msg/view/msg_123"
        );
        assert_eq!(
            mark_message_read_params("msg_123").unwrap(),
            vec![("msgId".to_owned(), "msg_123".to_owned())]
        );

        for bad in ["", "   ", "../etc", "a/b", "a?b=1", "a#frag", "a b", "a\nb"] {
            assert!(
                matches!(
                    validate_message_id(bad),
                    Err(InfoWorkbenchError::InvalidInput {
                        field: "msg_id",
                        ..
                    })
                ),
                "expected invalid msg_id for {bad:?}"
            );
        }

        assert_eq!(
            validate_favorite_sort_scids(" sc1 , sc_2 , sc-3 ").unwrap(),
            "sc1,sc_2,sc-3"
        );
        assert_eq!(
            update_favorite_sort_params("a1,b2").unwrap(),
            vec![("scids".to_owned(), "a1,b2".to_owned())]
        );

        for bad_scids in ["", "   ", "a1,,b2", ",a1", "a1,", "a1,a1", "a1,b2&x=1", "a1,../b2"] {
            assert!(
                matches!(
                    validate_favorite_sort_scids(bad_scids),
                    Err(InfoWorkbenchError::InvalidInput { field: "scids", .. })
                ),
                "expected invalid scids for {bad_scids:?}"
            );
        }

        assert!(matches!(
            validate_page(0),
            Err(InfoWorkbenchError::InvalidInput { field: "page", .. })
        ));
        assert_eq!(
            message_page_query(false, 1).unwrap(),
            vec![
                ("status".to_owned(), "0".to_owned()),
                ("page".to_owned(), "1".to_owned()),
            ]
        );
        assert_eq!(
            message_page_query(true, 3).unwrap(),
            vec![
                ("status".to_owned(), "1".to_owned()),
                ("page".to_owned(), "3".to_owned()),
            ]
        );
        assert_eq!(
            done_todo_page_query(2).unwrap(),
            vec![
                ("status".to_owned(), "1".to_owned()),
                ("page".to_owned(), "2".to_owned()),
            ]
        );
        assert_eq!(
            favorite_apps_query(),
            vec![("lx".to_owned(), "2".to_owned())]
        );
    }

    #[test]
    fn parse_academic_calendar_state_success_and_errors() {
        let body = r#"{
            "result": "success",
            "msg": "",
            "object": {
                "xnxq": "2025-2026-1",
                "xnxqmc": "2025-2026学年秋季学期",
                "xnxqywmc": "2025-2026 Autumn Semester",
                "zcmc": "第13周",
                "xqmc": "星期日",
                "rq": "2025-12-14",
                "rqmc": "2025年12月14日",
                "jyzdyt": "2025-09-15"
            }
        }"#;
        let state = parse_academic_calendar_state(body).unwrap();
        assert_eq!(state.term_code, "2025-2026-1");
        assert_eq!(state.term_name, "2025-2026学年秋季学期");
        assert_eq!(state.term_name_en, "2025-2026 Autumn Semester");
        assert_eq!(state.week_label, "第13周");
        assert_eq!(state.weekday_label, "星期日");
        assert_eq!(state.date, "2025-12-14");
        assert_eq!(state.date_label, "2025年12月14日");
        assert_eq!(state.term_start_date, "2025-09-15");

        // Missing required xnxq must fail strictly.
        let missing = r#"{"result":"success","object":{"rq":"2025-12-14"}}"#;
        assert!(matches!(
            parse_academic_calendar_state(missing),
            Err(InfoWorkbenchError::MalformedPayload {
                context: "academic_calendar",
                ..
            })
        ));
    }

    #[test]
    fn parse_workbench_todo_groups_success_and_errors() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "id": "g1",
                    "apiappid": "APP01",
                    "yyfwid": "FW01",
                    "yyfwmc": "教学门户",
                    "fzbmmc": "教务处",
                    "dbs": 2,
                    "gxsj": "2025-12-13 10:00:00",
                    "dbList": [
                        {
                            "dbbt": "选课确认 &amp; 提交",
                            "dburl": "https://info.tsinghua.edu.cn/todo/1",
                            "cjsjStr": "2025-12-12 09:00"
                        }
                    ]
                }
            ]
        }"#;
        let groups = parse_workbench_todo_groups(body).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].app_name, "教学门户");
        assert_eq!(groups[0].count, 2);
        assert_eq!(groups[0].items.len(), 1);
        assert_eq!(groups[0].items[0].title, "选课确认 & 提交");

        // Non-array nested dbList must fail strictly.
        let bad_items = r#"{
            "result": "success",
            "object": [{"yyfwmc":"教学门户","dbs":1,"dbList":"not-an-array"}]
        }"#;
        assert!(matches!(
            parse_workbench_todo_groups(bad_items),
            Err(InfoWorkbenchError::MalformedPayload {
                context: "todo_groups",
                ..
            })
        ));

        // Envelope error must never silently become empty vec.
        let err_env = r#"{"result":"error","msg":"系统异常","object":[]}"#;
        assert!(matches!(
            parse_workbench_todo_groups(err_env),
            Err(InfoWorkbenchError::BusinessFailure { .. })
        ));
    }

    #[test]
    fn parse_workbench_done_page_success_and_errors() {
        let body = r#"{
            "result": "success",
            "object": {
                "currentPage": 1,
                "totalPages": 2,
                "totalRows": 15,
                "resultList": [
                    {
                        "dbbt": "奖学金申请审批",
                        "yburl": "https://info.tsinghua.edu.cn/done/1",
                        "cjsjStr": "2025-11-20 14:30"
                    }
                ]
            }
        }"#;
        let page = parse_workbench_done_page(body).unwrap();
        assert_eq!(page.page, 1);
        assert_eq!(page.total_pages, 2);
        assert_eq!(page.total_rows, 15);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "奖学金申请审批");
        assert_eq!(page.items[0].url, "https://info.tsinghua.edu.cn/done/1");

        // Inconsistent totalPages == 0 with non-empty items must fail.
        let inconsistent = r#"{
            "result": "success",
            "object": {
                "currentPage": 1,
                "totalPages": 0,
                "resultList": [{"dbbt": "已办事项", "yburl": "", "cjsjStr": ""}]
            }
        }"#;
        assert!(matches!(
            parse_workbench_done_page(inconsistent),
            Err(InfoWorkbenchError::MalformedPayload {
                context: "todo_done_page",
                ..
            })
        ));
    }

    #[test]
    fn parse_workbench_deadlines_strips_html_and_unescapes() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "djsbt": "期末选课退课截止",
                    "djsurl": "https://zhjw.cic.tsinghua.edu.cn/",
                    "djsnr": "<p>请在<b>12月20日</b>前完成 &amp; 确认<script>alert(1)</script></p>",
                    "ts": "7",
                    "jzrqqms": "距离截止还有",
                    "jzrqhms": "天"
                },
                {
                    "djsbt": "双层转义测试",
                    "djsurl": "",
                    "djsnr": "&lt;div&gt;第一行&lt;br/&gt;第二行 &amp;amp; 结束&lt;/div&gt;",
                    "ts": -1,
                    "jzrqqms": "已过期",
                    "jzrqhms": "天"
                }
            ]
        }"#;
        let deadlines = parse_workbench_deadlines(body).unwrap();
        assert_eq!(deadlines.len(), 2);
        assert_eq!(deadlines[0].content_text, "请在12月20日前完成 & 确认");
        assert_eq!(deadlines[0].days_remaining, 7);
        assert_eq!(deadlines[1].content_text, "第一行 第二行 & 结束");
        assert_eq!(deadlines[1].days_remaining, -1);

        let bad_ts = r#"{"result":"success","object":[{"djsbt":"A","ts":"abc"}]}"#;
        assert!(matches!(
            parse_workbench_deadlines(bad_ts),
            Err(InfoWorkbenchError::MalformedPayload {
                context: "deadlines",
                ..
            })
        ));
    }

    #[test]
    fn parse_unread_message_count_variants_and_errors() {
        assert_eq!(
            parse_unread_message_count(r#"{"result":"success","object":5}"#).unwrap(),
            5
        );
        assert_eq!(
            parse_unread_message_count(r#"{"result":"success","object":"12"}"#).unwrap(),
            12
        );
        assert_eq!(
            parse_unread_message_count(r#"{"result":"success","object":{"unReadCount":3}}"#)
                .unwrap(),
            3
        );

        assert!(matches!(
            parse_unread_message_count(r#"{"result":"success","object":-1}"#),
            Err(InfoWorkbenchError::MalformedPayload { .. })
        ));
        assert!(matches!(
            parse_unread_message_count(r#"{"result":"success","object":"nan"}"#),
            Err(InfoWorkbenchError::MalformedPayload { .. })
        ));
    }

    #[test]
    fn parse_unread_messages_five_and_message_page() {
        let five_body = r#"{
            "result": "success",
            "object": [
                {
                    "xxid": "M001",
                    "xxbt": "图书馆预约提醒",
                    "xxly": "图书馆",
                    "cjsjStr": "2025-12-13 08:30"
                }
            ]
        }"#;
        let five = parse_unread_messages_five(five_body).unwrap();
        assert_eq!(five.len(), 1);
        assert_eq!(five[0].id, "M001");
        assert!(!five[0].is_read);

        let page_body = r#"{
            "result": "success",
            "object": {
                "currentPage": 2,
                "totalPages": 4,
                "totalCount": 38,
                "resultList": [
                    {
                        "id": "M002",
                        "xxbt": "校园卡消费通知",
                        "xxly": "校园卡中心",
                        "cjsjStr": "2025-12-10 12:00"
                    }
                ]
            }
        }"#;
        let page = parse_message_page(page_body, true).unwrap();
        assert_eq!(page.page, 2);
        assert_eq!(page.total_pages, 4);
        assert_eq!(page.total_rows, 38);
        assert_eq!(page.items[0].id, "M002");
        assert!(page.items[0].is_read);
    }

    #[test]
    fn parse_message_detail_html_success_and_errors() {
        let html = r#"<!DOCTYPE html>
        <html>
        <head><title>消息详情</title></head>
        <body>
            <h1 class="msg-title">关于期末考试安排的通知</h1>
            <div class="msg-meta">来源：教务处 | 时间：2025-12-13 09:00</div>
            <div class="msg-content">
                <p>请各位同学按时参加考试。</p>
                <script>console.log("ignore")</script>
                <p>祝考试顺利！</p>
            </div>
        </body>
        </html>"#;

        let detail = parse_message_detail_html("msg_42", html).unwrap();
        assert_eq!(detail.id, "msg_42");
        assert_eq!(detail.title, "关于期末考试安排的通知");
        assert_eq!(detail.source, "教务处");
        assert_eq!(detail.created_at, "2025-12-13 09:00");
        assert_eq!(detail.content_text, "请各位同学按时参加考试。 祝考试顺利！");
        assert!(detail.content_html.contains("请各位同学按时参加考试。"));

        // Invalid msg_id rejected before parsing.
        assert!(matches!(
            parse_message_detail_html("../bad", html),
            Err(InfoWorkbenchError::InvalidInput {
                field: "msg_id",
                ..
            })
        ));

        // Login page HTML rejected as HtmlLoginPage.
        let login_html =
            r#"<html><body><form><input name="i_user"><input name="i_pass"></form></body></html>"#;
        assert!(matches!(
            parse_message_detail_html("msg_42", login_html),
            Err(InfoWorkbenchError::HtmlLoginPage)
        ));

        // Missing content element rejected as HtmlMalformed.
        let no_content = r#"<html><body><h1>只有标题</h1></body></html>"#;
        assert!(matches!(
            parse_message_detail_html("msg_42", no_content),
            Err(InfoWorkbenchError::HtmlMalformed {
                context: "message_detail",
                ..
            })
        ));
    }

    #[test]
    fn parse_workbench_apps_and_favorite_departments() {
        let apps_body = r#"{
            "result": "success",
            "object": [
                {
                    "scid": "SC100",
                    "yyfwid": "YY200",
                    "yyfwmc": "网络学堂",
                    "yyfwywmc": "Web Learning",
                    "fwlbmc": "教学服务",
                    "fzbmmc": "信息化技术中心",
                    "url": "https://learn.tsinghua.edu.cn",
                    "sbsp": "1"
                },
                {
                    "scid": "",
                    "yyfwid": "YY201",
                    "yyfwmc": "财务查询",
                    "yyfwywmc": null,
                    "fwlbmc": "财务服务",
                    "fzbmmc": "财务处",
                    "url": "https://cw.tsinghua.edu.cn",
                    "sbsp": false
                }
            ]
        }"#;
        let apps = parse_workbench_apps(apps_body).unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].favorite_id, "SC100");
        assert_eq!(apps[0].name, "网络学堂");
        assert!(apps[0].mobile_friendly);
        assert!(!apps[1].mobile_friendly);

        let deps_body = r#"{
            "result": "success",
            "object": [
                {"id": "001", "dwmc": "计算机系"},
                {"id": "002", "dwmc": "教务处"}
            ]
        }"#;
        let deps = parse_favorite_departments(deps_body).unwrap();
        assert_eq!(
            deps,
            vec![
                InfoFavoriteDepartment {
                    code: "001".to_owned(),
                    name: "计算机系".to_owned(),
                },
                InfoFavoriteDepartment {
                    code: "002".to_owned(),
                    name: "教务处".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn parse_last_login_time_and_login_log_html() {
        assert_eq!(
            parse_last_login_time(r#"{"result":"success","object":"2025-12-13 21:00:00"}"#)
                .unwrap(),
            Some("2025-12-13 21:00:00".to_owned())
        );
        assert_eq!(
            parse_last_login_time(r#"{"result":"success","object":null}"#).unwrap(),
            None
        );
        assert_eq!(
            parse_last_login_time(r#"{"result":"success","object":{"zjdlsj":"2025-12-12 08:00"}}"#)
                .unwrap(),
            Some("2025-12-12 08:00".to_owned())
        );

        let log_html = r#"<!DOCTYPE html>
        <html><body>
            <table>
                <thead><tr><th>序号</th><th>登录时间</th><th>IP地址</th><th>说明</th></tr></thead>
                <tbody>
                    <tr><td>1</td><td>2025-12-13 21:00:00</td><td>166.111.4.100</td><td>校内网</td></tr>
                    <tr><td>2</td><td>2025-12-12 18:30:00</td><td>59.66.1.2</td><td>WebVPN</td></tr>
                </tbody>
            </table>
        </body></html>"#;
        let entries = parse_login_log_html(log_html).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].login_time, "2025-12-13 21:00:00");
        assert_eq!(entries[0].ip_address, "166.111.4.100");
        assert_eq!(entries[0].location_or_note, "校内网");

        // Explicit empty table row returns empty vec.
        let empty_log = r#"<html><body><table><tbody><tr><td colspan="3">暂无数据</td></tr></tbody></table></body></html>"#;
        assert!(parse_login_log_html(empty_log).unwrap().is_empty());

        // HTML without a table must fail strictly.
        let no_table = r#"<html><body><p>服务器维护中</p></body></html>"#;
        assert!(matches!(
            parse_login_log_html(no_table),
            Err(InfoWorkbenchError::HtmlMalformed {
                context: "login_log",
                ..
            })
        ));
    }

    #[test]
    fn parse_write_result_and_common_error_envelopes() {
        assert!(parse_write_result(r#"{"result":"success","msg":""}"#).is_ok());

        assert!(matches!(
            parse_write_result(r#"{"result":"fail","msg":"保存失败"}"#),
            Err(InfoWorkbenchError::BusinessFailure { .. })
        ));
        assert!(matches!(
            parse_write_result(r#"{"result":"fail","msg":"登录已失效，请重新登录"}"#),
            Err(InfoWorkbenchError::LoginRequired)
        ));
        assert!(matches!(
            parse_write_result(r#"{"msg":"ok"}"#),
            Err(InfoWorkbenchError::MalformedPayload {
                context: "write_result",
                ..
            })
        ));
        assert!(matches!(
            parse_write_result("not json"),
            Err(InfoWorkbenchError::MalformedJson { .. })
        ));
        assert!(matches!(
            parse_write_result("<html><body><p>404</p></body></html>"),
            Err(InfoWorkbenchError::HtmlPage)
        ));
        assert!(matches!(
            parse_write_result("<html><body>清华大学WebVPN</body></html>"),
            Err(InfoWorkbenchError::HtmlLoginPage)
        ));
    }

    #[test]
    fn workbench_summary_computes_total_todo_count_and_roundtrips_json() {
        let summary = InfoWorkbenchSummary::from_parts(
            None,
            vec![
                InfoWorkbenchTodoGroup {
                    id: "1".to_owned(),
                    app_id: "A".to_owned(),
                    yyfw_id: "Y1".to_owned(),
                    app_name: "系统A".to_owned(),
                    department: "部门A".to_owned(),
                    count: 3,
                    updated_at: String::new(),
                    items: Vec::new(),
                    todo_type: "1".to_owned(),
                    module_id: "XNZX".to_owned(),
                    icon_id: "icon-a".to_owned(),
                },
                InfoWorkbenchTodoGroup {
                    id: "2".to_owned(),
                    app_id: "B".to_owned(),
                    yyfw_id: "Y2".to_owned(),
                    app_name: "系统B".to_owned(),
                    department: "部门B".to_owned(),
                    count: 4,
                    updated_at: String::new(),
                    items: Vec::new(),
                    todo_type: "2".to_owned(),
                    module_id: "HDRC".to_owned(),
                    icon_id: "icon-b".to_owned(),
                },
            ],
            Vec::new(),
            5,
            Vec::new(),
            Some("2025-12-13 21:00:00".to_owned()),
        );
        assert_eq!(summary.total_todo_count, 7);
        let serialized = serde_json::to_string(&summary).unwrap();
        let deserialized: InfoWorkbenchSummary = serde_json::from_str(&serialized).unwrap();
        assert_eq!(deserialized, summary);
    }

    #[test]
    fn builds_profile_preference_and_language_requests() {
        assert_eq!(
            set_profile_preference_path("p_sys_homepage", "1").unwrap(),
            "/b/info/gxfw_fg/common/setProfile/p_sys_homepage/1"
        );
        assert_eq!(
            set_profile_preference_path("p_yyhdpage_tab", "list").unwrap(),
            "/b/info/gxfw_fg/common/setProfile/p_yyhdpage_tab/list"
        );
        assert!(set_profile_preference_path("bad/key", "1").is_err());
        assert!(set_profile_preference_path("p_yyhdpage_sort", "").is_err());

        let lang_params = set_portal_language_params("en_US").unwrap();
        assert_eq!(
            lang_params[0],
            ("websiteShowLanguage".to_owned(), "en_US".to_owned())
        );
        assert_eq!(
            set_portal_language_params("zh").unwrap()[0],
            ("websiteShowLanguage".to_owned(), "zh_CN".to_owned())
        );
        assert_eq!(
            favorite_apps_grouped_query(),
            vec![("lx".to_owned(), "1".to_owned())]
        );
        assert!(set_portal_language_params("").is_err());
    }

    #[test]
    fn parses_common_services_list_payload() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "yyfwid": "CY-1",
                    "yyfwmc": "校园卡服务",
                    "fwdz": "/f/roam/CY-1",
                    "fzbm": "信息化技术中心"
                }
            ]
        }"#;
        let services = parse_common_services_list(body).expect("common services");
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].yyfw_id, "CY-1");
        assert_eq!(services[0].name, "校园卡服务");
    }

    #[test]
    fn wave2_endpoint_constants_match_expected_routes() {
        assert_eq!(
            WORKBENCH_FAVORITE_NEWS_PREVIEW_PATH,
            "/b/info/gxfw_fg/common/queryFavoriteXxfbList"
        );
        assert_eq!(
            WORKBENCH_SUBSCRIBED_NEWS_PREVIEW_PATH,
            "/b/info/gxfw_fg/common/querySubscribeInfomationList/five"
        );
        assert_eq!(
            favorite_event_count_path(InfoFavoriteEventWindow::Future),
            "/b/info/gxfw_fg/common/queryFavoriteEventCount/future"
        );
        assert_eq!(
            favorite_event_count_path(InfoFavoriteEventWindow::Past),
            "/b/info/gxfw_fg/common/queryFavoriteEventCount/past"
        );
        assert_eq!(
            WORKBENCH_SUBSCRIBED_EVENTS_PREVIEW_PATH,
            "/b/info/gxfw_fg/common/querySubscribeEventList/six"
        );
        assert_eq!(
            SEARCH_ALL_SUM_SIZE_PATH,
            "/b/all/search/info/all/common/getSearchAllSumSize"
        );
        assert_eq!(
            SEARCH_XNZX_TYPE_PATH,
            "/b/xnzx/search/info/xxfb_fg/teacher/getXnzxType"
        );
        assert_eq!(
            SEARCH_XNZX_FBDW_TYPE_PATH,
            "/b/xnzx/search/info/xxfb_fg/teacher/getXnzxFbdwType"
        );
        assert_eq!(
            SEARCH_HDRC_SUM_SIZE_PATH,
            "/b/hdrc/search/info/hdrc_fg/teacher/getSearchHdrcSumSize"
        );
        assert_eq!(
            SEARCH_HDRC_TYPE_PATH,
            "/b/hdrc/search/info/hdrc_fg/teacher/getHdrcSearchType"
        );
        assert_eq!(
            SEARCH_HDRC_FBDW_TYPE_PATH,
            "/b/hdrc/search/info/hdrc_fg/teacher/getHdrcSearchFbdwType"
        );
        assert_eq!(
            SEARCH_YYFW_SUM_SIZE_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getSearchYyfwSumSize"
        );
        assert_eq!(
            SEARCH_YYFW_TYPE_COUNT_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwTypeCount"
        );
        assert_eq!(
            SEARCH_YYFW_FBDW_TYPE_COUNT_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwFbdwTypeCountData"
        );
        assert_eq!(
            SEARCH_PERSONAL_TYPE_PATH,
            "/b/search/personal/getPersonalType"
        );
        assert_eq!(
            SEARCH_PERSONAL_FBDW_PATH,
            "/b/search/personal/getPersonalFbdw"
        );
        assert_eq!(
            SEARCH_DEPARTMENT_TABS_CONFIG_PATH,
            "/b/info/common/bmwz_csb/getByDwhWithYyfw"
        );
    }

    #[test]
    fn parses_deadline_extended_fields_and_supports_legacy_serde() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "djsid": "DJS_001",
                    "djsbt": "秋季学期退课截止",
                    "djsywbt": "Autumn Drop Deadline &amp; Notice",
                    "djsurl": "https://zhjw.cic.tsinghua.edu.cn/zh",
                    "djsywurl": "https://zhjw.cic.tsinghua.edu.cn/en",
                    "djsnr": "<p>请在截止前提交</p>",
                    "djsywnr": "<p>Submit <b>before</b> cutoff &amp; verify</p>",
                    "dwh": "001",
                    "days": 5,
                    "jzrqqms": "距离截止还有",
                    "jzrqhms": "天",
                    "djskstxsj": 1765000000000,
                    "djskssj": "1765100000000",
                    "djsjxzjzsj": 1765200000000,
                    "djsjzsj": 1765300000000
                }
            ]
        }"#;
        let deadlines = parse_workbench_deadlines(body).unwrap();
        assert_eq!(deadlines.len(), 1);
        let d = &deadlines[0];
        assert_eq!(d.id, "DJS_001");
        assert_eq!(d.title_en, "Autumn Drop Deadline & Notice");
        assert_eq!(d.content_en, "Submit before cutoff & verify");
        assert_eq!(d.url_en, "https://zhjw.cic.tsinghua.edu.cn/en");
        assert_eq!(d.department_code, "001");
        assert_eq!(d.start_remind_at_ms, Some(1765000000000));
        assert_eq!(d.start_at_ms, Some(1765100000000));
        assert_eq!(d.in_progress_deadline_ms, Some(1765200000000));
        assert_eq!(d.deadline_ms, Some(1765300000000));

        // Legacy serialized JSON without new fields deserializes with defaults.
        let legacy_json = r#"{
            "title": "旧版倒计时",
            "url": "",
            "content_text": "内容",
            "days_remaining": 3,
            "date_prefix": "还有",
            "date_suffix": "天"
        }"#;
        let legacy: InfoWorkbenchDeadline = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.id, "");
        assert_eq!(legacy.title_en, "");
        assert_eq!(legacy.deadline_ms, None);

        // Malformed millisecond timestamp fails strictly.
        let bad_ts = r#"{"result":"success","object":[{"djsbt":"A","days":1,"djsjzsj":"bad-ms"}]}"#;
        assert!(matches!(
            parse_workbench_deadlines(bad_ts),
            Err(InfoWorkbenchError::MalformedPayload {
                context: "deadlines",
                ..
            })
        ));
    }

    #[test]
    fn parses_todo_group_extended_fields_and_supports_legacy_serde() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "id": "g1",
                    "apiappid": "APP01",
                    "yyfwid": "FW01",
                    "yyfwmc": "校内资讯",
                    "fzbmmc": "宣传部",
                    "dbs": 3,
                    "gxsj": "2025-12-14 08:00:00",
                    "type": "1",
                    "moduleid": "XNZX",
                    "tb": "icon_xnzx",
                    "dbList": []
                },
                {
                    "id": "g2",
                    "yyfwmc": "外部系统",
                    "dbs": 1,
                    "type": 2,
                    "moduleid": "HDRC",
                    "tb": "icon_hdrc"
                }
            ]
        }"#;
        let groups = parse_workbench_todo_groups(body).unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].todo_type, "1");
        assert_eq!(groups[0].module_id, "XNZX");
        assert_eq!(groups[0].icon_id, "icon_xnzx");
        assert_eq!(groups[1].todo_type, "2");
        assert_eq!(groups[1].module_id, "HDRC");
        assert_eq!(groups[1].icon_id, "icon_hdrc");

        // Legacy JSON without todo_type/module_id/icon_id deserializes cleanly.
        let legacy_json = r#"{
            "id": "g0",
            "app_id": "",
            "yyfw_id": "",
            "app_name": "测试",
            "department": "",
            "count": 1,
            "updated_at": "",
            "items": []
        }"#;
        let legacy: InfoWorkbenchTodoGroup = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.todo_type, "");
        assert_eq!(legacy.module_id, "");
        assert_eq!(legacy.icon_id, "");
    }

    #[test]
    fn builds_strongly_typed_profile_preference_paths() {
        assert_eq!(
            set_homepage_preference_path(&InfoHomepagePreference::MyWorkbench).unwrap(),
            "/b/info/gxfw_fg/common/setProfile/p_sys_homepage/wdgzt"
        );
        assert_eq!(
            set_homepage_preference_path(&InfoHomepagePreference::StudentServices).unwrap(),
            "/b/info/gxfw_fg/common/setProfile/p_sys_homepage/xsyyfw"
        );
        assert_eq!(
            set_homepage_preference_path(&InfoHomepagePreference::Default).unwrap(),
            "/b/info/gxfw_fg/common/setProfile/p_sys_homepage/1"
        );
        assert_eq!(
            set_typed_profile_preference_path(&InfoProfilePreferenceKey::ServiceTab, "card")
                .unwrap(),
            "/b/info/gxfw_fg/common/setProfile/p_yyhdpage_tab/card"
        );
        assert_eq!(
            set_typed_profile_preference_path(&InfoProfilePreferenceKey::ServiceSort, "hot")
                .unwrap(),
            "/b/info/gxfw_fg/common/setProfile/p_yyhdpage_sort/hot"
        );
        assert_eq!(
            set_typed_profile_preference_path(
                &InfoProfilePreferenceKey::Custom("p_custom_key".to_owned()),
                "enabled",
            )
            .unwrap(),
            "/b/info/gxfw_fg/common/setProfile/p_custom_key/enabled"
        );
        assert!(set_typed_profile_preference_path(
            &InfoProfilePreferenceKey::Custom("bad/key".to_owned()),
            "1",
        )
        .is_err());
        assert!(set_homepage_preference_path(&InfoHomepagePreference::Custom("../x".to_owned()))
            .is_err());
    }

    #[test]
    fn parses_workbench_preview_endpoints() {
        let fav_news_body = r#"{
            "result": "success",
            "object": [
                {
                    "xxid": "XX100",
                    "scid": "SC100",
                    "bt": "关于2025年寒假安排的通知 &amp; 说明",
                    "lmmc": "办公通知",
                    "fbdw": "党政办",
                    "fbsjStr": "2025-12-10",
                    "url": "/f/info/xxfb_fg/xnzx/template/detail?xxid=XX100",
                    "sfzd": "1"
                }
            ]
        }"#;
        let fav_news = parse_workbench_favorite_news_preview(fav_news_body).unwrap();
        assert_eq!(fav_news.len(), 1);
        assert_eq!(fav_news[0].id, "XX100");
        assert_eq!(fav_news[0].favorite_id, "SC100");
        assert_eq!(fav_news[0].title, "关于2025年寒假安排的通知 & 说明");
        assert_eq!(fav_news[0].channel, "办公通知");
        assert_eq!(fav_news[0].source, "党政办");
        assert!(fav_news[0].is_top);

        let sub_news_body = r#"{
            "result": "success",
            "object": {
                "dataList": [
                    {
                        "id": "XX200",
                        "xxbt": "教务处选课通知",
                        "lydw": "教务处",
                        "fbsj": "2025-12-12"
                    }
                ]
            }
        }"#;
        let sub_news = parse_workbench_subscribed_news_preview(sub_news_body).unwrap();
        assert_eq!(sub_news.len(), 1);
        assert_eq!(sub_news[0].id, "XX200");
        assert_eq!(sub_news[0].title, "教务处选课通知");
        assert_eq!(sub_news[0].source, "教务处");

        assert_eq!(
            parse_workbench_favorite_event_count(r#"{"result":"success","object":4}"#).unwrap(),
            4
        );
        assert_eq!(
            parse_workbench_favorite_event_count(r#"{"result":"success","object":"9"}"#).unwrap(),
            9
        );
        assert_eq!(
            parse_workbench_favorite_event_count(r#"{"result":"success","object":{"count":7}}"#)
                .unwrap(),
            7
        );

        let sub_events_body = r#"{
            "result": "success",
            "object": [
                {
                    "hdid": "HD01",
                    "hdbt": "人工智能前沿讲座",
                    "hdlxmc": "学术讲座",
                    "fbdwmc": "计算机系",
                    "hddd": "FIT楼多功能厅",
                    "kssjStr": "2025-12-20 14:00",
                    "jssjStr": "2025-12-20 16:00",
                    "hdurl": "/f/info/hdrc_fg/detail?hdid=HD01"
                }
            ]
        }"#;
        let sub_events = parse_workbench_subscribed_events_preview(sub_events_body).unwrap();
        assert_eq!(sub_events.len(), 1);
        assert_eq!(sub_events[0].id, "HD01");
        assert_eq!(sub_events[0].title, "人工智能前沿讲座");
        assert_eq!(sub_events[0].category, "学术讲座");
        assert_eq!(sub_events[0].department, "计算机系");
        assert_eq!(sub_events[0].location, "FIT楼多功能厅");
        assert_eq!(sub_events[0].start_time, "2025-12-20 14:00");
        assert_eq!(sub_events[0].end_time, "2025-12-20 16:00");
    }

    #[test]
    fn builds_and_validates_es_param_class_search_form() {
        let query = InfoSearchQuery::new("奖学金")
            .with_match_exact(true)
            .with_search_type(InfoSearchType::Title)
            .with_sort_by_time(true)
            .with_department_name("学生处")
            .with_department_code("010")
            .with_page(2);
        let form = build_es_param_class_form(&query).unwrap();
        assert_eq!(form.len(), 1);
        assert_eq!(form[0].0, "esParamClass");

        let parsed: Value = serde_json::from_str(&form[0].1).unwrap();
        assert_eq!(parsed["params"]["bt"], "奖学金");
        assert_eq!(parsed["params"]["tag"], "奖学金");
        assert_eq!(parsed["params"]["xxfl"], "奖学金");
        assert!(parsed["params"].get("nr").is_none());
        assert_eq!(parsed["filterParams"]["fbdw"], "学生处");
        assert_eq!(parsed["filterParams"]["dwnm"], "010");
        assert_eq!(parsed["orderMap"]["sort"], "time");
        assert_eq!(parsed["matchExact"], "是");
        assert_eq!(parsed["searchType"], "btsearch");
        assert_eq!(parsed["currentPage"], 2);

        let full_query = InfoSearchQuery::new("选课").with_sort_by_time(false);
        let full_json: Value =
            serde_json::from_str(&build_es_param_class_json(&full_query).unwrap()).unwrap();
        assert_eq!(full_json["params"]["nr"], "选课");
        assert_eq!(full_json["matchExact"], "否");
        assert_eq!(full_json["searchType"], "fullsearch");
        assert_eq!(full_json["orderMap"].as_object().unwrap().len(), 0);
        assert_eq!(full_json["currentPage"], 1);

        // Validation errors.
        assert!(build_es_param_class_form(&InfoSearchQuery::new("   ")).is_err());
        assert!(build_es_param_class_form(&InfoSearchQuery::new("ok").with_page(0)).is_err());
        assert!(build_es_param_class_form(
            &InfoSearchQuery::new("ok").with_department_code("../bad")
        )
        .is_err());
    }

    #[test]
    fn parses_search_facets_sum_sizes_and_department_tabs() {
        let all_sum_body = r#"{
            "result": "success",
            "object": {
                "xnzx": 120,
                "hdrc": 15,
                "yyfw": 8,
                "personal": 3
            }
        }"#;
        let all_sum = parse_search_all_sum_size(all_sum_body).unwrap();
        assert_eq!(all_sum.news, 120);
        assert_eq!(all_sum.events, 15);
        assert_eq!(all_sum.services, 8);
        assert_eq!(all_sum.personal, 3);
        assert_eq!(all_sum.total, 146);
        assert_eq!(all_sum.breakdown.len(), 4);

        assert_eq!(
            parse_search_sum_size(
                r#"{"result":"success","object":{"sumSize":42}}"#,
                "search_hdrc_sum_size"
            )
            .unwrap(),
            42
        );

        let array_facets_body = r#"{
            "result": "success",
            "object": [
                {"code": "001", "dwmc": "教务处", "count": 25},
                {"code": "002", "dwmc": "图书馆", "docCount": "11"}
            ]
        }"#;
        let array_facets =
            parse_search_facet_buckets(array_facets_body, "search_xnzx_department_facets").unwrap();
        assert_eq!(array_facets.len(), 2);
        assert_eq!(array_facets[0].key, "001");
        assert_eq!(array_facets[0].label, "教务处");
        assert_eq!(array_facets[0].count, 25);
        assert_eq!(array_facets[1].count, 11);

        let map_facets_body = r#"{
            "result": "success",
            "object": {
                "办公通知": 18,
                "教学科研": 9
            }
        }"#;
        let map_facets =
            parse_search_facet_buckets(map_facets_body, "search_xnzx_type_facets").unwrap();
        assert_eq!(map_facets.len(), 2);
        assert!(map_facets
            .iter()
            .any(|b| b.label == "办公通知" && b.count == 18));
        assert!(map_facets
            .iter()
            .any(|b| b.label == "教学科研" && b.count == 9));

        assert_eq!(
            department_search_tabs_query("001").unwrap(),
            vec![("dwh".to_owned(), "001".to_owned())]
        );
        assert!(department_search_tabs_query("001&x=1").is_err());

        let tabs_body = r#"{
            "result": "success",
            "object": {
                "dwh": "001",
                "dwmc": "计算机系",
                "xnzx": "1",
                "hdrc": "1",
                "yyfw": "0",
                "personal": false
            }
        }"#;
        let tabs = parse_department_search_tabs_config(tabs_body).unwrap();
        assert_eq!(tabs.department_code, "001");
        assert_eq!(tabs.department_name, "计算机系");
        assert!(tabs.show_news);
        assert!(tabs.show_events);
        assert!(!tabs.show_services);
        assert!(!tabs.show_personal);
        assert_eq!(tabs.raw_flags.get("dwh").and_then(Value::as_str), Some("001"));
    }
    #[test]
    fn detects_workbench_login_required_payloads_for_retry() {
        assert!(looks_like_workbench_login_response(
            r#"{"result":"error","msg":"请先登录"}"#
        ));
        assert!(looks_like_workbench_login_response(
            r#"{"success":false,"message":"session expired, please login"}"#
        ));
        assert!(!looks_like_workbench_login_response(
            r#"{"result":"success","object":[]}"#
        ));
        assert!(!looks_like_workbench_login_response(
            r#"{"result":"error","msg":"暂无数据"}"#
        ));
    }
}
