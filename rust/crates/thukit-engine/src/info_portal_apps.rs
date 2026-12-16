//! Tsinghua INFO portal app directory (`portal_fg`), unified search,
//! and department service guide / phonebook (`xjgfwcx`) protocol definitions,
//! request builders, and strict response parsers.
//!
//! This module is intentionally transport-free and side-effect-free: callers
//! execute HTTP requests over their authenticated INFO/WebVPN session and pass
//! raw response bodies into the parsers here. Login pages, malformed payloads,
//! and server business failures are surfaced as explicit errors rather than
//! silently mapped to empty lists.

use std::collections::HashSet;

use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::info_session::InfoSessionAdapter;
use crate::session::SessionCoordinator;

// ---------------------------------------------------------------------------
// Endpoint path constants
// ---------------------------------------------------------------------------

/// Filter metadata endpoint returning app categories (`ywlb`) and responsible
/// departments (`fzbm`).
pub const PORTAL_APP_FILTERS_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/common/getYwlbAndFzbm";

/// Grouped student app directory endpoint.
pub const PORTAL_APP_ALL_STUDENT_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/getCyAppList/xsAll";

/// Filtered/paginated app list endpoint.
pub const PORTAL_APP_LIST_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/common/getAppList";

/// Suggested/recommended app list endpoint.
pub const PORTAL_APP_SUGGEST_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/getSuggestAppList";

/// Portal app keyword search endpoint.
pub const PORTAL_APP_SEARCH_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getSearchYyfw";

/// Current user's favorited/focused apps endpoint.
pub const PORTAL_APP_SELF_FAVORITES_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/teacher/querySelfFocuseAppList";

/// Personalized recommended apps endpoint.
pub const PORTAL_APP_RECOMMEND_ME_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/teacher/recommendMeApp";

/// Campus-wide hot/popular apps endpoint.
pub const PORTAL_APP_HOT_LIST_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/getHotAppList";

/// Department-scoped hot/popular apps endpoint.
pub const PORTAL_APP_DEPT_HOT_LIST_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/getBmHotAppList";

/// Current user's liked apps endpoint.
pub const PORTAL_APP_SELF_LIKED_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/teacher/querySelfLikeAppList";

/// Record a user search keyword into portal search history.
pub const PORTAL_SEARCH_HISTORY_ADD_PATH: &str =
    "/b/usersearch_fg/user_search_records/add";

/// Path prefix for adding an app favorite (`/{yyfw_id}`).
pub const PORTAL_APP_ADD_FAVORITE_PREFIX: &str = "/b/info/gxfw_fg/common/addFavorite/YYFW";

/// Path prefix for removing an app favorite (`/{yyfw_id}`).
pub const PORTAL_APP_DEL_FAVORITE_PREFIX: &str = "/b/info/gxfw_fg/common/delFavorite/YYFW";

/// Path prefix for liking an app (`/{yyfw_id}`).
pub const PORTAL_APP_ADD_LIKE_PREFIX: &str = "/b/info/gxfw_fg/common/addLike/YYFW";

/// Path prefix for unliking an app (`/{yyfw_id}`).
pub const PORTAL_APP_DEL_LIKE_PREFIX: &str = "/b/info/gxfw_fg/common/delLike/YYFW";

/// Recent/popular search suggestions and frequent apps endpoint.
pub const PORTAL_SEARCH_SUGGEST_HISTORY_PATH: &str =
    "/b/usersearch_fg/user_search_records/getSearchData";

/// Tag autocomplete suggestion endpoint.
pub const PORTAL_SEARCH_TAG_SUGGEST_PATH: &str = "/b/info/tagsuggest/search";

/// Unified search category totals endpoint.
pub const PORTAL_SEARCH_TYPE_SUM_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getTypeSumSize";

/// Unified search paginated results endpoint (news + events).
pub const PORTAL_SEARCH_UNIFIED_PATH: &str =
    "/b/all/search/info/all/common/getXnzxAndHdrcPageList";

/// Department service guide (`xjgfwcx`) left navigation tree (departments/units).
pub const DEPT_GUIDE_LEFT_PATH: &str = "/b/xjgfwcx/index/left";

/// Department service guide (`xjgfwcx`) right pane (service items for a unit).
pub const DEPT_GUIDE_RIGHT_PATH: &str = "/b/xjgfwcx/index/right";

/// Department service guide (`xjgfwcx`) phonebook pane (`right_txl`).
pub const DEPT_GUIDE_PHONEBOOK_PATH: &str = "/b/xjgfwcx/index/right_txl";

/// Department service guide (`xjgfwcx`) service item keyword search.
pub const DEPT_GUIDE_SEARCH_PATH: &str = "/b/xjgfwcx/index/query_sx";

/// Relative roaming path prefix for launching a portal app by `yyfwid`.
pub const PORTAL_APP_ROAMING_PATH_PREFIX: &str = "/f/info/portal_fg/common/roamingToApp";

/// Grouped common app directory prefix (`POST /{ywlbm}`, e.g. `xsAll`, `10`, `20`, `130`).
pub const PORTAL_APP_COMMON_LIST_PREFIX: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/getCyAppList";

/// Filtered app total count endpoint (`POST JSON`).
pub const PORTAL_APP_SIZE_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/common/getAppSize";

/// Detailed application info HTML page (`GET ?yyfwid={yyfwid}`).
pub const PORTAL_APP_DETAIL_INFO_PATH: &str = "/f/info/portal_fg/teacher/yyfwxxappinfo";

/// Portal session login check endpoint (`POST`).
pub const PORTAL_CHECK_LOGIN_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/common/checkLogin";

/// Secondary app subcategories for a business category (`POST JSON`).
pub const PORTAL_APP_SUBCATEGORIES_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/common/getEjfl";

/// Responsible departments scoped by business category (`POST JSON`).
pub const PORTAL_APP_DEPTS_BY_CATEGORY_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/getFzbmListByYwlb";

/// App menu list for a category/department (`POST JSON`).
pub const PORTAL_APP_MENU_LIST_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/getAppMenuList";

/// Default hot-app audience type (`tjlxm`) for students.
pub const PORTAL_HOT_APP_TYPE_STUDENT: &str = "11";

/// Hot-app audience type (`tjlxm`) for faculty/staff.
pub const PORTAL_HOT_APP_TYPE_STAFF: &str = "10";

/// Default preset sort order for `getAppList`.
pub const PORTAL_APP_ORDER_DEFAULT: &str = "yuzhipaixu";

/// Popularity sort order for `getAppList`.
pub const PORTAL_APP_ORDER_HOT: &str = "rmpx";

/// Alphabetical sort order for `getAppList`.
pub const PORTAL_APP_ORDER_ALPHA: &str = "szmpx";

/// Personal search paginated items (`POST`).
pub const PORTAL_PERSONAL_SEARCH_PATH: &str = "/b/search/personal/getMobilePageList";

/// Personal search matching apps (`POST`).
pub const PORTAL_PERSONAL_APPS_SEARCH_PATH: &str = "/b/search/personal/getYyfw";

/// Personal search matching favorite departments (`POST`).
pub const PORTAL_PERSONAL_FAV_DEPS_SEARCH_PATH: &str = "/b/search/personal/getFavoriteDw";

const MAX_RESPONSE_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_PAGE_SIZE: u32 = 200;
const MAX_KEYWORD_CHARS: usize = 256;
const MAX_ID_CHARS: usize = 128;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Errors produced while validating inputs or parsing INFO portal app,
/// unified search, and department guide responses.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InfoPortalAppsError {
    #[error("response body is empty")]
    EmptyBody,

    #[error("response body exceeds maximum allowed size of {max_bytes} bytes")]
    PayloadTooLarge { max_bytes: usize },

    #[error("response is an HTML login page indicating session expiration")]
    HtmlLoginPage,

    #[error("response is an unexpected HTML document instead of JSON")]
    UnexpectedHtmlPage,

    #[error("response indicates authentication is required")]
    LoginRequired,

    #[error("INFO portal returned a business failure: {message}")]
    BusinessFailure { message: String },

    #[error("response is not valid JSON: {message}")]
    InvalidJson { message: String },

    #[error("malformed {context} payload: {detail}")]
    MalformedPayload {
        context: &'static str,
        detail: String,
    },

    #[error("invalid {field}: {detail}")]
    InvalidInput {
        field: &'static str,
        detail: &'static str,
    },

    #[error("INFO portal apps session request failed: {message}")]
    Session { message: String },
}

// ---------------------------------------------------------------------------
// Typed DTOs
// ---------------------------------------------------------------------------

/// Category filter option (`ywlbm` / `ywlbmc`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalAppCategoryOption {
    pub code: String,
    pub name: String,
}

/// Responsible department filter option (`fzbmm` / `fzbmmc`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalAppDepartmentOption {
    pub code: String,
    pub name: String,
}

/// Combined category and department filter options from `getYwlbAndFzbm`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalAppFilters {
    pub categories: Vec<PortalAppCategoryOption>,
    pub departments: Vec<PortalAppDepartmentOption>,
}

/// Single application entry from INFO portal `portal_fg` endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalAppEntry {
    pub yyfw_id: String,
    pub name: String,
    pub name_en: Option<String>,
    pub category_name: Option<String>,
    pub subcategory_name: Option<String>,
    pub department_name: Option<String>,
    pub target_url: Option<String>,
    pub mobile_friendly: bool,
    pub is_favorited: bool,
    pub roaming_path: String,
    #[serde(default)]
    pub device_support: Option<String>,
    #[serde(default)]
    pub icon_id: Option<String>,
    #[serde(default)]
    pub subcategory_code: Option<String>,
    #[serde(default)]
    pub english_name: Option<String>,
}

/// Backward-compatible alias for [`PortalAppEntry`].
pub type InfoPortalApp = PortalAppEntry;

fn default_current_page() -> u32 {
    1
}

/// Filter, role, pagination, and sort options for `getAppList` and `getAppSize`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalAppListQuery {
    #[serde(default)]
    pub category_codes: Vec<String>,
    #[serde(default)]
    pub department_codes: Vec<String>,
    #[serde(default)]
    pub subcategory_codes: Vec<String>,
    #[serde(default)]
    pub role_code: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default = "default_current_page")]
    pub current_page: u32,
    #[serde(default)]
    pub page_size: Option<u32>,
    #[serde(default)]
    pub order: Option<String>,
}

impl Default for PortalAppListQuery {
    fn default() -> Self {
        Self {
            category_codes: Vec::new(),
            department_codes: Vec::new(),
            subcategory_codes: Vec::new(),
            role_code: None,
            keyword: None,
            current_page: 1,
            page_size: None,
            order: None,
        }
    }
}

/// Related attachment link inside `.xgwj` on an application detail page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalAppAttachment {
    pub title: String,
    pub url: String,
}

/// Detailed application information parsed from
/// `/f/info/portal_fg/teacher/yyfwxxappinfo?yyfwid={yyfwid}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalAppDetailInfo {
    pub yyfw_id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub department_name: Option<String>,
    pub contact_phone: Option<String>,
    pub attachments: Vec<PortalAppAttachment>,
}

/// Category group of applications returned by `getCyAppList/xsAll`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalAppCategoryGroup {
    pub category_name: String,
    pub apps: Vec<PortalAppEntry>,
}

/// Search history, popular queries, and frequent apps from `getSearchData`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalSearchSuggestions {
    pub recent_queries: Vec<String>,
    pub popular_queries: Vec<String>,
    pub frequent_apps: Vec<PortalAppEntry>,
}

/// Aggregated result totals across unified search tabs from `getTypeSumSize`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalUnifiedSearchCounts {
    pub all_total: u64,
    pub news_total: u64,
    pub events_total: u64,
    pub apps_total: u64,
    pub personal_total: u64,
}

/// One news or campus-event hit returned by `getXnzxAndHdrcPageList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalUnifiedSearchItem {
    pub id: String,
    /// Normalized item kind: `"news"`, `"event"`, or `"unknown"`.
    pub kind: String,
    pub title: String,
    pub department: Option<String>,
    pub published_at: Option<String>,
    pub summary: Option<String>,
    pub url: Option<String>,
    pub category: Option<String>,
    pub location: Option<String>,
}

/// Paginated unified search result (news + campus events) from
/// [`PORTAL_SEARCH_UNIFIED_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalUnifiedSearchPage {
    pub page: u32,
    pub page_size: u32,
    pub total_rows: u64,
    pub total_pages: u32,
    pub has_more: bool,
    pub items: Vec<PortalUnifiedSearchItem>,
}

/// Department/unit entry in the `xjgfwcx` left navigation panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentGuideUnit {
    pub code: String,
    pub name: String,
}

/// Department service guide item from `xjgfwcx/index/right` or `query_sx`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentServiceItem {
    pub id: Option<String>,
    pub title: String,
    pub department_name: Option<String>,
    pub location: Option<String>,
    pub phone: Option<String>,
    pub online_url: Option<String>,
    pub description: Option<String>,
}

/// Department office phonebook record from `xjgfwcx/index/right_txl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentPhoneEntry {
    pub department_name: Option<String>,
    pub office_name: String,
    pub phone: String,
    pub location: Option<String>,
    pub duty: Option<String>,
}

/// Result of a portal write action (favorite/unfavorite, like/unlike).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalWriteResult {
    pub success: bool,
    pub message: Option<String>,
}

// ---------------------------------------------------------------------------
// Path & request builders
// ---------------------------------------------------------------------------

/// Computes the relative roaming path for a validated `yyfw_id`.
pub fn build_roaming_path(yyfw_id: &str) -> Result<String, InfoPortalAppsError> {
    build_roaming_path_with_bz(yyfw_id, None)
}

/// Computes the relative roaming path for a validated `yyfw_id` with an optional
/// `&bz=` query parameter.
pub fn build_roaming_path_with_bz(
    yyfw_id: &str,
    bz: Option<&str>,
) -> Result<String, InfoPortalAppsError> {
    let clean = validate_identifier(yyfw_id, "yyfw_id")?;
    let mut url = reqwest::Url::parse("https://info.invalid")
        .expect("static placeholder origin is valid");
    url.set_path(PORTAL_APP_ROAMING_PATH_PREFIX);
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("yyfwid", &clean);
        if let Some(raw_bz) = bz {
            let trimmed = raw_bz.trim();
            if !trimmed.is_empty() {
                if trimmed.chars().count() > MAX_KEYWORD_CHARS {
                    return Err(InfoPortalAppsError::InvalidInput {
                        field: "bz",
                        detail: "exceeds maximum length",
                    });
                }
                if trimmed.chars().any(char::is_control) {
                    return Err(InfoPortalAppsError::InvalidInput {
                        field: "bz",
                        detail: "contains control characters",
                    });
                }
                pairs.append_pair("bz", trimmed);
            }
        }
    }
    let query = url.query().unwrap_or_default();
    Ok(format!("{PORTAL_APP_ROAMING_PATH_PREFIX}?{query}"))
}

/// Builds the path for `/b/yyfw/vyyfwxx/info/portal_fg/common/getCyAppList/{ywlbm}`.
pub fn build_common_apps_category_path(ywlbm: &str) -> Result<String, InfoPortalAppsError> {
    let clean = validate_identifier(ywlbm, "ywlbm")?;
    Ok(format!("{PORTAL_APP_COMMON_LIST_PREFIX}/{clean}"))
}

/// Builds the path for `/f/info/portal_fg/teacher/yyfwxxappinfo?yyfwid={yyfwid}`.
pub fn build_app_detail_info_path(yyfw_id: &str) -> Result<String, InfoPortalAppsError> {
    let clean = validate_identifier(yyfw_id, "yyfw_id")?;
    Ok(format!("{PORTAL_APP_DETAIL_INFO_PATH}?yyfwid={clean}"))
}

/// Builds the path for adding an app favorite.
pub fn build_add_favorite_path(yyfw_id: &str) -> Result<String, InfoPortalAppsError> {
    let clean = validate_identifier(yyfw_id, "yyfw_id")?;
    Ok(format!("{PORTAL_APP_ADD_FAVORITE_PREFIX}/{clean}"))
}

/// Builds the path for removing an app favorite.
pub fn build_del_favorite_path(yyfw_id: &str) -> Result<String, InfoPortalAppsError> {
    let clean = validate_identifier(yyfw_id, "yyfw_id")?;
    Ok(format!("{PORTAL_APP_DEL_FAVORITE_PREFIX}/{clean}"))
}

/// Builds the path for liking an app.
pub fn build_add_like_path(yyfw_id: &str) -> Result<String, InfoPortalAppsError> {
    let clean = validate_identifier(yyfw_id, "yyfw_id")?;
    Ok(format!("{PORTAL_APP_ADD_LIKE_PREFIX}/{clean}"))
}

/// Builds the path for unliking an app.
pub fn build_del_like_path(yyfw_id: &str) -> Result<String, InfoPortalAppsError> {
    let clean = validate_identifier(yyfw_id, "yyfw_id")?;
    Ok(format!("{PORTAL_APP_DEL_LIKE_PREFIX}/{clean}"))
}

/// Builds the JSON query payload for [`PORTAL_APP_LIST_PATH`] and
/// [`PORTAL_APP_SIZE_PATH`] using the live portal array contract:
/// `{"ywlbmArray":[...],"fzbmmArray":[...],"fwejflmArray":[...],"jsm":"...","currentPage":1,"order":"yuzhipaixu"}`.
///
/// Validates pagination bounds (`page >= 1`, `1..=200` for `page_size`) and
/// rejects control characters in optional filter fields.
pub fn build_app_list_query_json(
    category_code: Option<&str>,
    department_code: Option<&str>,
    keyword: Option<&str>,
    page: u32,
    page_size: u32,
) -> Result<String, InfoPortalAppsError> {
    let ywlbm = validate_optional_query_value(category_code, "category_code")?;
    let fzbmm = validate_optional_query_value(department_code, "department_code")?;
    let kw = validate_optional_query_value(keyword, "keyword")?;

    let query = PortalAppListQuery {
        category_codes: if ywlbm.is_empty() {
            Vec::new()
        } else {
            vec![ywlbm]
        },
        department_codes: if fzbmm.is_empty() {
            Vec::new()
        } else {
            vec![fzbmm]
        },
        subcategory_codes: Vec::new(),
        role_code: None,
        keyword: if kw.is_empty() { None } else { Some(kw) },
        current_page: page,
        page_size: Some(page_size),
        order: None,
    };
    build_app_list_query_json_ext(&query)
}

/// Builds the extended JSON query payload for [`PORTAL_APP_LIST_PATH`] and
/// [`PORTAL_APP_SIZE_PATH`], supporting multiple category/department/subcategory
/// codes (`ywlbmArray`, `fzbmmArray`, `fwejflmArray`), role (`jsm`), and sort
/// order (`"yuzhipaixu"` | `"rmpx"` | `"szmpx"`).
pub fn build_app_list_query_json_ext(
    query: &PortalAppListQuery,
) -> Result<String, InfoPortalAppsError> {
    if query.current_page == 0 {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "page",
            detail: "page must be at least 1",
        });
    }
    if let Some(page_size) = query.page_size
        && (page_size == 0 || page_size > MAX_PAGE_SIZE)
    {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "page_size",
            detail: "page_size must be between 1 and 200",
        });
    }

    let ywlbm_array = validate_query_code_list(&query.category_codes, "category_code")?;
    let fzbmm_array = validate_query_code_list(&query.department_codes, "department_code")?;
    let fwejflm_array = validate_query_code_list(&query.subcategory_codes, "subcategory_code")?;
    let jsm = validate_optional_query_value(query.role_code.as_deref(), "jsm")?;
    let kw = validate_optional_query_value(query.keyword.as_deref(), "keyword")?;
    let order = validate_app_list_order(query.order.as_deref())?;

    let mut map = Map::new();
    map.insert("ywlbmArray".to_owned(), json!(ywlbm_array));
    map.insert("fzbmmArray".to_owned(), json!(fzbmm_array));
    map.insert("fwejflmArray".to_owned(), json!(fwejflm_array));
    map.insert("jsm".to_owned(), Value::String(jsm));
    map.insert("currentPage".to_owned(), json!(query.current_page));
    map.insert("order".to_owned(), Value::String(order.to_owned()));
    if let Some(page_size) = query.page_size {
        map.insert("pageSize".to_owned(), json!(page_size));
    }
    if !kw.is_empty() {
        map.insert("yyfwmc".to_owned(), Value::String(kw.clone()));
        map.insert("keyword".to_owned(), Value::String(kw));
    }

    serde_json::to_string(&Value::Object(map)).map_err(|err| InfoPortalAppsError::InvalidJson {
        message: err.to_string(),
    })
}

/// Builds the JSON filter scope payload for `getEjfl`, `getFzbmListByYwlb`,
/// and filtered `getAppMenuList` requests.
pub fn build_app_filter_scope_json(
    category_codes: &[&str],
    department_codes: &[&str],
    subcategory_codes: &[&str],
    role_code: Option<&str>,
) -> Result<String, InfoPortalAppsError> {
    let ywlbm_array = validate_query_code_slice(category_codes, "category_code")?;
    let fzbmm_array = validate_query_code_slice(department_codes, "department_code")?;
    let fwejflm_array = validate_query_code_slice(subcategory_codes, "subcategory_code")?;
    let jsm = validate_optional_query_value(role_code, "jsm")?;

    let payload = json!({
        "ywlbmArray": ywlbm_array,
        "fzbmmArray": fzbmm_array,
        "fwejflmArray": fwejflm_array,
        "jsm": jsm,
    });
    serde_json::to_string(&payload).map_err(|err| InfoPortalAppsError::InvalidJson {
        message: err.to_string(),
    })
}

fn validate_query_code_list(
    values: &[String],
    field: &'static str,
) -> Result<Vec<String>, InfoPortalAppsError> {
    let mut out = Vec::with_capacity(values.len());
    for raw in values {
        let cleaned = validate_optional_query_value(Some(raw.as_str()), field)?;
        if !cleaned.is_empty() {
            out.push(cleaned);
        }
    }
    Ok(out)
}

fn validate_query_code_slice(
    values: &[&str],
    field: &'static str,
) -> Result<Vec<String>, InfoPortalAppsError> {
    let mut out = Vec::with_capacity(values.len());
    for raw in values {
        let cleaned = validate_optional_query_value(Some(raw), field)?;
        if !cleaned.is_empty() {
            out.push(cleaned);
        }
    }
    Ok(out)
}

fn validate_app_list_order(order: Option<&str>) -> Result<&'static str, InfoPortalAppsError> {
    let Some(raw) = order else {
        return Ok(PORTAL_APP_ORDER_DEFAULT);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(PORTAL_APP_ORDER_DEFAULT);
    }
    match trimmed {
        PORTAL_APP_ORDER_DEFAULT => Ok(PORTAL_APP_ORDER_DEFAULT),
        PORTAL_APP_ORDER_HOT => Ok(PORTAL_APP_ORDER_HOT),
        PORTAL_APP_ORDER_ALPHA => Ok(PORTAL_APP_ORDER_ALPHA),
        _ => Err(InfoPortalAppsError::InvalidInput {
            field: "order",
            detail: "order must be one of yuzhipaixu, rmpx, or szmpx",
        }),
    }
}

/// Builds the form/query key-value payload for [`PORTAL_APP_SEARCH_PATH`].
pub fn build_app_search_payload(
    keyword: &str,
    page: u32,
) -> Result<Vec<(String, String)>, InfoPortalAppsError> {
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "keyword must not be empty",
        });
    }
    if trimmed.chars().count() > MAX_KEYWORD_CHARS {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "keyword exceeds maximum length",
        });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "keyword contains control characters",
        });
    }
    if page == 0 {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "page",
            detail: "page must be at least 1",
        });
    }

    Ok(vec![
        ("keyword".to_owned(), trimmed.to_owned()),
        ("currentPage".to_owned(), page.to_string()),
    ])
}

/// Builds the JSON search payload for [`PORTAL_SEARCH_UNIFIED_PATH`]
/// (`/b/all/search/info/all/common/getXnzxAndHdrcPageList`).
pub fn build_unified_search_payload(
    keyword: &str,
    page: u32,
    page_size: u32,
) -> Result<String, InfoPortalAppsError> {
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "keyword must not be empty",
        });
    }
    if trimmed.chars().count() > MAX_KEYWORD_CHARS {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "keyword exceeds maximum length",
        });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "keyword contains control characters",
        });
    }
    if page == 0 {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "page",
            detail: "page must be at least 1",
        });
    }
    if page_size == 0 || page_size > MAX_PAGE_SIZE {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "page_size",
            detail: "page_size must be between 1 and 200",
        });
    }

    let payload = json!({
        "params": {
            "bt": trimmed,
            "nr": trimmed,
        },
        "keyword": trimmed,
        "pageNumber": page,
        "currentPage": page,
        "pageSize": page_size,
        "length": page_size,
    });
    serde_json::to_string(&payload).map_err(|err| InfoPortalAppsError::InvalidJson {
        message: err.to_string(),
    })
}

// ---------------------------------------------------------------------------
// Parsers
// ---------------------------------------------------------------------------

/// Parses category (`ywlb`) and department (`fzbm`) filter options from
/// [`PORTAL_APP_FILTERS_PATH`].
pub fn parse_portal_app_filters(body: &str) -> Result<PortalAppFilters, InfoPortalAppsError> {
    const CONTEXT: &str = "portal_app_filters";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let obj = root
        .as_object()
        .ok_or_else(|| malformed(CONTEXT, "expected JSON object"))?;

    let raw_categories = first_array_field(obj, &["ywlbList", "ywlb", "categories", "categoryList"]);
    let raw_departments =
        first_array_field(obj, &["fzbmList", "fzbm", "departments", "departmentList"]);

    if raw_categories.is_none() && raw_departments.is_none() {
        return Err(malformed(
            CONTEXT,
            "missing both category (ywlbList/ywlb) and department (fzbmList/fzbm) arrays",
        ));
    }

    let mut categories = Vec::new();
    let mut seen_cat = HashSet::new();
    if let Some(items) = raw_categories {
        for item in items {
            let row = item
                .as_object()
                .ok_or_else(|| malformed(CONTEXT, "category option must be a JSON object"))?;
            let Some(code) = optional_string_field(row, &["ywlbm", "code", "id"]) else {
                continue;
            };
            let Some(name) = optional_string_field(row, &["ywlbmc", "ywlbmc_xs", "name", "label"]) else {
                continue;
            };
            if seen_cat.insert(code.clone()) {
                categories.push(PortalAppCategoryOption { code, name });
            }
        }
    }

    let mut departments = Vec::new();
    let mut seen_dept = HashSet::new();
    if let Some(items) = raw_departments {
        for item in items {
            let row = item
                .as_object()
                .ok_or_else(|| malformed(CONTEXT, "department option must be a JSON object"))?;
            let Some(code) = optional_string_field(row, &["fzbmm", "code", "id"]) else {
                continue;
            };
            let Some(name) = optional_string_field(row, &["fzbmmc", "dwmc", "bmmc", "name", "label"]) else {
                continue;
            };
            if seen_dept.insert(code.clone()) {
                departments.push(PortalAppDepartmentOption { code, name });
            }
        }
    }

    Ok(PortalAppFilters {
        categories,
        departments,
    })
}

/// Parses grouped applications from [`PORTAL_APP_ALL_STUDENT_PATH`] (`getCyAppList/xsAll`).
///
/// Supports three observed shapes:
/// 1. A JSON object mapping category names to arrays of app objects.
/// 2. A JSON array of group objects containing a category label (`ywlbmc`/`name`)
///    and nested app list (`appList`/`yyfwList`/`list`/`apps`/`children`).
/// 3. A flat JSON array of app objects, which are grouped by each entry's
///    `category_name` (or `"其他"` when absent).
pub fn parse_portal_apps_grouped(
    body: &str,
) -> Result<Vec<PortalAppCategoryGroup>, InfoPortalAppsError> {
    const CONTEXT: &str = "portal_apps_grouped";
    let root = parse_info_json_payload(body, CONTEXT)?;

    match &root {
        Value::Object(map) => {
            if let Some(arr) = first_array_field(
                map,
                &[
                    "groupList",
                    "groups",
                    "dataList",
                    "resultList",
                    "resultsList",
                    "list",
                    "appList",
                ],
            ) {
                return parse_grouped_array(arr, CONTEXT);
            }

            let mut groups = Vec::new();
            for (key, value) in map {
                let category_name = clean_text(key);
                if category_name.is_empty() {
                    continue;
                }
                let arr = value.as_array().ok_or_else(|| {
                    malformed(
                        CONTEXT,
                        format!("category '{category_name}' value must be an array of apps"),
                    )
                })?;
                let mut apps = Vec::with_capacity(arr.len());
                for item in arr {
                    let mut entry = parse_app_entry(item, CONTEXT)?;
                    if entry.category_name.is_none() {
                        entry.category_name = Some(category_name.clone());
                    }
                    apps.push(entry);
                }
                groups.push(PortalAppCategoryGroup {
                    category_name,
                    apps,
                });
            }
            if groups.is_empty() && !map.is_empty() {
                return Err(malformed(CONTEXT, "object contained no valid app groups"));
            }
            Ok(groups)
        }
        Value::Array(arr) => parse_grouped_array(arr, CONTEXT),
        _ => Err(malformed(CONTEXT, "expected JSON object or array")),
    }
}

/// Parses a flat list of applications from [`PORTAL_APP_LIST_PATH`],
/// [`PORTAL_APP_SUGGEST_PATH`], or [`PORTAL_APP_SEARCH_PATH`].
pub fn parse_portal_apps_list(body: &str) -> Result<Vec<PortalAppEntry>, InfoPortalAppsError> {
    const CONTEXT: &str = "portal_apps_list";
    let root = match parse_info_json_payload(body, CONTEXT) {
        Ok(val) => val,
        Err(InfoPortalAppsError::MalformedPayload { detail, .. })
            if detail == "envelope object field is null" =>
        {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    const LIST_KEYS: &[&str] = &[
        "dataList",
        "resultList",
        "resultsList",
        "appList",
        "yyfwList",
        "list",
        "rows",
        "records",
        "data",
        "items",
        "hits",
        "apps",
        "yyfw",
    ];
    // Personal search (`/b/search/personal/getYyfw`) wraps results in
    // `{"yyfwlist": {"length": "0", "list": [{"item": [...]}]}}`.
    let nested_owned: Option<Vec<Value>> = root.as_object().and_then(|map| {
        let container = map
            .get("yyfwlist")
            .or_else(|| map.get("yyfwList"))
            .and_then(Value::as_object)?;
        let list = LIST_KEYS
            .iter()
            .find_map(|k| container.get(*k).and_then(Value::as_array));
        match list {
            Some(groups) => {
                let mut flattened = Vec::new();
                for entry in groups {
                    if let Some(items) = entry.as_object().and_then(|g| g.get("item")).and_then(Value::as_array) {
                        flattened.extend(items.iter().cloned());
                    } else if entry.is_object() {
                        flattened.push(entry.clone());
                    }
                }
                Some(flattened)
            }
            None => Some(Vec::new()),
        }
    });
    let arr_ref: &[Value] = if let Some(ref owned) = nested_owned {
        owned.as_slice()
    } else {
        match extract_array_from_value(&root, CONTEXT, LIST_KEYS) {
        Ok(arr) => arr.as_slice(),
        Err(err) => {
            if let Some(map) = root.as_object() {
                let is_empty_page = map.is_empty()
                    || LIST_KEYS
                        .iter()
                        .any(|k| map.get(*k).is_some_and(Value::is_null))
                    || ["total", "totalCount", "count", "totalElements"]
                        .iter()
                        .any(|k| map.get(*k).and_then(Value::as_u64) == Some(0));
                if is_empty_page {
                    return Ok(Vec::new());
                }
            }
            return Err(err);
        }
        }
    };

    let mut apps = Vec::with_capacity(arr_ref.len());
    for item in arr_ref {
        if let Some(obj) = item.as_object() {
            if let Some(inner) = obj.get("item") {
                if let Some(children) = inner.as_array() {
                    for child in children {
                        if let Ok(entry) = parse_app_entry(child, CONTEXT) {
                            apps.push(entry);
                        }
                    }
                    continue;
                } else if inner.is_object() {
                    apps.push(parse_app_entry(inner, CONTEXT)?);
                    continue;
                }
            }
            let nested = ["children", "appList", "yyfwList", "list", "apps"]
                .iter()
                .find_map(|k| obj.get(*k).and_then(Value::as_array));
            if let Some(children) = nested {
                for child in children {
                    if let Ok(entry) = parse_app_entry(child, CONTEXT) {
                        apps.push(entry);
                    }
                }
                continue;
            }
        }
        apps.push(parse_app_entry(item, CONTEXT)?);
    }
    Ok(apps)
}

/// Parses the authenticated user's favorited app IDs from
/// [`PORTAL_APP_SELF_FAVORITES_PATH`].
pub fn parse_self_favorite_app_ids(body: &str) -> Result<Vec<String>, InfoPortalAppsError> {
    const CONTEXT: &str = "self_favorite_app_ids";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let arr = extract_array_from_value(&root, CONTEXT, &[
        "dataList",
        "resultList",
        "resultsList",
        "appList",
        "yyfwList",
        "list",
        "rows",
        "data",
    ])?;

    let mut ids = Vec::with_capacity(arr.len());
    let mut seen = HashSet::new();
    for item in arr {
        let id = match item {
            Value::String(raw) => {
                let cleaned = clean_text(raw);
                if cleaned.is_empty() {
                    return Err(malformed(CONTEXT, "empty favorite app id"));
                }
                cleaned
            }
            Value::Number(num) => num.to_string(),
            Value::Object(map) => {
                required_string_field(map, &["yyfwid", "yyfwId", "appId", "id"], CONTEXT, "yyfwid")?
            }
            _ => {
                return Err(malformed(
                    CONTEXT,
                    "favorite app entry must be an ID string or app object",
                ));
            }
        };
        if seen.insert(id.clone()) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Parses recent queries, popular queries, and frequent apps from
/// [`PORTAL_SEARCH_SUGGEST_HISTORY_PATH`].
pub fn parse_search_suggestions(
    body: &str,
) -> Result<PortalSearchSuggestions, InfoPortalAppsError> {
    const CONTEXT: &str = "search_suggestions";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let obj = root
        .as_object()
        .ok_or_else(|| malformed(CONTEXT, "expected JSON object"))?;

    let recent_field = first_value_field(
        obj,
        &[
            "recentQueries",
            "recentList",
            "historyList",
            "userSearchList",
            "mySearchList",
            "searchHistory",
            "lsss",
            "records",
        ],
    );
    let popular_field = first_value_field(
        obj,
        &[
            "popularQueries",
            "hotList",
            "popularList",
            "hotSearchList",
            "hotWords",
            "rmss",
        ],
    );
    let apps_field = first_value_field(
        obj,
        &[
            "frequentApps",
            "appList",
            "cyAppList",
            "yyfwList",
            "tjAppList",
            "apps",
        ],
    );

    if recent_field.is_none() && popular_field.is_none() && apps_field.is_none() {
        return Err(malformed(
            CONTEXT,
            "missing recognizable suggestion lists (recent/hot/app lists)",
        ));
    }

    let recent_queries = match recent_field {
        Some(value) => parse_query_string_list(value, CONTEXT)?,
        None => Vec::new(),
    };
    let popular_queries = match popular_field {
        Some(value) => parse_query_string_list(value, CONTEXT)?,
        None => Vec::new(),
    };
    let frequent_apps = match apps_field {
        Some(Value::Null) | None => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| parse_app_entry(item, CONTEXT))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => {
            return Err(malformed(
                CONTEXT,
                "frequent apps field must be a JSON array",
            ));
        }
    };

    Ok(PortalSearchSuggestions {
        recent_queries,
        popular_queries,
        frequent_apps,
    })
}

/// Parses tag autocomplete suggestions from [`PORTAL_SEARCH_TAG_SUGGEST_PATH`].
pub fn parse_tag_suggestions(body: &str) -> Result<Vec<String>, InfoPortalAppsError> {
    const CONTEXT: &str = "tag_suggestions";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let arr = extract_array_from_value(&root, CONTEXT, &[
        "suggestions",
        "tags",
        "tagList",
        "dataList",
        "resultList",
        "resultsList",
        "list",
        "data",
    ])?;

    let mut tags = Vec::with_capacity(arr.len());
    let mut seen = HashSet::new();
    for item in arr {
        let tag = extract_query_string(item, CONTEXT)?;
        if seen.insert(tag.clone()) {
            tags.push(tag);
        }
    }
    Ok(tags)
}

/// Parses unified search tab counts from [`PORTAL_SEARCH_TYPE_SUM_PATH`].
pub fn parse_unified_search_counts(
    body: &str,
) -> Result<PortalUnifiedSearchCounts, InfoPortalAppsError> {
    const CONTEXT: &str = "unified_search_counts";
    let root = parse_info_json_payload(body, CONTEXT)?;

    match &root {
        Value::Object(map) => {
            if let Some(arr) = first_array_field(map, &["list", "dataList", "resultList", "counts"])
            {
                return parse_counts_array(arr, CONTEXT);
            }

            let all_opt = optional_u64_field(map, &["allTotal", "all", "total", "allCount", "qb"]);
            let news_opt = optional_u64_field(
                map,
                &["newsTotal", "news", "xnzx", "xnzxTotal", "xnzxCount", "info"],
            );
            let events_opt = optional_u64_field(
                map,
                &[
                    "eventsTotal",
                    "events",
                    "hdrc",
                    "hdrcTotal",
                    "hdrcCount",
                    "activity",
                ],
            );
            let apps_opt = optional_u64_field(
                map,
                &["appsTotal", "apps", "yyfw", "yyfwTotal", "yyfwCount", "app"],
            );
            let personal_opt = optional_u64_field(
                map,
                &[
                    "personalTotal",
                    "personal",
                    "grxx",
                    "grxxTotal",
                    "wd",
                    "my",
                    "self",
                ],
            );

            if all_opt.is_none()
                && news_opt.is_none()
                && events_opt.is_none()
                && apps_opt.is_none()
                && personal_opt.is_none()
            {
                return Err(malformed(
                    CONTEXT,
                    "object contains no recognized unified search count fields",
                ));
            }

            let news_total = news_opt.unwrap_or(0);
            let events_total = events_opt.unwrap_or(0);
            let apps_total = apps_opt.unwrap_or(0);
            let personal_total = personal_opt.unwrap_or(0);
            let all_total = all_opt.unwrap_or_else(|| {
                news_total
                    .saturating_add(events_total)
                    .saturating_add(apps_total)
                    .saturating_add(personal_total)
            });

            Ok(PortalUnifiedSearchCounts {
                all_total,
                news_total,
                events_total,
                apps_total,
                personal_total,
            })
        }
        Value::Array(arr) => parse_counts_array(arr, CONTEXT),
        _ => Err(malformed(CONTEXT, "expected JSON object or array")),
    }
}

/// Parses unified news + campus-event search results from
/// [`PORTAL_SEARCH_UNIFIED_PATH`] (`/b/all/search/info/all/common/getXnzxAndHdrcPageList`).
pub fn parse_unified_search_page(
    body: &str,
) -> Result<PortalUnifiedSearchPage, InfoPortalAppsError> {
    const CONTEXT: &str = "unified_search_page";
    let root = parse_info_json_payload(body, CONTEXT)?;

    let (arr, page, page_size, total_rows, total_pages_opt) = match &root {
        Value::Array(items) => {
            let count = items.len() as u64;
            (items.as_slice(), 1u32, items.len().max(1) as u32, count, None)
        }
        Value::Object(map) => {
            let items = first_array_field(
                map,
                &[
                    "resultList",
                    "resultsList",
                    "dataList",
                    "list",
                    "rows",
                    "records",
                    "hits",
                    "data",
                ],
            )
            .ok_or_else(|| {
                malformed(CONTEXT, "missing unified search results list")
            })?;

            let page = optional_u64_field(map, &["currentPage", "pageNumber", "page", "pageNum"])
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&v| v > 0)
                .unwrap_or(1);
            let page_size = optional_u64_field(map, &["pageSize", "length", "size", "limit"])
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&v| v > 0)
                .unwrap_or_else(|| items.len().max(1) as u32);
            let total_rows = optional_u64_field(
                map,
                &[
                    "totalCount",
                    "totalRows",
                    "total",
                    "recordsTotal",
                    "rowCount",
                    "count",
                ],
            )
            .unwrap_or(items.len() as u64);
            let total_pages_opt =
                optional_u64_field(map, &["totalPages", "pageCount", "pages"])
                    .and_then(|v| u32::try_from(v).ok());

            (items.as_slice(), page, page_size, total_rows, total_pages_opt)
        }
        _ => return Err(malformed(CONTEXT, "expected JSON object or array")),
    };

    let mut items = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(CONTEXT, "unified search hit must be a JSON object"))?;
        let id = required_string_field(
            obj,
            &["id", "xxid", "hdrc_id", "hdrcId", "hdid", "infoId"],
            CONTEXT,
            "id",
        )?;
        let title = required_string_field(
            obj,
            &["title", "bt", "hdbt", "xxbt", "name"],
            CONTEXT,
            "title",
        )?;
        let kind = classify_unified_search_kind(obj);
        let department = optional_string_field(
            obj,
            &[
                "department",
                "fbdw",
                "fbdwmc",
                "zbdw",
                "dwmc",
                "lydw",
                "bmmc",
            ],
        );
        let published_at = optional_string_field(
            obj,
            &[
                "published_at",
                "fbsj",
                "hdrq",
                "hdsj",
                "kssj",
                "createTime",
                "publishTime",
                "time",
                "date",
            ],
        );
        let summary = optional_string_field(
            obj,
            &["summary", "zy", "jj", "nr", "hdjj", "content", "highlight"],
        );
        let url = optional_string_field(obj, &["url", "link", "href", "detailUrl", "xxlj"]);
        let category =
            optional_string_field(obj, &["category", "lmmc", "hdlxmc", "hdlx", "lm", "fl"]);
        let location = optional_string_field(obj, &["location", "hddd", "dd", "address"]);

        items.push(PortalUnifiedSearchItem {
            id,
            kind,
            title,
            department,
            published_at,
            summary,
            url,
            category,
            location,
        });
    }

    let total_pages = total_pages_opt.unwrap_or_else(|| {
        if total_rows == 0 {
            0
        } else {
            let ps = u64::from(page_size.max(1));
            total_rows.div_ceil(ps).min(u64::from(u32::MAX)) as u32
        }
    });
    let has_more = if total_pages > 0 {
        page < total_pages
    } else {
        (u64::from(page) * u64::from(page_size)) < total_rows
    };

    Ok(PortalUnifiedSearchPage {
        page,
        page_size,
        total_rows,
        total_pages,
        has_more,
        items,
    })
}

fn classify_unified_search_kind(obj: &Map<String, Value>) -> String {
    if let Some(raw) =
        optional_string_field(obj, &["mkid", "type", "dataType", "xxlx", "lx", "sourceType"])
    {
        let lower = raw.trim().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "xxfb" | "xnzx" | "news" | "info" | "notice" | "1"
        ) || raw.contains("新闻")
            || raw.contains("通知")
            || raw.contains("资讯")
        {
            return "news".to_owned();
        }
        if matches!(lower.as_str(), "hdrc" | "event" | "events" | "activity" | "2")
            || raw.contains("活动")
            || raw.contains("讲座")
        {
            return "event".to_owned();
        }
    }
    if obj.contains_key("hdrc_id")
        || obj.contains_key("hdrcId")
        || obj.contains_key("hdrq")
        || obj.contains_key("hddd")
        || obj.contains_key("hdlxmc")
    {
        return "event".to_owned();
    }
    if obj.contains_key("xxid") || obj.contains_key("lmid") || obj.contains_key("lmmc") {
        return "news".to_owned();
    }
    "unknown".to_owned()
}

/// Parses department units from [`DEPT_GUIDE_LEFT_PATH`].
///
/// Supports both JSON responses and HTML navigation fragments.
pub fn parse_department_guide_units(
    body: &str,
) -> Result<Vec<DepartmentGuideUnit>, InfoPortalAppsError> {
    const CONTEXT: &str = "department_guide_units";
    check_body_limits(body)?;
    if looks_like_html_login_page(body) {
        return Err(InfoPortalAppsError::HtmlLoginPage);
    }

    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let root = parse_info_json_payload(body, CONTEXT)?;
        let arr = extract_array_from_value(&root, CONTEXT, &[
            "units",
            "deptList",
            "dwList",
            "dataList",
            "resultList",
            "resultsList",
            "list",
            "rows",
            "data",
        ])?;
        let mut units = Vec::with_capacity(arr.len());
        let mut seen = HashSet::new();
        for item in arr {
            let row = item
                .as_object()
                .ok_or_else(|| malformed(CONTEXT, "department unit must be a JSON object"))?;
            let code =
                required_string_field(row, &["dwbh", "id", "code", "deptId"], CONTEXT, "dwbh")?;
            let name =
                required_string_field(row, &["dwmc", "name", "title", "bmmc"], CONTEXT, "dwmc")?;
            if seen.insert(code.clone()) {
                units.push(DepartmentGuideUnit { code, name });
            }
        }
        return Ok(units);
    }

    if looks_like_html(trimmed) {
        return parse_department_guide_units_html(trimmed, CONTEXT);
    }

    Err(malformed(
        CONTEXT,
        "response is neither valid JSON nor HTML",
    ))
}

/// Parses department service items from [`DEPT_GUIDE_RIGHT_PATH`] or
/// [`DEPT_GUIDE_SEARCH_PATH`].
///
/// Supports both JSON responses and HTML tables/lists.
pub fn parse_department_service_items(
    body: &str,
) -> Result<Vec<DepartmentServiceItem>, InfoPortalAppsError> {
    const CONTEXT: &str = "department_service_items";
    check_body_limits(body)?;
    if looks_like_html_login_page(body) {
        return Err(InfoPortalAppsError::HtmlLoginPage);
    }

    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let root = parse_info_json_payload(body, CONTEXT)?;
        let arr = extract_array_from_value(&root, CONTEXT, &[
            "items",
            "sxList",
            "serviceList",
            "dataList",
            "resultList",
            "resultsList",
            "list",
            "rows",
            "records",
            "data",
        ])?;
        let mut items = Vec::with_capacity(arr.len());
        for item in arr {
            let row = item
                .as_object()
                .ok_or_else(|| malformed(CONTEXT, "service item must be a JSON object"))?;
            let title = required_string_field(
                row,
                &["title", "sxmc", "fwmc", "name", "bt"],
                CONTEXT,
                "title",
            )?;
            let id = optional_string_field(row, &["id", "sxid", "sxbh", "bh", "code"]);
            let department_name =
                optional_string_field(row, &["department_name", "dwmc", "bmmc", "departmentName"]);
            let location =
                optional_string_field(row, &["location", "bldd", "bgdd", "dd", "address"]);
            let phone = optional_string_field(row, &["phone", "lxdh", "dh", "tel", "telephone"]);
            let online_url =
                optional_string_field(row, &["online_url", "wsbl", "wsbldz", "url", "href"]);
            let description = optional_string_field(
                row,
                &["description", "blsm", "sxsm", "fwsm", "ms", "bz", "content"],
            );
            items.push(DepartmentServiceItem {
                id,
                title,
                department_name,
                location,
                phone,
                online_url,
                description,
            });
        }
        return Ok(items);
    }

    if looks_like_html(trimmed) {
        return parse_department_service_items_html(trimmed, CONTEXT);
    }

    Err(malformed(
        CONTEXT,
        "response is neither valid JSON nor HTML",
    ))
}

/// Parses department office phonebook entries from [`DEPT_GUIDE_PHONEBOOK_PATH`].
///
/// Supports both JSON responses and HTML tables.
pub fn parse_department_phonebook(
    body: &str,
) -> Result<Vec<DepartmentPhoneEntry>, InfoPortalAppsError> {
    const CONTEXT: &str = "department_phonebook";
    check_body_limits(body)?;
    if looks_like_html_login_page(body) {
        return Err(InfoPortalAppsError::HtmlLoginPage);
    }

    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let root = parse_info_json_payload(body, CONTEXT)?;
        let arr = extract_array_from_value(&root, CONTEXT, &[
            "entries",
            "phoneList",
            "txlList",
            "dataList",
            "resultList",
            "resultsList",
            "list",
            "rows",
            "records",
            "data",
        ])?;
        let mut entries = Vec::with_capacity(arr.len());
        for item in arr {
            let row = item
                .as_object()
                .ok_or_else(|| malformed(CONTEXT, "phonebook entry must be a JSON object"))?;
            let office_name = required_string_field(
                row,
                &["office_name", "ksmc", "ks", "office", "gwm", "name", "title"],
                CONTEXT,
                "office_name",
            )?;
            let phone = required_string_field(
                row,
                &["phone", "lxdh", "dh", "tel", "telephone"],
                CONTEXT,
                "phone",
            )?;
            let department_name =
                optional_string_field(row, &["department_name", "dwmc", "bmmc", "departmentName"]);
            let location =
                optional_string_field(row, &["location", "bgdd", "dd", "room", "address"]);
            let duty = optional_string_field(row, &["duty", "zz", "ywfw", "gwzz", "bz", "remark"]);
            entries.push(DepartmentPhoneEntry {
                department_name,
                office_name,
                phone,
                location,
                duty,
            });
        }
        return Ok(entries);
    }

    if looks_like_html(trimmed) {
        return parse_department_phonebook_html(trimmed, CONTEXT);
    }

    Err(malformed(
        CONTEXT,
        "response is neither valid JSON nor HTML",
    ))
}

/// Parses the JSON status envelope returned by favorite/like write endpoints.
pub fn parse_portal_write_result(body: &str) -> Result<PortalWriteResult, InfoPortalAppsError> {
    const CONTEXT: &str = "portal_write_result";
    check_body_limits(body)?;
    if looks_like_html_login_page(body) {
        return Err(InfoPortalAppsError::HtmlLoginPage);
    }
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if looks_like_html(trimmed) {
        return Err(InfoPortalAppsError::UnexpectedHtmlPage);
    }

    let value: Value =
        serde_json::from_str(trimmed).map_err(|err| InfoPortalAppsError::InvalidJson {
            message: err.to_string(),
        })?;
    let root = value
        .as_object()
        .ok_or_else(|| malformed(CONTEXT, "expected JSON object"))?;

    let message = optional_string_field(root, &["msg", "message", "errMsg", "error"]);

    if let Some(msg) = message.as_deref()
        && is_login_message(msg)
    {
        return Err(InfoPortalAppsError::LoginRequired);
    }

    if let Some(result_val) = root.get("result") {
        if let Some(result_str) = result_val.as_str() {
            let lower = result_str.trim().to_ascii_lowercase();
            if matches!(lower.as_str(), "nologin" | "login" | "unauthorized") {
                return Err(InfoPortalAppsError::LoginRequired);
            }
            if matches!(lower.as_str(), "success" | "ok" | "true" | "1") {
                return Ok(PortalWriteResult {
                    success: true,
                    message,
                });
            }
            if matches!(lower.as_str(), "error" | "fail" | "failed" | "false" | "0") {
                return Ok(PortalWriteResult {
                    success: false,
                    message,
                });
            }
            return Err(malformed(
                CONTEXT,
                format!("unrecognized result status '{result_str}'"),
            ));
        } else if let Some(b) = result_val.as_bool() {
            return Ok(PortalWriteResult {
                success: b,
                message,
            });
        } else {
            return Err(malformed(CONTEXT, "result field must be a string or bool"));
        }
    }

    if let Some(success_val) = root.get("success") {
        let b = success_val
            .as_bool()
            .ok_or_else(|| malformed(CONTEXT, "success field must be a boolean"))?;
        return Ok(PortalWriteResult {
            success: b,
            message,
        });
    }

    if let Some(code_val) = root.get("code") {
        if let Some(code) = code_val.as_i64() {
            if matches!(code, 401 | 403) {
                return Err(InfoPortalAppsError::LoginRequired);
            }
            return Ok(PortalWriteResult {
                success: code == 0 || code == 200,
                message,
            });
        }
        if let Some(code_str) = code_val.as_str() {
            let lower = code_str.trim().to_ascii_lowercase();
            if matches!(lower.as_str(), "401" | "403") {
                return Err(InfoPortalAppsError::LoginRequired);
            }
            return Ok(PortalWriteResult {
                success: matches!(lower.as_str(), "0" | "200" | "ok" | "success"),
                message,
            });
        }
    }

    Err(malformed(
        CONTEXT,
        "missing result, success, or code status field",
    ))
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn malformed(context: &'static str, detail: impl Into<String>) -> InfoPortalAppsError {
    InfoPortalAppsError::MalformedPayload {
        context,
        detail: detail.into(),
    }
}

fn check_body_limits(body: &str) -> Result<(), InfoPortalAppsError> {
    if body.trim().is_empty() {
        return Err(InfoPortalAppsError::EmptyBody);
    }
    if body.len() > MAX_RESPONSE_BODY_BYTES {
        return Err(InfoPortalAppsError::PayloadTooLarge {
            max_bytes: MAX_RESPONSE_BODY_BYTES,
        });
    }
    Ok(())
}

fn looks_like_html(trimmed: &str) -> bool {
    let lower = trimmed
        .chars()
        .take(256)
        .collect::<String>()
        .to_ascii_lowercase();
    lower.starts_with("<!doctype html")
        || lower.starts_with("<html")
        || lower.starts_with("<head")
        || lower.starts_with("<body")
        || lower.starts_with("<div")
        || lower.starts_with("<ul")
        || lower.starts_with("<table")
        || lower.starts_with("<tr")
        || lower.starts_with("<li")
        || lower.starts_with("<form")
        || lower.starts_with("<script")
}

fn looks_like_html_login_page(body: &str) -> bool {
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if !trimmed.contains('<') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("id.tsinghua.edu.cn")
        || lower.contains("do/off/ui/auth/login")
        || lower.contains("j_spring_security_check")
        || lower.contains("统一身份认证")
        || (lower.contains("<form") && lower.contains("i_user") && lower.contains("i_pass"))
}

fn is_login_message(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("未登录")
        || lower.contains("请先登录")
        || lower.contains("请登录")
        || lower.contains("登录超时")
        || lower.contains("会话超时")
        || lower.contains("session")
        || lower.contains("login required")
        || lower.contains("not logged in")
        || lower.contains("nologin")
}

fn parse_info_json_payload(body: &str, context: &'static str) -> Result<Value, InfoPortalAppsError> {
    check_body_limits(body)?;
    if looks_like_html_login_page(body) {
        return Err(InfoPortalAppsError::HtmlLoginPage);
    }
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if looks_like_html(trimmed) {
        return Err(InfoPortalAppsError::UnexpectedHtmlPage);
    }

    let value: Value =
        serde_json::from_str(trimmed).map_err(|err| InfoPortalAppsError::InvalidJson {
            message: err.to_string(),
        })?;

    if let Some(root) = value.as_object() {
        let message = optional_string_field(root, &["msg", "message", "errMsg", "error"]);

        if let Some(result_val) = root.get("result") {
            match result_val {
                Value::String(status) => {
                    let lower = status.trim().to_ascii_lowercase();
                    if matches!(lower.as_str(), "nologin" | "login" | "unauthorized") {
                        return Err(InfoPortalAppsError::LoginRequired);
                    }
                    if matches!(lower.as_str(), "error" | "fail" | "failed" | "false") {
                        if let Some(msg) = message.as_deref()
                            && is_login_message(msg)
                        {
                            return Err(InfoPortalAppsError::LoginRequired);
                        }
                        return Err(InfoPortalAppsError::BusinessFailure {
                            message: message.unwrap_or_else(|| status.clone()),
                        });
                    }
                }
                Value::Bool(false) => {
                    if let Some(msg) = message.as_deref()
                        && is_login_message(msg)
                    {
                        return Err(InfoPortalAppsError::LoginRequired);
                    }
                    return Err(InfoPortalAppsError::BusinessFailure {
                        message: message.unwrap_or_else(|| "result=false".to_owned()),
                    });
                }
                Value::Bool(true) => {}
                _ => {
                    return Err(malformed(
                        context,
                        "envelope result field must be a string or boolean",
                    ));
                }
            }
        }

        if let Some(success_val) = root.get("success") {
            match success_val {
                Value::Bool(false) => {
                    if let Some(msg) = message.as_deref()
                        && is_login_message(msg)
                    {
                        return Err(InfoPortalAppsError::LoginRequired);
                    }
                    return Err(InfoPortalAppsError::BusinessFailure {
                        message: message.unwrap_or_else(|| "success=false".to_owned()),
                    });
                }
                Value::Bool(true) => {}
                _ => {
                    return Err(malformed(
                        context,
                        "envelope success field must be a boolean",
                    ));
                }
            }
        }

        if let Some(code_val) = root.get("code")
            && let Some(code) = code_val.as_i64()
            && matches!(code, 401 | 403)
        {
            return Err(InfoPortalAppsError::LoginRequired);
        }

        if let Some(object) = root.get("object") {
            if object.is_null() {
                return Err(malformed(context, "envelope object field is null"));
            }
            return Ok(object.clone());
        }
    }

    Ok(value)
}

fn validate_identifier(raw: &str, field: &'static str) -> Result<String, InfoPortalAppsError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(InfoPortalAppsError::InvalidInput {
            field,
            detail: "must not be empty",
        });
    }
    if trimmed.chars().count() > MAX_ID_CHARS {
        return Err(InfoPortalAppsError::InvalidInput {
            field,
            detail: "exceeds maximum identifier length",
        });
    }
    if trimmed.chars().any(|ch| {
        ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\' | '?' | '#' | '&' | '=')
    }) {
        return Err(InfoPortalAppsError::InvalidInput {
            field,
            detail: "contains forbidden characters",
        });
    }
    Ok(trimmed.to_owned())
}

fn validate_optional_query_value(
    raw: Option<&str>,
    field: &'static str,
) -> Result<String, InfoPortalAppsError> {
    let Some(value) = raw else {
        return Ok(String::new());
    };
    let trimmed = value.trim();
    if trimmed.chars().count() > MAX_KEYWORD_CHARS {
        return Err(InfoPortalAppsError::InvalidInput {
            field,
            detail: "exceeds maximum length",
        });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(InfoPortalAppsError::InvalidInput {
            field,
            detail: "contains control characters",
        });
    }
    Ok(trimmed.to_owned())
}

fn clean_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn first_value_field<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|key| map.get(*key))
}

fn first_array_field<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Vec<Value>> {
    keys.iter()
        .find_map(|key| map.get(*key).and_then(Value::as_array))
}

fn extract_array_from_value<'a>(
    value: &'a Value,
    context: &'static str,
    keys: &[&str],
) -> Result<&'a Vec<Value>, InfoPortalAppsError> {
    match value {
        Value::Array(arr) => Ok(arr),
        Value::Object(map) => first_array_field(map, keys)
            .ok_or_else(|| malformed(context, "expected array or object containing list field")),
        _ => Err(malformed(context, "expected JSON array or object")),
    }
}

fn value_to_nonempty_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let cleaned = clean_text(s);
            if cleaned.is_empty() {
                None
            } else {
                Some(cleaned)
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn optional_string_field(map: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| map.get(*key).and_then(value_to_nonempty_string))
}

fn required_string_field(
    map: &Map<String, Value>,
    keys: &[&str],
    context: &'static str,
    label: &'static str,
) -> Result<String, InfoPortalAppsError> {
    optional_string_field(map, keys)
        .ok_or_else(|| malformed(context, format!("missing required field '{label}'")))
}

fn parse_bool_flag(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().is_some_and(|v| v != 0),
        Some(Value::String(s)) => {
            let lower = s.trim().to_ascii_lowercase();
            matches!(lower.as_str(), "1" | "true" | "yes" | "y" | "是")
        }
        _ => false,
    }
}

fn parse_mobile_friendly(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().is_some_and(|v| v != 0),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            let lower = trimmed.to_ascii_lowercase();
            trimmed.contains("手机")
                || lower.contains("mobile")
                || matches!(lower.as_str(), "true" | "1" | "yes" | "y")
        }
        _ => false,
    }
}

fn parse_app_entry(
    value: &Value,
    context: &'static str,
) -> Result<PortalAppEntry, InfoPortalAppsError> {
    let row = value
        .as_object()
        .ok_or_else(|| malformed(context, "app entry must be a JSON object"))?;

    let yyfw_id =
        required_string_field(row, &["yyfwid", "yyfwId", "id"], context, "yyfwid")?;
    let name =
        required_string_field(row, &["yyfwmc", "name", "title"], context, "yyfwmc")?;
    let name_en = optional_string_field(row, &["yyfwmcen", "nameEn", "enName"]);
    let category_name = optional_string_field(row, &["ywlbmc", "categoryName"]);
    let subcategory_code = optional_string_field(row, &["fwejflm", "ejflm", "subcategoryCode"]);
    let subcategory_name = optional_string_field(row, &["fwejlbmc", "ejflmc", "subcategoryName"]);
    let department_name = optional_string_field(row, &["fzbmmc", "departmentName", "fzbm"]);
    let target_url = optional_string_field(row, &["href", "url", "appUrl"]);
    let device_support = optional_string_field(row, &["sbsp", "deviceSupport"]);
    let icon_id = optional_string_field(row, &["svg", "iconId", "icon"]);
    let mobile_friendly = parse_mobile_friendly(first_value_field(row, &["sbsp", "mobileFriendly"]));
    let is_favorited = parse_bool_flag(first_value_field(row, &["sfsc", "isFavorited", "focused"]));
    let roaming_path = format!("{PORTAL_APP_ROAMING_PATH_PREFIX}?yyfwid={yyfw_id}");
    let english_name = name_en.clone();

    Ok(PortalAppEntry {
        yyfw_id,
        name,
        name_en,
        category_name,
        subcategory_name,
        department_name,
        target_url,
        mobile_friendly,
        is_favorited,
        roaming_path,
        device_support,
        icon_id,
        subcategory_code,
        english_name,
    })
}

fn parse_grouped_array(
    arr: &[Value],
    context: &'static str,
) -> Result<Vec<PortalAppCategoryGroup>, InfoPortalAppsError> {
    if arr.is_empty() {
        return Ok(Vec::new());
    }

    let looks_like_group_objects = arr.iter().all(|item| {
        item.as_object().is_some_and(|map| {
            first_array_field(
                map,
                &["appList", "yyfwList", "apps", "list", "children", "dataList", "data"],
            )
            .is_some()
        })
    });

    if looks_like_group_objects {
        let mut groups = Vec::with_capacity(arr.len());
        for item in arr {
            let map = item
                .as_object()
                .ok_or_else(|| malformed(context, "group entry must be a JSON object"))?;
            let category_name = required_string_field(
                map,
                &["ywlbmc", "categoryName", "name", "title"],
                context,
                "ywlbmc",
            )?;
            let raw_apps = first_array_field(
                map,
                &["appList", "yyfwList", "apps", "list", "children", "dataList", "data"],
            )
            .ok_or_else(|| malformed(context, "group object missing apps array"))?;
            let mut apps = Vec::with_capacity(raw_apps.len());
            for app_val in raw_apps {
                let mut entry = parse_app_entry(app_val, context)?;
                if entry.category_name.is_none() {
                    entry.category_name = Some(category_name.clone());
                }
                apps.push(entry);
            }
            groups.push(PortalAppCategoryGroup {
                category_name,
                apps,
            });
        }
        return Ok(groups);
    }

    // Flat app array fallback: group by category_name preserving first-seen order.
    let mut groups: Vec<PortalAppCategoryGroup> = Vec::new();
    for item in arr {
        let entry = parse_app_entry(item, context)?;
        let cat = entry
            .category_name
            .clone()
            .unwrap_or_else(|| "其他".to_owned());
        if let Some(existing) = groups.iter_mut().find(|g| g.category_name == cat) {
            existing.apps.push(entry);
        } else {
            groups.push(PortalAppCategoryGroup {
                category_name: cat,
                apps: vec![entry],
            });
        }
    }
    Ok(groups)
}

fn extract_query_string(
    value: &Value,
    context: &'static str,
) -> Result<String, InfoPortalAppsError> {
    match value {
        Value::String(s) => {
            let cleaned = clean_text(s);
            if cleaned.is_empty() {
                Err(malformed(context, "empty query suggestion string"))
            } else {
                Ok(cleaned)
            }
        }
        Value::Object(map) => required_string_field(
            map,
            &[
                "keyword",
                "searchKey",
                "ssnr",
                "tag",
                "name",
                "label",
                "text",
                "title",
                "value",
                "key",
                "content",
            ],
            context,
            "keyword",
        ),
        _ => Err(malformed(
            context,
            "query suggestion item must be a string or object",
        )),
    }
}

fn parse_query_string_list(
    value: &Value,
    context: &'static str,
) -> Result<Vec<String>, InfoPortalAppsError> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            let mut seen = HashSet::new();
            for item in items {
                let s = extract_query_string(item, context)?;
                if seen.insert(s.clone()) {
                    out.push(s);
                }
            }
            Ok(out)
        }
        _ => Err(malformed(
            context,
            "query suggestion list must be a JSON array",
        )),
    }
}

fn value_to_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn optional_u64_field(map: &Map<String, Value>, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|key| map.get(*key).and_then(value_to_u64))
}

fn parse_counts_array(
    arr: &[Value],
    context: &'static str,
) -> Result<PortalUnifiedSearchCounts, InfoPortalAppsError> {
    let mut all_opt = None;
    let mut news_total = 0u64;
    let mut events_total = 0u64;
    let mut apps_total = 0u64;
    let mut personal_total = 0u64;
    let mut matched_any = false;

    for item in arr {
        let map = item
            .as_object()
            .ok_or_else(|| malformed(context, "count item must be a JSON object"))?;
        let kind = required_string_field(
            map,
            &["type", "lx", "code", "name", "category", "key"],
            context,
            "type",
        )?;
        let count = optional_u64_field(map, &["count", "size", "num", "total", "sum", "value"])
            .ok_or_else(|| malformed(context, "count item missing numeric count"))?;

        let lower = kind.to_ascii_lowercase();
        match lower.as_str() {
            "all" | "qb" | "total" | "全部" => {
                all_opt = Some(count);
                matched_any = true;
            }
            "news" | "xnzx" | "info" | "校内资讯" | "资讯" => {
                news_total = count;
                matched_any = true;
            }
            "events" | "event" | "hdrc" | "activity" | "活动日程" | "日程" => {
                events_total = count;
                matched_any = true;
            }
            "apps" | "app" | "yyfw" | "应用服务" | "应用" => {
                apps_total = count;
                matched_any = true;
            }
            "personal" | "grxx" | "wd" | "my" | "self" | "个人" | "个人信息" => {
                personal_total = count;
                matched_any = true;
            }
            _ => {}
        }
    }

    if !matched_any {
        return Err(malformed(
            context,
            "count array contained no recognized search categories",
        ));
    }

    let all_total = all_opt.unwrap_or_else(|| {
        news_total
            .saturating_add(events_total)
            .saturating_add(apps_total)
            .saturating_add(personal_total)
    });

    Ok(PortalUnifiedSearchCounts {
        all_total,
        news_total,
        events_total,
        apps_total,
        personal_total,
    })
}

// ---------------------------------------------------------------------------
// HTML parsers for `xjgfwcx` department service guide & phonebook
// ---------------------------------------------------------------------------

fn element_text(el: ElementRef<'_>) -> String {
    clean_text(&el.text().collect::<Vec<_>>().join(" "))
}

fn extract_query_param(url_or_attr: &str, key: &str) -> Option<String> {
    let (_, query) = url_or_attr.split_once('?')?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k.eq_ignore_ascii_case(key)
        {
            let cleaned = clean_text(v);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

fn parse_department_guide_units_html(
    html: &str,
    context: &'static str,
) -> Result<Vec<DepartmentGuideUnit>, InfoPortalAppsError> {
    let document = Html::parse_fragment(html);
    let mut units = Vec::new();
    let mut seen = HashSet::new();

    // Strategy 1: <a ...> or <li ...> with data-dwbh / data-id / href?dwbh=...
    let selector = Selector::parse("a, li, option")
        .map_err(|_| malformed(context, "failed to compile unit selector"))?;
    for el in document.select(&selector) {
        let tag = el.value().name();
        let code = el
            .value()
            .attr("data-dwbh")
            .or_else(|| el.value().attr("data-id"))
            .or_else(|| el.value().attr("data-code"))
            .map(clean_text)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                if tag == "option" {
                    el.value()
                        .attr("value")
                        .map(clean_text)
                        .filter(|s| !s.is_empty())
                } else {
                    None
                }
            })
            .or_else(|| {
                el.value()
                    .attr("href")
                    .and_then(|href| {
                        extract_query_param(href, "dwbh")
                            .or_else(|| extract_query_param(href, "id"))
                    })
            })
            .or_else(|| {
                el.value()
                    .attr("onclick")
                    .and_then(extract_first_quoted_arg)
            });

        let Some(code) = code else {
            continue;
        };
        let name = element_text(el);
        if name.is_empty() {
            continue;
        }
        if seen.insert(code.clone()) {
            units.push(DepartmentGuideUnit { code, name });
        }
    }

    if units.is_empty() {
        return Err(malformed(
            context,
            "HTML contained no recognizable department unit entries",
        ));
    }

    Ok(units)
}

fn extract_first_quoted_arg(onclick: &str) -> Option<String> {
    let (_, after_paren) = onclick.split_once('(')?;
    for quote in ['\'', '"'] {
        if let Some((_, rest)) = after_paren.split_once(quote)
            && let Some((arg, _)) = rest.split_once(quote)
        {
            let cleaned = clean_text(arg);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

fn parse_department_service_items_html(
    html: &str,
    context: &'static str,
) -> Result<Vec<DepartmentServiceItem>, InfoPortalAppsError> {
    let document = Html::parse_fragment(html);
    let tr_sel = Selector::parse("tr")
        .map_err(|_| malformed(context, "failed to compile table row selector"))?;
    let td_sel = Selector::parse("td")
        .map_err(|_| malformed(context, "failed to compile table cell selector"))?;
    let th_sel = Selector::parse("th")
        .map_err(|_| malformed(context, "failed to compile table header selector"))?;
    let a_sel = Selector::parse("a[href]")
        .map_err(|_| malformed(context, "failed to compile link selector"))?;

    let mut headers: Vec<String> = Vec::new();
    let mut items = Vec::new();

    for row in document.select(&tr_sel) {
        let ths: Vec<String> = row.select(&th_sel).map(element_text).collect();
        if !ths.is_empty() {
            headers = ths;
            continue;
        }
        let cells: Vec<ElementRef<'_>> = row.select(&td_sel).collect();
        if cells.is_empty() {
            continue;
        }
        let cell_texts: Vec<String> = cells.iter().copied().map(element_text).collect();
        if cell_texts.iter().all(|t| t.is_empty()) {
            continue;
        }

        let id = row
            .value()
            .attr("data-id")
            .or_else(|| row.value().attr("data-sxid"))
            .map(clean_text)
            .filter(|s| !s.is_empty());

        let online_url = row
            .select(&a_sel)
            .find_map(|a| {
                a.value()
                    .attr("href")
                    .map(clean_text)
                    .filter(|href| !href.is_empty() && !href.starts_with("javascript:"))
            });

        let item = if !headers.is_empty() && headers.len() == cell_texts.len() {
            map_service_row_by_headers(&headers, &cell_texts, id, online_url)
        } else {
            // Positional fallback: [title, department, location, phone, description]
            let title = cell_texts.first().cloned().unwrap_or_default();
            if title.is_empty() {
                continue;
            }
            DepartmentServiceItem {
                id,
                title,
                department_name: cell_texts.get(1).filter(|s| !s.is_empty()).cloned(),
                location: cell_texts.get(2).filter(|s| !s.is_empty()).cloned(),
                phone: cell_texts.get(3).filter(|s| !s.is_empty()).cloned(),
                online_url,
                description: cell_texts.get(4).filter(|s| !s.is_empty()).cloned(),
            }
        };
        if !item.title.is_empty() {
            items.push(item);
        }
    }

    if items.is_empty() {
        return Err(malformed(
            context,
            "HTML contained no recognizable department service rows",
        ));
    }
    Ok(items)
}

fn map_service_row_by_headers(
    headers: &[String],
    cells: &[String],
    id: Option<String>,
    online_url: Option<String>,
) -> DepartmentServiceItem {
    let mut title = String::new();
    let mut department_name = None;
    let mut location = None;
    let mut phone = None;
    let mut description = None;

    for (header, value) in headers.iter().zip(cells.iter()) {
        if value.is_empty() {
            continue;
        }
        let h = header.as_str();
        if h.contains("事项") || h.contains("服务名称") || h.contains("名称") || h.contains("业务")
        {
            if title.is_empty() {
                title = value.clone();
            }
        } else if h.contains("部门") || h.contains("单位") || h.contains("科室") {
            department_name = Some(value.clone());
        } else if h.contains("地点") || h.contains("地址") || h.contains("房间") {
            location = Some(value.clone());
        } else if h.contains("电话") || h.contains("联系") {
            phone = Some(value.clone());
        } else if h.contains("说明") || h.contains("简介") || h.contains("备注") || h.contains("描述")
        {
            description = Some(value.clone());
        }
    }

    if title.is_empty()
        && let Some(first) = cells.first()
    {
        title = first.clone();
    }

    DepartmentServiceItem {
        id,
        title,
        department_name,
        location,
        phone,
        online_url,
        description,
    }
}

fn parse_department_phonebook_html(
    html: &str,
    context: &'static str,
) -> Result<Vec<DepartmentPhoneEntry>, InfoPortalAppsError> {
    let document = Html::parse_fragment(html);
    let tr_sel = Selector::parse("tr")
        .map_err(|_| malformed(context, "failed to compile table row selector"))?;
    let td_sel = Selector::parse("td")
        .map_err(|_| malformed(context, "failed to compile table cell selector"))?;
    let th_sel = Selector::parse("th")
        .map_err(|_| malformed(context, "failed to compile table header selector"))?;

    let mut headers: Vec<String> = Vec::new();
    let mut entries = Vec::new();

    for row in document.select(&tr_sel) {
        let ths: Vec<String> = row.select(&th_sel).map(element_text).collect();
        if !ths.is_empty() {
            headers = ths;
            continue;
        }
        let cell_texts: Vec<String> = row.select(&td_sel).map(element_text).collect();
        if cell_texts.len() < 2 || cell_texts.iter().all(|t| t.is_empty()) {
            continue;
        }

        let entry = if !headers.is_empty() && headers.len() == cell_texts.len() {
            map_phonebook_row_by_headers(&headers, &cell_texts)
        } else {
            // Positional fallback: [office_name, phone, location, duty] or
            // [department_name, office_name, phone, location, duty] when >=5 cols.
            if cell_texts.len() >= 5 {
                DepartmentPhoneEntry {
                    department_name: cell_texts.first().filter(|s| !s.is_empty()).cloned(),
                    office_name: cell_texts.get(1).cloned().unwrap_or_default(),
                    phone: cell_texts.get(2).cloned().unwrap_or_default(),
                    location: cell_texts.get(3).filter(|s| !s.is_empty()).cloned(),
                    duty: cell_texts.get(4).filter(|s| !s.is_empty()).cloned(),
                }
            } else {
                DepartmentPhoneEntry {
                    department_name: None,
                    office_name: cell_texts.first().cloned().unwrap_or_default(),
                    phone: cell_texts.get(1).cloned().unwrap_or_default(),
                    location: cell_texts.get(2).filter(|s| !s.is_empty()).cloned(),
                    duty: cell_texts.get(3).filter(|s| !s.is_empty()).cloned(),
                }
            }
        };

        if !entry.office_name.is_empty() && !entry.phone.is_empty() {
            entries.push(entry);
        }
    }

    if entries.is_empty() {
        return Err(malformed(
            context,
            "HTML contained no recognizable phonebook rows",
        ));
    }
    Ok(entries)
}

fn map_phonebook_row_by_headers(headers: &[String], cells: &[String]) -> DepartmentPhoneEntry {
    let mut department_name = None;
    let mut office_name = String::new();
    let mut phone = String::new();
    let mut location = None;
    let mut duty = None;

    for (header, value) in headers.iter().zip(cells.iter()) {
        if value.is_empty() {
            continue;
        }
        let h = header.as_str();
        if h.contains("单位") || h.contains("部门") {
            department_name = Some(value.clone());
        } else if h.contains("科室") || h.contains("办公室") || h.contains("岗位") || h.contains("名称")
        {
            office_name = value.clone();
        } else if h.contains("电话") || h.contains("座机") || h.contains("联系") {
            phone = value.clone();
        } else if h.contains("地点") || h.contains("地址") || h.contains("房间") {
            location = Some(value.clone());
        } else if h.contains("职责") || h.contains("业务") || h.contains("备注") {
            duty = Some(value.clone());
        }
    }

    DepartmentPhoneEntry {
        department_name,
        office_name,
        phone,
        location,
        duty,
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Extended Portal App endpoints: recommended, hot, dept hot, liked, history
// ---------------------------------------------------------------------------

/// Builds the form payload for [`PORTAL_APP_HOT_LIST_PATH`] (`tjlxm`: `"11"` student / `"10"` staff).
pub fn build_hot_apps_form(tjlxm: &str) -> Result<Vec<(String, String)>, InfoPortalAppsError> {
    let cleaned = validate_identifier(tjlxm, "tjlxm")?;
    Ok(vec![("tjlxm".to_owned(), cleaned)])
}

/// Builds the form payload for [`PORTAL_APP_DEPT_HOT_LIST_PATH`] using default
/// student `tjlxm` (`"11"`).
pub fn build_dept_hot_apps_form(
    dwnm: &str,
) -> Result<Vec<(String, String)>, InfoPortalAppsError> {
    build_dept_hot_apps_form_with_type(dwnm, PORTAL_HOT_APP_TYPE_STUDENT)
}

/// Builds the form payload for [`PORTAL_APP_DEPT_HOT_LIST_PATH`] with an explicit
/// `tjlxm` audience type (`"11"` student / `"10"` staff).
pub fn build_dept_hot_apps_form_with_type(
    dwnm: &str,
    tjlxm: &str,
) -> Result<Vec<(String, String)>, InfoPortalAppsError> {
    let cleaned_dwnm = validate_identifier(dwnm, "dwnm")?;
    let cleaned_tjlxm = validate_identifier(tjlxm, "tjlxm")?;
    Ok(vec![
        ("dwnm".to_owned(), cleaned_dwnm.clone()),
        ("fzbm".to_owned(), cleaned_dwnm),
        ("tjlxm".to_owned(), cleaned_tjlxm),
    ])
}

/// Builds the form payload for [`PORTAL_SEARCH_HISTORY_ADD_PATH`].
pub fn build_record_search_history_form(
    keyword: &str,
) -> Result<Vec<(String, String)>, InfoPortalAppsError> {
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "must not be empty",
        });
    }
    if trimmed.chars().count() > MAX_KEYWORD_CHARS {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "exceeds maximum length",
        });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "contains control characters",
        });
    }
    Ok(vec![
        ("keyword".to_owned(), trimmed.to_owned()),
        ("searchContent".to_owned(), trimmed.to_owned()),
    ])
}

/// Parses the authenticated user's liked app IDs from
/// [`PORTAL_APP_SELF_LIKED_PATH`].
pub fn parse_self_liked_app_ids(body: &str) -> Result<Vec<String>, InfoPortalAppsError> {
    const CONTEXT: &str = "self_liked_app_ids";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let arr = extract_array_from_value(
        &root,
        CONTEXT,
        &[
            "dataList",
            "resultList",
            "resultsList",
            "appList",
            "yyfwList",
            "list",
            "rows",
            "data",
        ],
    )?;

    let mut ids = Vec::with_capacity(arr.len());
    let mut seen = HashSet::new();
    for item in arr {
        let id = match item {
            Value::String(raw) => {
                let cleaned = clean_text(raw);
                if cleaned.is_empty() {
                    return Err(malformed(CONTEXT, "empty liked app id"));
                }
                cleaned
            }
            Value::Number(num) => num.to_string(),
            Value::Object(map) => {
                required_string_field(map, &["yyfwid", "yyfwId", "appId", "id"], CONTEXT, "yyfwid")?
            }
            _ => {
                return Err(malformed(
                    CONTEXT,
                    "liked app entry must be an ID string or app object",
                ));
            }
        };
        if seen.insert(id.clone()) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Fetches personalized recommended apps via
/// `/b/yyfw/vyyfwxx/info/portal_fg/teacher/recommendMeApp`.
pub async fn fetch_recommended_apps(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<PortalAppEntry>, InfoPortalAppsError> {
    let body = session
        .post_portal_form(coordinator, PORTAL_APP_RECOMMEND_ME_PATH, &[], &[])
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_apps_list(&body)
}

/// Fetches campus-wide hot/popular apps via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/common/getHotAppList` using the default
/// student `tjlxm` (`"11"`).
pub async fn fetch_hot_apps(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<PortalAppEntry>, InfoPortalAppsError> {
    fetch_hot_apps_with_type(session, coordinator, PORTAL_HOT_APP_TYPE_STUDENT).await
}

/// Fetches campus-wide hot/popular apps via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/common/getHotAppList` with an explicit
/// `tjlxm` audience type (`"11"` student / `"10"` staff).
pub async fn fetch_hot_apps_with_type(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    tjlxm: &str,
) -> Result<Vec<PortalAppEntry>, InfoPortalAppsError> {
    let form_owned = build_hot_apps_form(tjlxm)?;
    let form_refs: Vec<(&str, &str)> = form_owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_form(coordinator, PORTAL_APP_HOT_LIST_PATH, &form_refs, &[])
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_apps_list(&body)
}

/// Fetches department-scoped hot/popular apps via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/common/getBmHotAppList` using the
/// default student `tjlxm` (`"11"`).
pub async fn fetch_dept_hot_apps(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    dwnm: &str,
) -> Result<Vec<PortalAppEntry>, InfoPortalAppsError> {
    fetch_dept_hot_apps_with_type(session, coordinator, dwnm, PORTAL_HOT_APP_TYPE_STUDENT).await
}

/// Fetches department-scoped hot/popular apps via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/common/getBmHotAppList` with an
/// explicit `tjlxm` audience type (`"11"` student / `"10"` staff).
pub async fn fetch_dept_hot_apps_with_type(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    dwnm: &str,
    tjlxm: &str,
) -> Result<Vec<PortalAppEntry>, InfoPortalAppsError> {
    let form_owned = build_dept_hot_apps_form_with_type(dwnm, tjlxm)?;
    let form_refs: Vec<(&str, &str)> = form_owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_form(coordinator, PORTAL_APP_DEPT_HOT_LIST_PATH, &form_refs, &[])
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_apps_list(&body)
}

/// Fetches the authenticated user's liked app IDs via
/// `/b/yyfw/vyyfwxx/info/portal_fg/teacher/querySelfLikeAppList`.
pub async fn fetch_self_liked_apps(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<String>, InfoPortalAppsError> {
    let body = session
        .post_portal_form(coordinator, PORTAL_APP_SELF_LIKED_PATH, &[], &[])
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_self_liked_app_ids(&body)
}

/// Records a user search keyword into portal search history via
/// `/b/usersearch_fg/user_search_records/add`.
pub async fn record_search_history(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    keyword: &str,
) -> Result<PortalWriteResult, InfoPortalAppsError> {
    let form_owned = build_record_search_history_form(keyword)?;
    let form_refs: Vec<(&str, &str)> = form_owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_write(
            coordinator,
            PORTAL_SEARCH_HISTORY_ADD_PATH,
            &form_refs,
            &[],
        )
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_write_result(&body)
}

fn first_str_opt(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(value_to_nonempty_string))
}

/// Parses a list of category/subcategory options returned by `getEjfl`.
pub fn parse_portal_app_subcategories(
    body: &str,
) -> Result<Vec<PortalAppCategoryOption>, InfoPortalAppsError> {
    let payload = parse_info_json_payload(body, "portal app subcategories")?;
    let items = if let Some(arr) = payload.as_array() {
        arr
    } else if let Some(arr) = payload
        .as_object()
        .and_then(|o| {
            o.get("rows")
                .or_else(|| o.get("list"))
                .or_else(|| o.get("dataList"))
                .or_else(|| o.get("resultList"))
        })
        .and_then(Value::as_array)
    {
        arr
    } else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let code = first_str_opt(obj, &["fwejflm", "ejflm", "ywlbm", "code", "id", "dm"])
            .unwrap_or_default();
        let name = first_str_opt(
            obj,
            &["fwejlbmc", "ejflmc", "ywlbmc", "name", "mc", "label"],
        )
        .unwrap_or_default();
        if !code.is_empty() && !name.is_empty() {
            out.push(PortalAppCategoryOption { code, name });
        }
    }
    Ok(out)
}

/// Parses a list of responsible departments returned by `getFzbmListByYwlb` or `getFavoriteDw`.
pub fn parse_portal_app_departments(
    body: &str,
) -> Result<Vec<PortalAppDepartmentOption>, InfoPortalAppsError> {
    let payload = parse_info_json_payload(body, "portal app departments")?;
    let items = if let Some(arr) = payload.as_array() {
        arr
    } else if let Some(arr) = payload
        .as_object()
        .and_then(|o| o.get("rows").or_else(|| o.get("list")).or_else(|| o.get("dataList")))
        .and_then(Value::as_array)
    {
        arr
    } else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let code = first_str_opt(obj, &["fzbmm", "dwnm", "dwh", "departmentCode", "code", "id"])
            .unwrap_or_default();
        let name = first_str_opt(
            obj,
            &["fzbmmc", "fzbm", "dwjc", "dwmc", "departmentName", "name", "mc"],
        )
        .unwrap_or_default();
        if !code.is_empty() && !name.is_empty() {
            out.push(PortalAppDepartmentOption { code, name });
        }
    }
    Ok(out)
}

/// Fetches secondary subcategories for a primary category via
/// `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getEjfl`.
pub async fn fetch_portal_app_subcategories(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    category_code: &str,
) -> Result<Vec<PortalAppCategoryOption>, InfoPortalAppsError> {
    let code = category_code.trim();
    if code.is_empty() {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "category_code",
            detail: "must not be empty",
        });
    }
    fetch_portal_app_subcategories_ext(session, coordinator, &[code], &[], None).await
}

/// Fetches secondary subcategories via `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getEjfl`
/// with full filter arrays (`ywlbmArray`, `fzbmmArray`, `jsm`).
pub async fn fetch_portal_app_subcategories_ext(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    category_codes: &[&str],
    department_codes: &[&str],
    role_code: Option<&str>,
) -> Result<Vec<PortalAppCategoryOption>, InfoPortalAppsError> {
    let payload = build_app_filter_scope_json(category_codes, department_codes, &[], role_code)?;
    let body = session
        .post_portal_json(coordinator, PORTAL_APP_SUBCATEGORIES_PATH, &payload)
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_app_subcategories(&body)
}

/// Fetches responsible departments filtered by primary category via
/// `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getFzbmListByYwlb`.
pub async fn fetch_portal_app_departments_by_category(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    category_code: &str,
) -> Result<Vec<PortalAppDepartmentOption>, InfoPortalAppsError> {
    let code = category_code.trim();
    if code.is_empty() {
        return Err(InfoPortalAppsError::InvalidInput {
            field: "category_code",
            detail: "must not be empty",
        });
    }
    fetch_portal_app_departments_by_category_ext(session, coordinator, &[code], &[], None).await
}

/// Fetches responsible departments via `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getFzbmListByYwlb`
/// with full filter arrays (`ywlbmArray`, `fwejflmArray`, `jsm`).
pub async fn fetch_portal_app_departments_by_category_ext(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    category_codes: &[&str],
    subcategory_codes: &[&str],
    role_code: Option<&str>,
) -> Result<Vec<PortalAppDepartmentOption>, InfoPortalAppsError> {
    let payload = build_app_filter_scope_json(category_codes, &[], subcategory_codes, role_code)?;
    let body = session
        .post_portal_json(coordinator, PORTAL_APP_DEPTS_BY_CATEGORY_PATH, &payload)
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_app_departments(&body)
}

/// Fetches the portal application menu list via
/// `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getAppMenuList` with `{}`.
pub async fn fetch_portal_app_menu_list(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<PortalAppCategoryGroup>, InfoPortalAppsError> {
    let body = session
        .post_portal_json(coordinator, PORTAL_APP_MENU_LIST_PATH, "{}")
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_menu_list_groups(&body)
}

/// Fetches the portal application menu list via
/// `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getAppMenuList` with explicit
/// filter arrays (`ywlbmArray`, `fzbmmArray`, `fwejflmArray`, `jsm`).
pub async fn fetch_portal_app_menu_list_with_filter(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    category_codes: &[&str],
    department_codes: &[&str],
    subcategory_codes: &[&str],
    role_code: Option<&str>,
) -> Result<Vec<PortalAppCategoryGroup>, InfoPortalAppsError> {
    let payload =
        build_app_filter_scope_json(category_codes, department_codes, subcategory_codes, role_code)?;
    let body = session
        .post_portal_json(coordinator, PORTAL_APP_MENU_LIST_PATH, &payload)
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_menu_list_groups(&body)
}

fn parse_menu_list_groups(body: &str) -> Result<Vec<PortalAppCategoryGroup>, InfoPortalAppsError> {
    if let Ok(groups) = parse_portal_apps_grouped(body) {
        if !groups.is_empty() {
            return Ok(groups);
        }
        return match parse_portal_apps_list(body) {
            Ok(apps) if !apps.is_empty() => Ok(vec![PortalAppCategoryGroup {
                category_name: "常用应用".to_owned(),
                apps,
            }]),
            _ => Ok(Vec::new()),
        };
    }
    match parse_portal_apps_list(body) {
        Ok(apps) if !apps.is_empty() => Ok(vec![PortalAppCategoryGroup {
            category_name: "常用应用".to_owned(),
            apps,
        }]),
        Ok(_) => Ok(Vec::new()),
        Err(err) => {
            if let Ok(val) = parse_info_json_payload(body, "portal_app_menu_list") {
                if val.is_object() {
                    return Ok(Vec::new());
                }
            }
            Err(err)
        }
    }
}

/// Fetches filtered/paginated applications via
/// `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getAppList`.
pub async fn fetch_portal_app_list(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &PortalAppListQuery,
) -> Result<Vec<PortalAppEntry>, InfoPortalAppsError> {
    let payload = build_app_list_query_json_ext(query)?;
    let body = session
        .post_portal_json(coordinator, PORTAL_APP_LIST_PATH, &payload)
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_apps_list(&body)
}

/// Parses the total application count returned by
/// `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getAppSize`.
pub fn parse_portal_app_size(body: &str) -> Result<usize, InfoPortalAppsError> {
    const CONTEXT: &str = "portal_app_size";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let count = match &root {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        Value::Object(map) => optional_u64_field(
            map,
            &["size", "total", "count", "totalCount", "appSize", "sum", "value"],
        ),
        _ => None,
    }
    .ok_or_else(|| malformed(CONTEXT, "expected non-negative integer app count"))?;

    usize::try_from(count).map_err(|_| malformed(CONTEXT, "app count overflows usize"))
}

/// Fetches the total matching application count via
/// `POST JSON /b/yyfw/vyyfwxx/info/portal_fg/common/getAppSize`.
pub async fn fetch_portal_app_size(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &PortalAppListQuery,
) -> Result<usize, InfoPortalAppsError> {
    let payload = build_app_list_query_json_ext(query)?;
    let body = session
        .post_portal_json(coordinator, PORTAL_APP_SIZE_PATH, &payload)
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_app_size(&body)
}

/// Parses detailed application introduction and `.xgwj` attachments from
/// `GET /f/info/portal_fg/teacher/yyfwxxappinfo?yyfwid={yyfwid}`.
pub fn parse_portal_app_detail_info(
    yyfw_id: &str,
    body: &str,
) -> Result<PortalAppDetailInfo, InfoPortalAppsError> {
    const CONTEXT: &str = "portal_app_detail_info";
    let clean_id = validate_identifier(yyfw_id, "yyfw_id")?;
    check_body_limits(body)?;
    if looks_like_html_login_page(body) {
        return Err(InfoPortalAppsError::HtmlLoginPage);
    }
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if !looks_like_html(trimmed) && !trimmed.contains('<') {
        return Err(malformed(CONTEXT, "expected HTML application detail page"));
    }

    let document = Html::parse_document(trimmed);

    let name = first_matching_element_text(
        &document,
        &[
            ".yyfwmc",
            ".app-name",
            ".app-title",
            ".detail-title",
            "h1",
            "h2",
            "h3",
            "title",
        ],
    );

    let mut description = first_matching_multiline_text(
        &document,
        &[
            ".yyfwjj",
            ".fwjj",
            ".app-intro",
            ".app-desc",
            ".intro",
            ".desc",
            ".detail-content",
            ".yyfw-desc",
        ],
    );

    let mut department_name =
        first_matching_element_text(&document, &[".fzbmmc", ".fzbm", ".dept-name"]);
    let mut contact_phone =
        first_matching_element_text(&document, &[".lxdh", ".contact-phone", ".phone"]);

    // Scan labeled table rows / definition lists for intro, department, and phone.
    if let Ok(tr_sel) = Selector::parse("tr")
        && let Ok(cell_sel) = Selector::parse("th, td")
    {
        for row in document.select(&tr_sel) {
            let cells: Vec<String> = row.select(&cell_sel).map(element_text).collect();
            if cells.len() >= 2 {
                let label = cells[0].as_str();
                let val = cells[1].trim();
                if val.is_empty() {
                    continue;
                }
                if description.is_none()
                    && (label.contains("简介") || label.contains("介绍") || label.contains("说明"))
                {
                    description = Some(val.to_owned());
                } else if department_name.is_none()
                    && (label.contains("负责部门")
                        || label.contains("责任单位")
                        || label.contains("主管部门")
                        || label.contains("部门"))
                {
                    department_name = Some(val.to_owned());
                } else if contact_phone.is_none()
                    && (label.contains("联系电话") || label.contains("咨询电话") || label.contains("电话"))
                {
                    contact_phone = Some(val.to_owned());
                }
            }
        }
    }

    if description.is_none()
        && let Ok(p_sel) = Selector::parse("p")
    {
        let paras: Vec<String> = document
            .select(&p_sel)
            .filter(|el| !has_ancestor_with_class(*el, "xgwj"))
            .map(element_text)
            .filter(|t| !t.is_empty())
            .collect();
        if !paras.is_empty() {
            description = Some(paras.join("\n"));
        }
    }

    let mut attachments = Vec::new();
    let mut seen_attachments = HashSet::new();
    if let Ok(att_sel) = Selector::parse(".xgwj a[href]") {
        for anchor in document.select(&att_sel) {
            let Some(raw_href) = anchor.value().attr("href") else {
                continue;
            };
            let url = raw_href.trim().replace("&amp;", "&");
            if url.is_empty() || url.starts_with("javascript:") || url == "#" {
                continue;
            }
            let title = {
                let text = element_text(anchor);
                if !text.is_empty() {
                    text
                } else if let Some(attr_title) =
                    anchor.value().attr("title").map(clean_text).filter(|s| !s.is_empty())
                {
                    attr_title
                } else {
                    url.rsplit('/').next().unwrap_or(&url).to_owned()
                }
            };
            if seen_attachments.insert((title.clone(), url.clone())) {
                attachments.push(PortalAppAttachment { title, url });
            }
        }
    }

    Ok(PortalAppDetailInfo {
        yyfw_id: clean_id,
        name,
        description,
        department_name,
        contact_phone,
        attachments,
    })
}

fn first_matching_element_text(document: &Html, selectors: &[&str]) -> Option<String> {
    for raw in selectors {
        let Ok(sel) = Selector::parse(raw) else {
            continue;
        };
        for el in document.select(&sel) {
            let text = element_text(el);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn first_matching_multiline_text(document: &Html, selectors: &[&str]) -> Option<String> {
    for raw in selectors {
        let Ok(sel) = Selector::parse(raw) else {
            continue;
        };
        for el in document.select(&sel) {
            if let Ok(p_sel) = Selector::parse("p") {
                let paras: Vec<String> = el
                    .select(&p_sel)
                    .map(element_text)
                    .filter(|t| !t.is_empty())
                    .collect();
                if !paras.is_empty() {
                    return Some(paras.join("\n"));
                }
            }
            let text = element_text(el);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn has_ancestor_with_class(el: ElementRef<'_>, class_name: &str) -> bool {
    let mut current = el.parent();
    while let Some(node) = current {
        if let Some(parent_el) = ElementRef::wrap(node)
            && parent_el
                .value()
                .classes()
                .any(|c| c.eq_ignore_ascii_case(class_name))
        {
            return true;
        }
        current = node.parent();
    }
    false
}

/// Fetches detailed application info via
/// `GET /f/info/portal_fg/teacher/yyfwxxappinfo?yyfwid={yyfwid}`.
pub async fn fetch_portal_app_detail_info(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    yyfw_id: &str,
) -> Result<PortalAppDetailInfo, InfoPortalAppsError> {
    let clean_id = validate_identifier(yyfw_id, "yyfw_id")?;
    let body = session
        .get_portal_page(
            coordinator,
            PORTAL_APP_DETAIL_INFO_PATH,
            &[("yyfwid", clean_id.as_str())],
        )
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_app_detail_info(&clean_id, &body)
}

/// Parses the login status response returned by
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/common/checkLogin`.
pub fn parse_portal_check_login(body: &str) -> Result<bool, InfoPortalAppsError> {
    const CONTEXT: &str = "portal_check_login";
    check_body_limits(body)?;
    if looks_like_html_login_page(body) {
        return Ok(false);
    }
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if looks_like_html(trimmed) {
        return Err(InfoPortalAppsError::UnexpectedHtmlPage);
    }

    let lower_plain = trimmed.to_ascii_lowercase();
    if matches!(lower_plain.as_str(), "true" | "1" | "yes") {
        return Ok(true);
    }
    if matches!(lower_plain.as_str(), "false" | "0" | "no" | "nologin") {
        return Ok(false);
    }

    let value: Value =
        serde_json::from_str(trimmed).map_err(|err| InfoPortalAppsError::InvalidJson {
            message: err.to_string(),
        })?;

    if let Some(flag) = interpret_login_value(&value) {
        return Ok(flag);
    }

    let Some(root) = value.as_object() else {
        return Err(malformed(CONTEXT, "expected boolean, string, or JSON object"));
    };

    if let Some(obj_val) = root.get("object")
        && let Some(flag) = interpret_login_value(obj_val)
    {
        return Ok(flag);
    }

    for key in ["isLogin", "is_login", "loggedIn", "login", "authenticated"] {
        if let Some(v) = root.get(key)
            && let Some(flag) = interpret_login_value(v)
        {
            return Ok(flag);
        }
    }

    if let Some(result_val) = root.get("result")
        && let Some(flag) = interpret_login_value(result_val)
    {
        return Ok(flag);
    }

    if let Some(success_val) = root.get("success")
        && let Some(flag) = interpret_login_value(success_val)
    {
        return Ok(flag);
    }

    Err(malformed(
        CONTEXT,
        "missing recognizable login status field",
    ))
}

fn interpret_login_value(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|v| v != 0),
        Value::String(s) => {
            let lower = s.trim().to_ascii_lowercase();
            if matches!(lower.as_str(), "true" | "1" | "yes" | "y" | "success" | "ok") {
                Some(true)
            } else if matches!(
                lower.as_str(),
                "false" | "0" | "no" | "n" | "nologin" | "fail" | "failed" | "error" | "unauthorized"
            ) {
                Some(false)
            } else {
                None
            }
        }
        Value::Object(map) => {
            for key in ["isLogin", "is_login", "loggedIn", "login", "authenticated", "status"] {
                if let Some(v) = map.get(key)
                    && let Some(flag) = interpret_login_value(v)
                {
                    return Some(flag);
                }
            }
            None
        }
        _ => None,
    }
}

/// Checks whether the current INFO portal session is logged in via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/common/checkLogin`.
pub async fn check_portal_login(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<bool, InfoPortalAppsError> {
    let body = session
        .post_portal_form(coordinator, PORTAL_CHECK_LOGIN_PATH, &[], &[])
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_check_login(&body)
}

/// Fetches grouped common applications for any business category code (`xsAll`,
/// `10`, `20`, `130`, etc.) via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/common/getCyAppList/{ywlbm}`.
pub async fn fetch_common_apps_by_category(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    ywlbm: &str,
) -> Result<Vec<PortalAppCategoryGroup>, InfoPortalAppsError> {
    let path = build_common_apps_category_path(ywlbm)?;
    let body = session
        .post_portal_form(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_apps_grouped(&body)
}

/// Searches the authenticated user's personal applications via
/// `/b/search/personal/getYyfw`.
pub async fn search_personal_apps(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    keyword: &str,
) -> Result<Vec<PortalAppEntry>, InfoPortalAppsError> {
    let kw = keyword.trim();
    let query = crate::info_workbench::InfoSearchQuery::new(kw);
    let es_param = crate::info_workbench::build_es_param_class_json(&query).map_err(|_| {
        InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "invalid search keyword",
        }
    })?;
    let body = session
        .post_portal_form(
            coordinator,
            PORTAL_PERSONAL_APPS_SEARCH_PATH,
            &[
                ("esParamClass", es_param.as_str()),
                ("searchParam", kw),
                ("keyword", kw),
            ],
            &[],
        )
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_apps_list(&body)
}

/// Searches the authenticated user's favorited departments via
/// `/b/search/personal/getFavoriteDw`.
pub async fn search_personal_favorite_departments(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    keyword: &str,
) -> Result<Vec<PortalAppDepartmentOption>, InfoPortalAppsError> {
    let kw = keyword.trim();
    let query = crate::info_workbench::InfoSearchQuery::new(kw);
    let es_param = crate::info_workbench::build_es_param_class_json(&query).map_err(|_| {
        InfoPortalAppsError::InvalidInput {
            field: "keyword",
            detail: "invalid search keyword",
        }
    })?;
    let body = session
        .post_portal_form(
            coordinator,
            PORTAL_PERSONAL_FAV_DEPS_SEARCH_PATH,
            &[
                ("esParamClass", es_param.as_str()),
                ("searchParam", kw),
                ("keyword", kw),
            ],
            &[],
        )
        .await
        .map_err(|err| InfoPortalAppsError::Session {
            message: err.to_string(),
        })?;
    parse_portal_app_departments(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_portal_app_subcategories_and_departments() {
        let sub_json = r#"{"result":"success","object":[{"ejflm":"0101","ejflmc":"本科教务"},{"ejflm":"0102","ejflmc":"研究生教务"}]}"#;
        let subs = parse_portal_app_subcategories(sub_json).expect("subcategories");
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0].code, "0101");
        assert_eq!(subs[0].name, "本科教务");

        let dept_json = r#"{"result":"success","object":[{"fzbmm":"0001","fzbm":"教务处"},{"dwnm":"0002","dwmc":"研究生院"}]}"#;
        let depts = parse_portal_app_departments(dept_json).expect("departments");
        assert_eq!(depts.len(), 2);
        assert_eq!(depts[0].code, "0001");
        assert_eq!(depts[0].name, "教务处");
        assert_eq!(depts[1].code, "0002");
        assert_eq!(depts[1].name, "研究生院");
    }

    #[test]
    fn endpoint_constants_match_contract() {
        assert_eq!(
            PORTAL_APP_FILTERS_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/common/getYwlbAndFzbm"
        );
        assert_eq!(
            PORTAL_APP_ALL_STUDENT_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/common/getCyAppList/xsAll"
        );
        assert_eq!(
            PORTAL_APP_LIST_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/common/getAppList"
        );
        assert_eq!(
            PORTAL_APP_SUGGEST_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/common/getSuggestAppList"
        );
        assert_eq!(
            PORTAL_APP_SEARCH_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getSearchYyfw"
        );
        assert_eq!(
            PORTAL_APP_SELF_FAVORITES_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/teacher/querySelfFocuseAppList"
        );
        assert_eq!(
            PORTAL_APP_ADD_FAVORITE_PREFIX,
            "/b/info/gxfw_fg/common/addFavorite/YYFW"
        );
        assert_eq!(
            PORTAL_APP_DEL_FAVORITE_PREFIX,
            "/b/info/gxfw_fg/common/delFavorite/YYFW"
        );
        assert_eq!(
            PORTAL_APP_ADD_LIKE_PREFIX,
            "/b/info/gxfw_fg/common/addLike/YYFW"
        );
        assert_eq!(
            PORTAL_APP_DEL_LIKE_PREFIX,
            "/b/info/gxfw_fg/common/delLike/YYFW"
        );
        assert_eq!(
            PORTAL_SEARCH_SUGGEST_HISTORY_PATH,
            "/b/usersearch_fg/user_search_records/getSearchData"
        );
        assert_eq!(PORTAL_SEARCH_TAG_SUGGEST_PATH, "/b/info/tagsuggest/search");
        assert_eq!(
            PORTAL_SEARCH_TYPE_SUM_PATH,
            "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getTypeSumSize"
        );
        assert_eq!(
            PORTAL_SEARCH_UNIFIED_PATH,
            "/b/all/search/info/all/common/getXnzxAndHdrcPageList"
        );
        assert_eq!(DEPT_GUIDE_LEFT_PATH, "/b/xjgfwcx/index/left");
        assert_eq!(DEPT_GUIDE_RIGHT_PATH, "/b/xjgfwcx/index/right");
        assert_eq!(DEPT_GUIDE_PHONEBOOK_PATH, "/b/xjgfwcx/index/right_txl");
        assert_eq!(DEPT_GUIDE_SEARCH_PATH, "/b/xjgfwcx/index/query_sx");
    }

    #[test]
    fn parse_portal_app_filters_success_and_dedup() {
        let body = r#"{
            "result": "success",
            "object": {
                "ywlbList": [
                    {"ywlbm": "01", "ywlbmc": "教学科研"},
                    {"ywlbm": "02", "ywlbmc": "生活服务"},
                    {"ywlbm": "01", "ywlbmc": "教学科研"}
                ],
                "fzbmList": [
                    {"fzbmm": "100", "fzbmmc": "教务处"},
                    {"fzbmm": "200", "fzbmmc": "信息办"}
                ]
            }
        }"#;
        let filters = parse_portal_app_filters(body).expect("filters should parse");
        assert_eq!(filters.categories.len(), 2);
        assert_eq!(filters.categories[0].code, "01");
        assert_eq!(filters.categories[0].name, "教学科研");
        assert_eq!(filters.departments.len(), 2);
        assert_eq!(filters.departments[1].code, "200");
        assert_eq!(filters.departments[1].name, "信息办");
    }

    #[test]
    fn parse_portal_app_filters_rejects_login_and_malformed() {
        let login_html = "<!DOCTYPE html><html><body><form action=\"https://id.tsinghua.edu.cn/do/off/ui/auth/login\">统一身份认证</form></body></html>";
        assert_eq!(
            parse_portal_app_filters(login_html),
            Err(InfoPortalAppsError::HtmlLoginPage)
        );

        let empty_obj = r#"{"result":"success","object":{}}"#;
        assert!(matches!(
            parse_portal_app_filters(empty_obj),
            Err(InfoPortalAppsError::MalformedPayload { .. })
        ));
    }

    #[test]
    fn parse_portal_apps_grouped_handles_map_group_array_and_flat_array() {
        // 1. Map keyed by category name
        let map_body = r#"{
            "result": "success",
            "object": {
                "教学科研": [
                    {
                        "yyfwid": "APP001",
                        "yyfwmc": "网络学堂",
                        "yyfwmcen": "Web Learning",
                        "fwejlbmc": "课程学习",
                        "fzbmmc": "信息办",
                        "href": "https://learn.tsinghua.edu.cn",
                        "sbsp": "电脑,手机",
                        "sfsc": "1"
                    }
                ]
            }
        }"#;
        let groups = parse_portal_apps_grouped(map_body).expect("map groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].category_name, "教学科研");
        let app = &groups[0].apps[0];
        assert_eq!(app.yyfw_id, "APP001");
        assert_eq!(app.name, "网络学堂");
        assert_eq!(app.name_en.as_deref(), Some("Web Learning"));
        assert_eq!(app.category_name.as_deref(), Some("教学科研"));
        assert_eq!(app.subcategory_name.as_deref(), Some("课程学习"));
        assert_eq!(app.department_name.as_deref(), Some("信息办"));
        assert!(app.mobile_friendly);
        assert!(app.is_favorited);
        assert_eq!(
            app.roaming_path,
            "/f/info/portal_fg/common/roamingToApp?yyfwid=APP001"
        );

        // 2. Array of group objects
        let group_arr = r#"{
            "result": "success",
            "object": [
                {
                    "ywlbmc": "生活服务",
                    "appList": [
                        {"yyfwid": "APP002", "yyfwmc": "校园卡", "sbsp": true, "sfsc": false}
                    ]
                }
            ]
        }"#;
        let groups2 = parse_portal_apps_grouped(group_arr).expect("array groups");
        assert_eq!(groups2.len(), 1);
        assert_eq!(groups2[0].category_name, "生活服务");
        assert!(groups2[0].apps[0].mobile_friendly);
        assert!(!groups2[0].apps[0].is_favorited);

        // 3. Flat array grouped by ywlbmc
        let flat_arr = r#"{
            "result": "success",
            "object": [
                {"yyfwid": "A1", "yyfwmc": "选课", "ywlbmc": "教学", "sbsp": "电脑"},
                {"yyfwid": "A2", "yyfwmc": "成绩", "ywlbmc": "教学", "sbsp": "手机"},
                {"yyfwid": "A3", "yyfwmc": "杂项"}
            ]
        }"#;
        let groups3 = parse_portal_apps_grouped(flat_arr).expect("flat grouped");
        assert_eq!(groups3.len(), 2);
        assert_eq!(groups3[0].category_name, "教学");
        assert_eq!(groups3[0].apps.len(), 2);
        assert!(!groups3[0].apps[0].mobile_friendly);
        assert!(groups3[0].apps[1].mobile_friendly);
        assert_eq!(groups3[1].category_name, "其他");
    }

    #[test]
    fn parse_portal_apps_list_handles_data_list_and_results_list() {
        let body = r#"{
            "result": "success",
            "object": {
                "resultList": [
                    {
                        "yyfwid": "202001",
                        "yyfwmc": "教务公告",
                        "ywlbmc": "教学",
                        "fzbmmc": "教务处",
                        "sbsp": "手机端",
                        "sfsc": true
                    }
                ]
            }
        }"#;
        let apps = parse_portal_apps_list(body).expect("apps list");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].yyfw_id, "202001");
        assert!(apps[0].mobile_friendly);
        assert!(apps[0].is_favorited);

        let business_err = r#"{"result":"error","msg":"请先登录"}"#;
        assert_eq!(
            parse_portal_apps_list(business_err),
            Err(InfoPortalAppsError::LoginRequired)
        );
    }

    #[test]
    fn parse_portal_apps_list_handles_personal_yyfwlist_nested_items() {
        let empty = r#"{"result":"success","msg":"查询成功","object":{"yyfwlist":{"length":"0","list":[{"item":[]}]}}}"#;
        assert!(parse_portal_apps_list(empty).expect("empty yyfwlist").is_empty());

        let populated = r#"{"result":"success","msg":"查询成功","object":{"yyfwlist":{"length":"1","list":[{"item":[{"yyfwid":"9001","yyfwmc":"选课系统","fzbmmc":"教务处"}]}]}}}"#;
        let apps = parse_portal_apps_list(populated).expect("populated yyfwlist");
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].yyfw_id, "9001");
        assert_eq!(apps[0].name, "选课系统");
    }

    #[test]
    fn parse_self_favorite_app_ids_handles_strings_and_objects() {
        let body_objs = r#"{
            "result": "success",
            "object": [
                {"yyfwid": "F1", "yyfwmc": "App 1"},
                {"yyfwid": "F2", "yyfwmc": "App 2"},
                {"yyfwid": "F1", "yyfwmc": "App 1 dup"}
            ]
        }"#;
        assert_eq!(
            parse_self_favorite_app_ids(body_objs).expect("favorite objs"),
            vec!["F1".to_owned(), "F2".to_owned()]
        );

        let body_strs = r#"{"result":"success","object":{"dataList":["S1","S2"]}}"#;
        assert_eq!(
            parse_self_favorite_app_ids(body_strs).expect("favorite strs"),
            vec!["S1".to_owned(), "S2".to_owned()]
        );
    }

    #[test]
    fn parse_search_suggestions_and_tags() {
        let body = r#"{
            "result": "success",
            "object": {
                "recentList": ["课表", {"keyword": "校历"}, "课表"],
                "hotList": [{"ssnr": "选课"}, "奖学金"],
                "appList": [
                    {"yyfwid": "H1", "yyfwmc": "选课系统", "sbsp": "电脑"}
                ]
            }
        }"#;
        let sugg = parse_search_suggestions(body).expect("search suggestions");
        assert_eq!(sugg.recent_queries, vec!["课表", "校历"]);
        assert_eq!(sugg.popular_queries, vec!["选课", "奖学金"]);
        assert_eq!(sugg.frequent_apps.len(), 1);
        assert_eq!(sugg.frequent_apps[0].yyfw_id, "H1");

        let tag_body = r#"{"result":"success","object":[{"tag":"教务"},{"tag":"教务处"},{"tag":"教务"}]}"#;
        let tags = parse_tag_suggestions(tag_body).expect("tag suggestions");
        assert_eq!(tags, vec!["教务", "教务处"]);
    }

    #[test]
    fn parse_unified_search_counts_object_and_array() {
        let obj_body = r#"{
            "result": "success",
            "object": {
                "xnzx": 42,
                "hdrc": 7,
                "yyfw": 15,
                "grxx": 3
            }
        }"#;
        let counts = parse_unified_search_counts(obj_body).expect("counts object");
        assert_eq!(
            counts,
            PortalUnifiedSearchCounts {
                all_total: 67,
                news_total: 42,
                events_total: 7,
                apps_total: 15,
                personal_total: 3,
            }
        );

        let arr_body = r#"{
            "result": "success",
            "object": [
                {"type": "all", "count": 100},
                {"type": "news", "count": 60},
                {"type": "events", "count": 10},
                {"type": "apps", "count": 25},
                {"type": "personal", "count": 5}
            ]
        }"#;
        let counts2 = parse_unified_search_counts(arr_body).expect("counts array");
        assert_eq!(counts2.all_total, 100);
        assert_eq!(counts2.news_total, 60);
        assert_eq!(counts2.events_total, 10);
        assert_eq!(counts2.apps_total, 25);
        assert_eq!(counts2.personal_total, 5);
    }

    #[test]
    fn parse_department_guide_units_json_and_html() {
        let json_body = r#"{"result":"success","object":[{"dwbh":"001","dwmc":"教务处"},{"id":"002","name":"学生部"}]}"#;
        let units = parse_department_guide_units(json_body).expect("json units");
        assert_eq!(
            units,
            vec![
                DepartmentGuideUnit {
                    code: "001".to_owned(),
                    name: "教务处".to_owned(),
                },
                DepartmentGuideUnit {
                    code: "002".to_owned(),
                    name: "学生部".to_owned(),
                },
            ]
        );

        let html_body = r#"
            <ul class="dept-tree">
                <li><a href="/b/xjgfwcx/index/right?dwbh=010">研究生院</a></li>
                <li data-dwbh="020">财务处</li>
            </ul>
        "#;
        let html_units = parse_department_guide_units(html_body).expect("html units");
        assert_eq!(html_units.len(), 2);
        assert_eq!(html_units[0].code, "010");
        assert_eq!(html_units[0].name, "研究生院");
        assert_eq!(html_units[1].code, "020");
        assert_eq!(html_units[1].name, "财务处");
    }

    #[test]
    fn parse_department_service_items_json_and_html() {
        let json_body = r#"{
            "result": "success",
            "object": {
                "dataList": [
                    {
                        "sxid": "SX100",
                        "sxmc": "在学证明办理",
                        "dwmc": "教务处",
                        "bldd": "李兆基科技大楼B座",
                        "lxdh": "62781234",
                        "wsbl": "https://info.tsinghua.edu.cn/online",
                        "blsm": "工作日办理"
                    }
                ]
            }
        }"#;
        let items = parse_department_service_items(json_body).expect("json service items");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id.as_deref(), Some("SX100"));
        assert_eq!(items[0].title, "在学证明办理");
        assert_eq!(items[0].department_name.as_deref(), Some("教务处"));
        assert_eq!(items[0].phone.as_deref(), Some("62781234"));

        let html_body = r#"
            <table>
                <tr><th>服务事项</th><th>负责部门</th><th>办理地点</th><th>联系电话</th><th>办理说明</th></tr>
                <tr data-sxid="SX200">
                    <td><a href="/online/card">校园卡补办</a></td>
                    <td>信息办</td>
                    <td>紫荆C楼</td>
                    <td>62784000</td>
                    <td>携带身份证</td>
                </tr>
            </table>
        "#;
        let html_items = parse_department_service_items(html_body).expect("html service items");
        assert_eq!(html_items.len(), 1);
        assert_eq!(html_items[0].id.as_deref(), Some("SX200"));
        assert_eq!(html_items[0].title, "校园卡补办");
        assert_eq!(html_items[0].online_url.as_deref(), Some("/online/card"));
        assert_eq!(html_items[0].location.as_deref(), Some("紫荆C楼"));
    }

    #[test]
    fn parse_department_phonebook_json_and_html() {
        let json_body = r#"{
            "result": "success",
            "object": [
                {
                    "dwmc": "教务处",
                    "ksmc": "注册中心",
                    "lxdh": "62782000",
                    "bgdd": "新清华学堂东侧",
                    "zz": "学籍与注册管理"
                }
            ]
        }"#;
        let entries = parse_department_phonebook(json_body).expect("json phonebook");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].department_name.as_deref(), Some("教务处"));
        assert_eq!(entries[0].office_name, "注册中心");
        assert_eq!(entries[0].phone, "62782000");
        assert_eq!(entries[0].duty.as_deref(), Some("学籍与注册管理"));

        let html_body = r#"
            <table>
                <tr><th>单位</th><th>科室</th><th>联系电话</th><th>办公地点</th><th>业务职责</th></tr>
                <tr>
                    <td>保卫部</td>
                    <td>户籍办</td>
                    <td>62783000</td>
                    <td>保卫处楼102</td>
                    <td>集体户口办理</td>
                </tr>
            </table>
        "#;
        let html_entries = parse_department_phonebook(html_body).expect("html phonebook");
        assert_eq!(html_entries.len(), 1);
        assert_eq!(html_entries[0].department_name.as_deref(), Some("保卫部"));
        assert_eq!(html_entries[0].office_name, "户籍办");
        assert_eq!(html_entries[0].phone, "62783000");
        assert_eq!(html_entries[0].location.as_deref(), Some("保卫处楼102"));
        assert_eq!(html_entries[0].duty.as_deref(), Some("集体户口办理"));
    }

    #[test]
    fn parse_portal_write_result_variants() {
        let ok = parse_portal_write_result(r#"{"result":"success","msg":"收藏成功"}"#)
            .expect("write ok");
        assert!(ok.success);
        assert_eq!(ok.message.as_deref(), Some("收藏成功"));

        let fail = parse_portal_write_result(r#"{"result":"error","msg":"已收藏"}"#)
            .expect("write fail");
        assert!(!fail.success);
        assert_eq!(fail.message.as_deref(), Some("已收藏"));

        let code_ok = parse_portal_write_result(r#"{"code":200,"message":"ok"}"#)
            .expect("code ok");
        assert!(code_ok.success);

        assert_eq!(
            parse_portal_write_result(r#"{"result":"error","msg":"会话超时"}"#),
            Err(InfoPortalAppsError::LoginRequired)
        );
        assert_eq!(
            parse_portal_write_result("<html><body>ok</body></html>"),
            Err(InfoPortalAppsError::UnexpectedHtmlPage)
        );
    }

    #[test]
    fn builders_validate_and_format_inputs() {
        let json_str = build_app_list_query_json(Some("01"), Some("100"), Some("学堂"), 2, 20)
            .expect("valid query json");
        let parsed: Value = serde_json::from_str(&json_str).expect("valid json");
        assert_eq!(parsed["ywlbmArray"], json!(["01"]));
        assert_eq!(parsed["fzbmmArray"], json!(["100"]));
        assert_eq!(parsed["fwejflmArray"], json!([]));
        assert_eq!(parsed["jsm"], "");
        assert_eq!(parsed["order"], "yuzhipaixu");
        assert_eq!(parsed["keyword"], "学堂");
        assert_eq!(parsed["yyfwmc"], "学堂");
        assert_eq!(parsed["currentPage"], 2);
        assert_eq!(parsed["pageSize"], 20);

        let empty_filters =
            build_app_list_query_json(None, None, None, 1, 10).expect("empty filters");
        let empty_parsed: Value = serde_json::from_str(&empty_filters).expect("valid json");
        assert_eq!(empty_parsed["ywlbmArray"], json!([]));
        assert_eq!(empty_parsed["fzbmmArray"], json!([]));
        assert_eq!(empty_parsed["fwejflmArray"], json!([]));
        assert_eq!(empty_parsed["jsm"], "");
        assert_eq!(empty_parsed["order"], "yuzhipaixu");
        assert!(empty_parsed.get("keyword").is_none());

        assert!(matches!(
            build_app_list_query_json(None, None, None, 0, 20),
            Err(InfoPortalAppsError::InvalidInput { field: "page", .. })
        ));
        assert!(matches!(
            build_app_list_query_json(None, None, None, 1, 201),
            Err(InfoPortalAppsError::InvalidInput {
                field: "page_size",
                ..
            })
        ));

        let payload = build_app_search_payload(" 校园卡 ", 1).expect("search payload");
        assert_eq!(
            payload,
            vec![
                ("keyword".to_owned(), "校园卡".to_owned()),
                ("currentPage".to_owned(), "1".to_owned()),
            ]
        );
        assert!(matches!(
            build_app_search_payload("   ", 1),
            Err(InfoPortalAppsError::InvalidInput {
                field: "keyword",
                ..
            })
        ));

        assert_eq!(
            build_add_favorite_path("APP_1").expect("fav path"),
            "/b/info/gxfw_fg/common/addFavorite/YYFW/APP_1"
        );
        assert_eq!(
            build_roaming_path("APP_1").expect("roaming path"),
            "/f/info/portal_fg/common/roamingToApp?yyfwid=APP_1"
        );
        assert_eq!(
            build_roaming_path_with_bz("APP_1", Some("tab=home&x=1")).expect("roaming with bz"),
            "/f/info/portal_fg/common/roamingToApp?yyfwid=APP_1&bz=tab%3Dhome%26x%3D1"
        );
        assert_eq!(
            build_roaming_path_with_bz("APP_1", Some("   ")).expect("blank bz omitted"),
            "/f/info/portal_fg/common/roamingToApp?yyfwid=APP_1"
        );
        assert!(matches!(
            build_del_favorite_path("../bad"),
            Err(InfoPortalAppsError::InvalidInput {
                field: "yyfw_id",
                ..
            })
        ));
    }

    #[test]
    fn build_unified_search_payload_validates_and_serializes() {
        let json_str = build_unified_search_payload(" 人工智能 ", 2, 20).expect("payload");
        let parsed: Value = serde_json::from_str(&json_str).expect("valid json");
        assert_eq!(parsed["keyword"], "人工智能");
        assert_eq!(parsed["params"]["bt"], "人工智能");
        assert_eq!(parsed["pageNumber"], 2);
        assert_eq!(parsed["currentPage"], 2);
        assert_eq!(parsed["pageSize"], 20);

        assert!(matches!(
            build_unified_search_payload("   ", 1, 10),
            Err(InfoPortalAppsError::InvalidInput { field: "keyword", .. })
        ));
        assert!(matches!(
            build_unified_search_payload("AI", 0, 10),
            Err(InfoPortalAppsError::InvalidInput { field: "page", .. })
        ));
        assert!(matches!(
            build_unified_search_payload("AI", 1, 0),
            Err(InfoPortalAppsError::InvalidInput { field: "page_size", .. })
        ));
        assert!(matches!(
            build_unified_search_payload("AI", 1, 201),
            Err(InfoPortalAppsError::InvalidInput { field: "page_size", .. })
        ));
    }

    #[test]
    fn parse_unified_search_page_classifies_news_and_events() {
        let body = r#"{
            "result": "success",
            "object": {
                "currentPage": 1,
                "pageSize": 10,
                "totalCount": 25,
                "resultList": [
                    {
                        "xxid": "NEWS_001",
                        "mkid": "XXFB",
                        "bt": "关于2026年春季学期选课的通知",
                        "fbdw": "教务处",
                        "fbsj": "2026-02-20 09:00",
                        "lmmc": "教务公告",
                        "zy": "请同学们按时完成选课"
                    },
                    {
                        "hdrc_id": "EVT_002",
                        "bt": "AI Systems Colloquium",
                        "zbdw": "计算机系",
                        "hdrq": "2026-03-01",
                        "hddd": "FIT楼多功能厅",
                        "hdlxmc": "学术讲座"
                    }
                ]
            }
        }"#;

        let page = parse_unified_search_page(body).expect("unified page");
        assert_eq!(page.page, 1);
        assert_eq!(page.page_size, 10);
        assert_eq!(page.total_rows, 25);
        assert_eq!(page.total_pages, 3);
        assert!(page.has_more);
        assert_eq!(page.items.len(), 2);

        assert_eq!(page.items[0].id, "NEWS_001");
        assert_eq!(page.items[0].kind, "news");
        assert_eq!(page.items[0].department.as_deref(), Some("教务处"));
        assert_eq!(page.items[0].category.as_deref(), Some("教务公告"));

        assert_eq!(page.items[1].id, "EVT_002");
        assert_eq!(page.items[1].kind, "event");
        assert_eq!(page.items[1].location.as_deref(), Some("FIT楼多功能厅"));
        assert_eq!(page.items[1].published_at.as_deref(), Some("2026-03-01"));
    }

    #[test]
    fn parse_unified_search_page_rejects_malformed_and_login() {
        assert!(matches!(
            parse_unified_search_page(""),
            Err(InfoPortalAppsError::EmptyBody)
        ));
        assert!(matches!(
            parse_unified_search_page(r#"{"result":"success","object":{"foo":"bar"}}"#),
            Err(InfoPortalAppsError::MalformedPayload { .. })
        ));
        assert!(matches!(
            parse_unified_search_page("<html><body>id.tsinghua.edu.cn login</body></html>"),
            Err(InfoPortalAppsError::HtmlLoginPage)
        ));
    }

    #[test]
    fn builds_dept_hot_and_search_history_forms() {
        let dept_form = build_dept_hot_apps_form("0101").expect("dept form");
        assert_eq!(dept_form[0], ("dwnm".to_owned(), "0101".to_owned()));
        assert!(build_dept_hot_apps_form("").is_err());

        let hist_form = build_record_search_history_form("成绩单").expect("history form");
        assert_eq!(hist_form[0], ("keyword".to_owned(), "成绩单".to_owned()));
        assert!(build_record_search_history_form("   ").is_err());
    }

    #[test]
    fn parses_self_liked_app_ids_strings_and_objects() {
        let body = r#"{
            "result": "success",
            "object": [
                "APP-1",
                {"yyfwid": "APP-2", "yyfwmc": "选课系统"},
                "APP-1"
            ]
        }"#;
        let ids = parse_self_liked_app_ids(body).expect("liked app ids");
        assert_eq!(ids, vec!["APP-1".to_owned(), "APP-2".to_owned()]);
    }

    #[test]
    fn parses_recommended_and_hot_apps_lists() {
        let body = r#"{
            "result": "success",
            "object": [
                {"yyfwid": "REC-1", "yyfwmc": "网络学堂", "fzbm": "信息化技术中心"},
                {"yyfwid": "HOT-2", "yyfwmc": "教务选课", "fzbm": "教务处"}
            ]
        }"#;
        let apps = parse_portal_apps_list(body).expect("hot apps");
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].yyfw_id, "REC-1");
        assert_eq!(apps[0].department_name.as_deref(), Some("信息化技术中心"));
        assert_eq!(apps[1].name, "教务选课");
    }

    #[test]
    fn builds_extended_app_list_query_and_filter_scope_json() {
        let query = PortalAppListQuery {
            category_codes: vec!["10".to_owned(), "20".to_owned()],
            department_codes: vec!["0001".to_owned()],
            subcategory_codes: vec!["1001".to_owned()],
            role_code: Some("xs".to_owned()),
            keyword: None,
            current_page: 3,
            page_size: None,
            order: Some("rmpx".to_owned()),
        };
        let raw = build_app_list_query_json_ext(&query).expect("ext query");
        let parsed: Value = serde_json::from_str(&raw).expect("valid json");
        assert_eq!(parsed["ywlbmArray"], json!(["10", "20"]));
        assert_eq!(parsed["fzbmmArray"], json!(["0001"]));
        assert_eq!(parsed["fwejflmArray"], json!(["1001"]));
        assert_eq!(parsed["jsm"], "xs");
        assert_eq!(parsed["currentPage"], 3);
        assert_eq!(parsed["order"], "rmpx");
        assert!(parsed.get("pageSize").is_none());

        let alpha = PortalAppListQuery {
            order: Some("szmpx".to_owned()),
            ..Default::default()
        };
        let alpha_val: Value =
            serde_json::from_str(&build_app_list_query_json_ext(&alpha).expect("alpha"))
                .expect("json");
        assert_eq!(alpha_val["order"], "szmpx");
        assert_eq!(alpha_val["currentPage"], 1);

        let bad_order = PortalAppListQuery {
            order: Some("invalid_sort".to_owned()),
            ..Default::default()
        };
        assert!(matches!(
            build_app_list_query_json_ext(&bad_order),
            Err(InfoPortalAppsError::InvalidInput { field: "order", .. })
        ));

        let scope = build_app_filter_scope_json(&["10"], &["0001"], &["1001"], Some("jg"))
            .expect("filter scope");
        let scope_val: Value = serde_json::from_str(&scope).expect("scope json");
        assert_eq!(scope_val["ywlbmArray"], json!(["10"]));
        assert_eq!(scope_val["fzbmmArray"], json!(["0001"]));
        assert_eq!(scope_val["fwejflmArray"], json!(["1001"]));
        assert_eq!(scope_val["jsm"], "jg");
    }

    #[test]
    fn builds_hot_apps_and_dept_hot_apps_forms_with_tjlxm() {
        let student_hot = build_hot_apps_form(PORTAL_HOT_APP_TYPE_STUDENT).expect("student hot");
        assert_eq!(student_hot, vec![("tjlxm".to_owned(), "11".to_owned())]);

        let staff_hot = build_hot_apps_form(PORTAL_HOT_APP_TYPE_STAFF).expect("staff hot");
        assert_eq!(staff_hot, vec![("tjlxm".to_owned(), "10".to_owned())]);
        assert!(build_hot_apps_form("").is_err());

        let dept_default = build_dept_hot_apps_form("0101").expect("dept default");
        assert_eq!(
            dept_default,
            vec![
                ("dwnm".to_owned(), "0101".to_owned()),
                ("fzbm".to_owned(), "0101".to_owned()),
                ("tjlxm".to_owned(), "11".to_owned()),
            ]
        );

        let dept_staff =
            build_dept_hot_apps_form_with_type("0101", PORTAL_HOT_APP_TYPE_STAFF).expect("staff");
        assert_eq!(dept_staff[2], ("tjlxm".to_owned(), "10".to_owned()));
    }

    #[test]
    fn builds_common_apps_category_and_detail_paths() {
        assert_eq!(
            build_common_apps_category_path("xsAll").expect("xsAll"),
            "/b/yyfw/vyyfwxx/info/portal_fg/common/getCyAppList/xsAll"
        );
        assert_eq!(
            build_common_apps_category_path("130").expect("130"),
            "/b/yyfw/vyyfwxx/info/portal_fg/common/getCyAppList/130"
        );
        assert!(build_common_apps_category_path("../bad").is_err());

        assert_eq!(
            build_app_detail_info_path("YYFW_42").expect("detail path"),
            "/f/info/portal_fg/teacher/yyfwxxappinfo?yyfwid=YYFW_42"
        );
        assert!(build_app_detail_info_path("").is_err());
    }

    #[test]
    fn parses_portal_app_size_variants() {
        assert_eq!(
            parse_portal_app_size(r#"{"result":"success","object":128}"#).expect("num"),
            128
        );
        assert_eq!(
            parse_portal_app_size(r#"{"result":"success","object":"42"}"#).expect("str"),
            42
        );
        assert_eq!(
            parse_portal_app_size(r#"{"result":"success","object":{"totalCount":77}}"#)
                .expect("obj"),
            77
        );
        assert_eq!(
            parse_portal_app_size(r#"{"result":"nologin"}"#),
            Err(InfoPortalAppsError::LoginRequired)
        );
        assert!(matches!(
            parse_portal_app_size(r#"{"result":"success","object":{"foo":"bar"}}"#),
            Err(InfoPortalAppsError::MalformedPayload { .. })
        ));
    }

    #[test]
    fn parses_portal_app_detail_info_and_xgwj_attachments() {
        let html = r#"
            <!DOCTYPE html>
            <html>
              <head><title>网络学堂</title></head>
              <body>
                <h2 class="yyfwmc">网络学堂</h2>
                <div class="yyfwjj">
                  <p>清华大学在线教学综合平台，支持课程资料、作业提交与成绩查询。</p>
                  <p>面向全校师生开放。</p>
                </div>
                <table>
                  <tr><th>负责部门</th><td>信息化技术中心</td></tr>
                  <tr><th>联系电话</th><td>62784859</td></tr>
                </table>
                <div class="xgwj">
                  <ul>
                    <li><a href="/download/manual.pdf?id=1&amp;v=2">使用手册.pdf</a></li>
                    <li><a href="/download/faq.docx" title="常见问题解答"></a></li>
                    <li><a href="/download/manual.pdf?id=1&amp;v=2">使用手册.pdf</a></li>
                    <li><a href="javascript:void(0)">忽略链接</a></li>
                  </ul>
                </div>
              </body>
            </html>
        "#;
        let detail = parse_portal_app_detail_info("APP_WLXT", html).expect("detail html");
        assert_eq!(detail.yyfw_id, "APP_WLXT");
        assert_eq!(detail.name.as_deref(), Some("网络学堂"));
        assert_eq!(
            detail.description.as_deref(),
            Some("清华大学在线教学综合平台，支持课程资料、作业提交与成绩查询。\n面向全校师生开放。")
        );
        assert_eq!(detail.department_name.as_deref(), Some("信息化技术中心"));
        assert_eq!(detail.contact_phone.as_deref(), Some("62784859"));
        assert_eq!(
            detail.attachments,
            vec![
                PortalAppAttachment {
                    title: "使用手册.pdf".to_owned(),
                    url: "/download/manual.pdf?id=1&v=2".to_owned(),
                },
                PortalAppAttachment {
                    title: "常见问题解答".to_owned(),
                    url: "/download/faq.docx".to_owned(),
                },
            ]
        );

        let login_html = "<html><body>统一身份认证 id.tsinghua.edu.cn</body></html>";
        assert_eq!(
            parse_portal_app_detail_info("APP_WLXT", login_html),
            Err(InfoPortalAppsError::HtmlLoginPage)
        );
    }

    #[test]
    fn parses_portal_check_login_variants() {
        assert!(parse_portal_check_login("true").expect("plain true"));
        assert!(!parse_portal_check_login("false").expect("plain false"));
        assert!(parse_portal_check_login(r#"{"result":"success","object":true}"#).expect("obj true"));
        assert!(!parse_portal_check_login(r#"{"result":"success","object":false}"#).expect("obj false"));
        assert!(parse_portal_check_login(r#"{"result":"success","object":{"isLogin":"1"}}"#).expect("nested true"));
        assert!(!parse_portal_check_login(r#"{"result":"nologin"}"#).expect("nologin"));
        assert!(
            !parse_portal_check_login("<html><body>id.tsinghua.edu.cn 统一身份认证</body></html>")
                .expect("login html returns false")
        );
    }

    #[test]
    fn parses_enriched_portal_app_entry_fields_and_serde_compat() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "yyfwid": "APP_99",
                    "yyfwmc": "成绩查询",
                    "yyfwmcen": "Grade Inquiry",
                    "ywlbmc": "教学服务",
                    "fwejflm": "1002",
                    "fwejlbmc": "成绩与学籍",
                    "fzbmmc": "教务处",
                    "sbsp": "PC,手机",
                    "svg": "icon-grade-01",
                    "sfsc": "1"
                }
            ]
        }"#;
        let apps = parse_portal_apps_list(body).expect("enriched apps");
        assert_eq!(apps.len(), 1);
        let app = &apps[0];
        assert_eq!(app.device_support.as_deref(), Some("PC,手机"));
        assert_eq!(app.icon_id.as_deref(), Some("icon-grade-01"));
        assert_eq!(app.subcategory_code.as_deref(), Some("1002"));
        assert_eq!(app.subcategory_name.as_deref(), Some("成绩与学籍"));
        assert_eq!(app.english_name.as_deref(), Some("Grade Inquiry"));
        assert_eq!(app.name_en.as_deref(), Some("Grade Inquiry"));
        assert!(app.mobile_friendly);

        // Backward compatibility: deserialize old JSON without the new fields.
        let legacy_json = r#"{
            "yyfw_id": "OLD_1",
            "name": "旧版应用",
            "name_en": null,
            "category_name": null,
            "subcategory_name": null,
            "department_name": null,
            "target_url": null,
            "mobile_friendly": false,
            "is_favorited": false,
            "roaming_path": "/f/info/portal_fg/common/roamingToApp?yyfwid=OLD_1"
        }"#;
        let decoded: PortalAppEntry =
            serde_json::from_str(legacy_json).expect("legacy json should deserialize");
        assert_eq!(decoded.yyfw_id, "OLD_1");
        assert_eq!(decoded.device_support, None);
        assert_eq!(decoded.icon_id, None);
        assert_eq!(decoded.subcategory_code, None);
        assert_eq!(decoded.english_name, None);
    }

    #[test]
    fn parses_subcategories_with_fwejflm_and_wrapped_rows() {
        let body = r#"{
            "result": "success",
            "object": {
                "dataList": [
                    {"fwejflm": "1001", "fwejlbmc": "选课管理"},
                    {"fwejflm": "1002", "fwejlbmc": "成绩管理"}
                ]
            }
        }"#;
        let subs = parse_portal_app_subcategories(body).expect("fwejflm subcategories");
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0].code, "1001");
        assert_eq!(subs[0].name, "选课管理");
    }
}
