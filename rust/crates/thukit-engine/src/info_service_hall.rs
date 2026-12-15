//! Tsinghua INFO 师生综合服务大厅 (`/b/service/yzs_sxb/*`), portal app
//! description (`getYyfwjs`), user search history (`getSearchData`), and
//! app filter tree (`getYwlbAndFzbm?sbsp=p`) protocol definitions, request
//! builders, URL helpers, and strict response parsers.
//!
//! This module is intentionally transport-free and side-effect-free: callers
//! execute HTTP requests over their authenticated `InfoSession` (with `_csrf`)
//! and pass raw response bodies into the parsers here. Login pages, malformed
//! payloads, and server business failures are surfaced as explicit errors.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::info_session::InfoSessionAdapter;
use crate::session::SessionCoordinator;

// ---------------------------------------------------------------------------
// Endpoint path & URL constants
// ---------------------------------------------------------------------------

/// Service hall summary counts (`xsSum`, `xmSum`, `fwlSum`).
pub const SERVICE_HALL_COUNT_PATH: &str = "/b/service/yzs_sxb/queryServiceCount";

/// Paginated & filterable service hall catalog list.
pub const SERVICE_HALL_LIST_PATH: &str = "/b/service/yzs_sxb/queryServiceList";

/// Filter dictionary codes (roles, business types, handling modes, departments).
pub const SERVICE_HALL_INIT_CODE_PATH: &str = "/b/service/yzs_sxb/queryServiceInitCode";

/// Common/frequently used service hall items.
pub const SERVICE_HALL_COMMON_LIST_PATH: &str = "/b/service/yzs_sxb/queryCommonServiceList";

/// User's favorited service hall items.
pub const SERVICE_HALL_FAVORITES_LIST_PATH: &str = "/b/service/yzs_sxb/queryFavoritesServiceList";

/// Service hall search autocomplete tips endpoint (`POST wd={query}`).
pub const SERVICE_HALL_SEARCH_TIP_PATH: &str = "/b/service/searchtip";

/// Service hall full-text search endpoint (`POST ?wd={keyword}`).
pub const SERVICE_HALL_SEARCH_PATH: &str = "/b/service/search";

/// Service hall structured guide detail endpoint (`POST sxid={sxid}`).
pub const SERVICE_HALL_DETAIL_API_PATH: &str = "/b/service/yzs_sxb/getYfbDetail";

/// Add a service hall item to favorites (`POST /{sxid}`).
pub const SERVICE_HALL_ADD_FAVORITE_PREFIX: &str = "/b/service/yzs_sxb/addFavorite";

/// Remove a service hall item from favorites (`POST /{sxid}`).
pub const SERVICE_HALL_DEL_FAVORITE_PREFIX: &str = "/b/service/yzs_sxb/delFavorite";

/// Download an INFO portal file attachment (`GET /{wjid}`).
pub const SERVICE_HALL_FILE_DOWNLOAD_PREFIX: &str = "/b/info/wj/download";

/// Preview an INFO portal file attachment in a new window (`GET ?fileId={wjid}`).
pub const SERVICE_HALL_FILE_PREVIEW_PATH: &str = "/f/wj/openNewWindow";

/// Submit user feedback for a service hall item (`POST` form: `sxid`, `fknr`, `fkbc`).
pub const SERVICE_HALL_FEEDBACK_PATH: &str = "/b/service/Yzs_log_sxfk/add";

/// Record a service hall detail page view log (`POST` form: `sxid`, `url`, `reqtype`).
pub const SERVICE_HALL_DETAIL_LOG_PATH: &str = "/b/service/yzs_sxb/addDetailLog";

/// Resolve department short/full name by unit code (`POST /{dwh}`).
pub const SERVICE_HALL_DEPT_NAME_PREFIX: &str = "/b/service/yzs_sxb/queryDwmc";

/// Service hall responsible department list endpoint.
pub const SERVICE_HALL_DEP_LIST_PATH: &str = "/b/service/yzs_sxb/queryServiceDepList";

/// Service hall notices index endpoint (`GET ?lmid=LM_XJ_SSZHFWDTTZ`).
pub const SERVICE_HALL_NOTICES_PATH: &str = "/b/info/xxfb_fg/xnzx/getindex";

/// Column ID for 师生综合服务大厅 notices.
pub const SERVICE_HALL_NOTICES_LMID: &str = "LM_XJ_SSZHFWDTTZ";

/// Portal app description endpoint (`GET ?yyfwid={yyfwid}`).
pub const PORTAL_APP_DESCRIPTION_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwjs";

/// Portal online application redirect endpoint (`GET ?yyfwid={yyfwid}&machine=p`).
pub const PORTAL_ONLINE_APP_REDIRECT_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/onlineAppRedirect";

/// User's recent portal search history endpoint (`GET`).
pub const PORTAL_SEARCH_HISTORY_PATH: &str = "/b/usersearch_fg/user_search_records/getSearchData";

/// Portal app category & responsible department filter tree (`GET ?sbsp=p`).
pub const PORTAL_APP_FILTER_TREE_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/getYwlbAndFzbm";

/// Canonical detail page prefix for a service hall item (`sxid`).
pub const SERVICE_HALL_DETAIL_URL_PREFIX: &str = "https://info.tsinghua.edu.cn/f/service/detail/";

const MAX_RESPONSE_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_PAGE_SIZE: u32 = 200;
const MAX_KEYWORD_CHARS: usize = 256;
const MAX_ID_CHARS: usize = 128;
const MAX_FEEDBACK_COMMENT_CHARS: usize = 200;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Errors produced while validating inputs or parsing INFO service hall,
/// search history, or filter tree responses.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InfoServiceHallError {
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

    #[error("INFO service hall returned a business failure: {message}")]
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

    #[error("INFO service hall session request failed: {message}")]
    Session { message: String },
}

// ---------------------------------------------------------------------------
// Typed DTOs
// ---------------------------------------------------------------------------

/// Aggregate counts from `/b/service/yzs_sxb/queryServiceCount`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallCount {
    /// Online-capable service items (`xsSum`).
    pub online_count: u64,
    /// Total cataloged service items (`xmSum`).
    pub total_items: u64,
    /// Cumulative service visit count (`fwlSum`).
    pub total_views: u64,
}

/// Filter & pagination parameters for `/b/service/yzs_sxb/queryServiceList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallQuery {
    pub current_page: u32,
    pub per_page_num: u32,
    pub keyword: Option<String>,
    pub role_code: Option<String>,
    pub business_type_code: Option<String>,
    pub handling_mode_code: Option<String>,
    pub department_code: Option<String>,
    pub order_by: Option<String>,
}

impl Default for InfoServiceHallQuery {
    fn default() -> Self {
        Self {
            current_page: 1,
            per_page_num: 10,
            keyword: None,
            role_code: None,
            business_type_code: None,
            handling_mode_code: None,
            department_code: None,
            order_by: None,
        }
    }
}

/// Structured service counter / window badge parsed from `ckmc`
/// (e.g. `"窗口服务区&amp;C5&amp;"` -> `{ area: "窗口服务区", window_code: Some("C5") }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceHallWindowBadge {
    pub area: String,
    #[serde(default)]
    pub window_code: Option<String>,
}

/// Handling availability status parsed from upstream `blzt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceHallHandlingStatus {
    /// `"1"` — Guide only (仅指南).
    GuideOnly,
    /// `"2"` — Entry disabled / temporarily unavailable (入口禁用).
    EntryDisabled,
    /// `"3"` — Available for immediate handling (可立即办理).
    Available,
    /// Any other non-empty raw status code.
    Unknown(String),
}

impl ServiceHallHandlingStatus {
    /// Parses upstream `blzt` code into a typed handling status.
    pub fn from_blzt(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
            return None;
        }
        Some(match trimmed {
            "1" => Self::GuideOnly,
            "2" => Self::EntryDisabled,
            "3" => Self::Available,
            other => Self::Unknown(other.to_owned()),
        })
    }

    /// Returns the raw upstream `blzt` code string.
    pub fn as_code(&self) -> &str {
        match self {
            Self::GuideOnly => "1",
            Self::EntryDisabled => "2",
            Self::Available => "3",
            Self::Unknown(code) => code.as_str(),
        }
    }
}

/// One service item in 师生综合服务大厅 (`queryServiceList`,
/// `queryCommonServiceList`, `queryFavoritesServiceList`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallItem {
    /// Service item ID (`sxid`).
    pub sxid: String,
    /// Secondary record ID (`id`) when present.
    pub id: Option<String>,
    /// Service catalog code (`sxbh`), e.g. `L0252ZN007`.
    pub code: Option<String>,
    /// Service title (`sxmc`).
    pub name: String,
    /// Optional English title (`sxywmc`).
    pub english_name: Option<String>,
    /// Responsible department short name (`dwjc`).
    pub department: Option<String>,
    /// Handling mode label (`blxsmc`), e.g. `线上申请、线下办理`.
    pub handling_mode: Option<String>,
    /// Parsed user role codes split from `yhlbm` (e.g. `["01", "02"]`).
    pub user_roles: Vec<String>,
    /// Raw `yhlbm` string when present.
    pub raw_user_role_codes: Option<String>,
    /// View / usage count (`fwl`).
    pub views: u64,
    /// Linked portal application ID (`yyfwid`) when present.
    pub app_id: Option<String>,
    /// Service window / counter location (`ckmc`), HTML-unescaped.
    pub window_location: Option<String>,
    /// Structured window badges parsed from `ckmc` (e.g. `窗口服务区&amp;C5&amp;`).
    #[serde(default)]
    pub window_badges: Vec<ServiceHallWindowBadge>,
    /// Handling status code (`blzt`), e.g. `"3"`.
    pub status: Option<String>,
    /// Typed handling availability status parsed from `blzt`.
    #[serde(default)]
    pub handling_status: Option<ServiceHallHandlingStatus>,
    /// Canonical read-only detail page URL (`https://info.tsinghua.edu.cn/f/service/detail/{sxid}`).
    pub detail_url: String,
}

/// Paginated response from `/b/service/yzs_sxb/queryServiceList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallPage {
    pub current_page: u32,
    pub per_page: u32,
    pub total_rows: u64,
    pub total_pages: u32,
    pub items: Vec<InfoServiceHallItem>,
}

/// One dictionary code/name option from `/b/service/yzs_sxb/queryServiceInitCode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallCodeOption {
    pub code: String,
    pub name: String,
}

/// Filter dictionaries from `/b/service/yzs_sxb/queryServiceInitCode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallInitCodes {
    /// User role options (`yhlbm`).
    pub roles: Vec<InfoServiceHallCodeOption>,
    /// Business type options (`ywlbm`).
    pub business_types: Vec<InfoServiceHallCodeOption>,
    /// Handling mode options (`blxsm`).
    pub handling_modes: Vec<InfoServiceHallCodeOption>,
    /// Responsible department options (`fzdwm`).
    pub departments: Vec<InfoServiceHallCodeOption>,
}

/// Application description from
/// `GET /b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwjs?yyfwid={yyfwid}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPortalAppDescription {
    pub app_id: String,
    pub name: Option<String>,
    pub description: String,
    pub department: Option<String>,
    pub contact: Option<String>,
}

/// One detailed record in the user's portal search history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPortalSearchHistoryEntry {
    pub keyword: String,
    pub id: Option<String>,
    pub search_time: Option<String>,
    pub search_type: Option<String>,
}

/// User's recent portal search history from
/// `GET /b/usersearch_fg/user_search_records/getSearchData`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPortalSearchHistory {
    pub recent_queries: Vec<String>,
    pub popular_queries: Vec<String>,
    pub entries: Vec<InfoPortalSearchHistoryEntry>,
}

/// Node in the portal app category / responsible department filter tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPortalFilterTreeNode {
    pub code: String,
    pub name: String,
    pub parent_code: Option<String>,
    pub children: Vec<InfoPortalFilterTreeNode>,
}

/// Category & responsible department filter tree from
/// `GET /b/yyfw/vyyfwxx/info/portal_fg/common/getYwlbAndFzbm?sbsp=p`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoPortalFilterTree {
    pub categories: Vec<InfoPortalFilterTreeNode>,
    pub departments: Vec<InfoPortalFilterTreeNode>,
}

// ---------------------------------------------------------------------------
// URL & request builders
// ---------------------------------------------------------------------------

/// Builds the validated canonical detail URL for a service hall item (`sxid`):
/// `https://info.tsinghua.edu.cn/f/service/detail/{sxid}`.
pub fn info_service_hall_detail_url(sxid: &str) -> Result<String, InfoServiceHallError> {
    let clean = validate_identifier(sxid, "sxid")?;
    Ok(format!("{SERVICE_HALL_DETAIL_URL_PREFIX}{clean}"))
}

/// Validates `yyfwid` and returns the query pairs for `getYyfwjs`.
pub fn build_app_description_query(
    yyfw_id: &str,
) -> Result<Vec<(String, String)>, InfoServiceHallError> {
    let clean = validate_identifier(yyfw_id, "yyfwid")?;
    Ok(vec![("yyfwid".to_owned(), clean)])
}

/// Validates `yyfwid` and returns the query pairs for
/// `onlineAppRedirect?yyfwid={yyfwid}&machine=p`.
pub fn build_online_app_redirect_query(
    yyfw_id: &str,
) -> Result<Vec<(String, String)>, InfoServiceHallError> {
    let clean = validate_identifier(yyfw_id, "yyfwid")?;
    Ok(vec![
        ("yyfwid".to_owned(), clean),
        ("machine".to_owned(), "p".to_owned()),
    ])
}

/// Validates optional `yhlbm` and builds form parameters for
/// `/b/service/yzs_sxb/queryServiceInitCode`.
pub fn build_service_init_code_form(
    role_code: Option<&str>,
) -> Result<Vec<(String, String)>, InfoServiceHallError> {
    let mut form = Vec::new();
    if let Some(role) = validate_optional_code(role_code, "yhlbm")? {
        form.push(("yhlbm".to_owned(), role));
    }
    Ok(form)
}

/// Validates a search-tips query (`wd`). Empty string is allowed so callers
/// can fetch default hot queries (`djcs`), recent searches (`zjss`), and
/// common services (`cyfw`).
pub fn validate_search_tips_query(query: &str) -> Result<&str, InfoServiceHallError> {
    let trimmed = query.trim();
    if trimmed.chars().count() > MAX_KEYWORD_CHARS {
        return Err(InfoServiceHallError::InvalidInput {
            field: "query",
            detail: "exceeds maximum length",
        });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(InfoServiceHallError::InvalidInput {
            field: "query",
            detail: "contains control characters",
        });
    }
    Ok(trimmed)
}

/// Validates and builds `(form, query)` pairs for `POST /b/service/search?wd={encoded}`.
///
/// Matches live `search.js` where `wd` is sent in the URL query string and
/// pagination (`page`, `rows`) is sent in the form body.
pub fn build_service_search_request(
    keyword: &str,
    page: u32,
    per_page: u32,
) -> Result<(Vec<(String, String)>, Vec<(String, String)>), InfoServiceHallError> {
    let trimmed = validate_optional_text(Some(keyword), "keyword")?.ok_or(
        InfoServiceHallError::InvalidInput {
            field: "keyword",
            detail: "must not be empty",
        },
    )?;
    if page == 0 {
        return Err(InfoServiceHallError::InvalidInput {
            field: "page",
            detail: "must be at least 1",
        });
    }
    let rows = per_page.clamp(1, MAX_PAGE_SIZE);
    let form = vec![
        ("page".to_owned(), page.to_string()),
        ("rows".to_owned(), rows.to_string()),
    ];
    let query = vec![("wd".to_owned(), trimmed)];
    Ok((form, query))
}

/// Returns the canonical query pairs for `getYwlbAndFzbm?sbsp=p`.
pub fn build_filter_tree_query() -> Vec<(&'static str, &'static str)> {
    vec![("sbsp", "p")]
}

/// Validates and builds form parameters for `/b/service/yzs_sxb/queryServiceList`.
///
/// Live upstream `queryServiceList` expects `page`, `rows`, `yhlbm`, `ywlbm`,
/// `blxsm`, `fzdwm`, and `sidx` (`"sxbh"` default or `"fwl"` for hot sort).
/// Keyword searches must use [`search_service_hall`] (`/b/service/search?wd=...`).
pub fn build_service_list_form(
    query: &InfoServiceHallQuery,
) -> Result<Vec<(String, String)>, InfoServiceHallError> {
    if query.current_page == 0 {
        return Err(InfoServiceHallError::InvalidInput {
            field: "current_page",
            detail: "current_page must be at least 1",
        });
    }
    if query.per_page_num == 0 || query.per_page_num > MAX_PAGE_SIZE {
        return Err(InfoServiceHallError::InvalidInput {
            field: "per_page_num",
            detail: "per_page_num must be between 1 and 200",
        });
    }

    let mut form = vec![
        ("page".to_owned(), query.current_page.to_string()),
        ("rows".to_owned(), query.per_page_num.to_string()),
    ];

    if let Some(role) = validate_optional_code(query.role_code.as_deref(), "yhlbm")? {
        form.push(("yhlbm".to_owned(), role));
    }
    if let Some(biz) = validate_optional_code(query.business_type_code.as_deref(), "ywlbm")? {
        form.push(("ywlbm".to_owned(), biz));
    }
    if let Some(mode) = validate_optional_code(query.handling_mode_code.as_deref(), "blxsm")? {
        form.push(("blxsm".to_owned(), mode));
    }
    if let Some(dept) = validate_optional_code(query.department_code.as_deref(), "fzdwm")? {
        form.push(("fzdwm".to_owned(), dept));
    }
    let sidx = match validate_optional_code(query.order_by.as_deref(), "sidx")? {
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "fwl" | "hot" | "views" | "fwl_desc" => "fwl".to_owned(),
            "sxbh" | "default" | "preset" => "sxbh".to_owned(),
            _ => raw,
        },
        None => "sxbh".to_owned(),
    };
    form.push(("sidx".to_owned(), sidx));

    Ok(form)
}

// ---------------------------------------------------------------------------
// Response parsers
// ---------------------------------------------------------------------------

/// Parses `/b/service/yzs_sxb/queryServiceCount`.
///
/// Expected live JSON shape:
/// `{"result":"success","msg":null,"object":{"xsSum":207,"xmSum":951,"fwlSum":30277}}`
pub fn parse_service_count(body: &str) -> Result<InfoServiceHallCount, InfoServiceHallError> {
    const CONTEXT: &str = "service_hall_count";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let obj = root
        .as_object()
        .ok_or_else(|| malformed(CONTEXT, "expected JSON object"))?;

    let online_count = first_u64_field(obj, &["xsSum", "onlineCount", "online_count"])
        .ok_or_else(|| malformed(CONTEXT, "missing xsSum"))?;
    let total_items = first_u64_field(obj, &["xmSum", "totalItems", "total_items"])
        .ok_or_else(|| malformed(CONTEXT, "missing xmSum"))?;
    let total_views = first_u64_field(obj, &["fwlSum", "totalViews", "total_views"])
        .ok_or_else(|| malformed(CONTEXT, "missing fwlSum"))?;

    Ok(InfoServiceHallCount {
        online_count,
        total_items,
        total_views,
    })
}

/// Parses `/b/service/yzs_sxb/queryServiceList`.
///
/// Expected live JSON shape:
/// `{"result":"success","msg":null,"object":{"perPageNum":10,"totalRows":538,"totalPages":54,"currentPage":1,"resultList":[...]}}`
pub fn parse_service_list(body: &str) -> Result<InfoServiceHallPage, InfoServiceHallError> {
    const CONTEXT: &str = "service_hall_list";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let obj = root
        .as_object()
        .ok_or_else(|| malformed(CONTEXT, "expected JSON object"))?;

    let raw_items = first_array_field(obj, &["resultList", "resultsList", "list", "rows", "items"])
        .ok_or_else(|| malformed(CONTEXT, "missing resultList array"))?;

    let mut items = Vec::with_capacity(raw_items.len());
    for entry in raw_items {
        items.push(parse_service_item_value(entry, CONTEXT)?);
    }

    let current_page = first_u64_field(obj, &["currentPage", "pageNo", "page"])
        .unwrap_or(1)
        .min(u32::MAX as u64) as u32;
    let per_page = first_u64_field(obj, &["perPageNum", "pageSize", "perPage"])
        .unwrap_or(items.len() as u64)
        .min(u32::MAX as u64) as u32;
    let total_rows = first_u64_field(obj, &["totalRows", "totalCount", "total", "recordsTotal"])
        .unwrap_or(items.len() as u64);
    let total_pages = first_u64_field(obj, &["totalPages", "pageCount"])
        .unwrap_or_else(|| {
            if per_page == 0 {
                if total_rows == 0 { 0 } else { 1 }
            } else {
                total_rows.div_ceil(per_page as u64)
            }
        })
        .min(u32::MAX as u64) as u32;

    Ok(InfoServiceHallPage {
        current_page,
        per_page,
        total_rows,
        total_pages,
        items,
    })
}

/// Parses `/b/service/yzs_sxb/queryCommonServiceList` and
/// `/b/service/yzs_sxb/queryFavoritesServiceList`.
pub fn parse_service_items_list(
    body: &str,
) -> Result<Vec<InfoServiceHallItem>, InfoServiceHallError> {
    const CONTEXT: &str = "service_hall_items_list";
    let root = parse_info_json_payload(body, CONTEXT)?;

    let raw_items = match &root {
        Value::Array(arr) => arr.as_slice(),
        Value::Object(obj) => first_array_field(
            obj,
            &[
                "resultList",
                "resultsList",
                "list",
                "dataList",
                "rows",
                "items",
            ],
        )
        .ok_or_else(|| malformed(CONTEXT, "expected array or object containing item list"))?,
        Value::Null => return Ok(Vec::new()),
        _ => return Err(malformed(CONTEXT, "expected JSON array or object")),
    };

    let mut items = Vec::with_capacity(raw_items.len());
    for entry in raw_items {
        items.push(parse_service_item_value(entry, CONTEXT)?);
    }
    Ok(items)
}

/// Parses `/b/service/yzs_sxb/queryServiceInitCode`.
pub fn parse_service_init_codes(
    body: &str,
) -> Result<InfoServiceHallInitCodes, InfoServiceHallError> {
    const CONTEXT: &str = "service_hall_init_codes";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let obj = root
        .as_object()
        .ok_or_else(|| malformed(CONTEXT, "expected JSON object"))?;

    let raw_roles = first_array_field(
        obj,
        &["yhlbList", "yhlb", "yhlbmList", "roleList", "roles"],
    );
    let raw_business_types = first_array_field(
        obj,
        &[
            "ywlbList",
            "ywlb",
            "ywlbmList",
            "businessTypeList",
            "businessTypes",
            "categories",
        ],
    );
    let raw_handling_modes = first_array_field(
        obj,
        &[
            "xsList",
            "blxsList",
            "blxs",
            "blxsmList",
            "handlingModeList",
            "handlingModes",
        ],
    );
    let raw_departments = first_array_field(
        obj,
        &[
            "fzdwList",
            "fzdw",
            "fzdwmList",
            "dwList",
            "fzbmList",
            "fzbm",
            "departmentList",
            "departments",
        ],
    );

    if raw_roles.is_none()
        && raw_business_types.is_none()
        && raw_handling_modes.is_none()
        && raw_departments.is_none()
    {
        return Err(malformed(
            CONTEXT,
            "missing all filter code lists (yhlb/ywlb/blxs/fzdw)",
        ));
    }

    Ok(InfoServiceHallInitCodes {
        roles: parse_code_options(raw_roles, CONTEXT)?,
        business_types: parse_code_options(raw_business_types, CONTEXT)?,
        handling_modes: parse_code_options(raw_handling_modes, CONTEXT)?,
        departments: parse_code_options(raw_departments, CONTEXT)?,
    })
}

/// Parses `GET /b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwjs?yyfwid={yyfwid}`.
pub fn parse_portal_app_description(
    yyfw_id: &str,
    body: &str,
) -> Result<InfoPortalAppDescription, InfoServiceHallError> {
    const CONTEXT: &str = "portal_app_description";
    let fallback_id = validate_identifier(yyfw_id, "yyfwid")?;
    let root = parse_info_json_payload(body, CONTEXT)?;

    match root {
        Value::String(text) => Ok(InfoPortalAppDescription {
            app_id: fallback_id,
            name: None,
            description: decode_basic_html_entities(text.trim()),
            department: None,
            contact: None,
        }),
        Value::Null => Ok(InfoPortalAppDescription {
            app_id: fallback_id,
            name: None,
            description: String::new(),
            department: None,
            contact: None,
        }),
        Value::Array(arr) => {
            if let Some(first) = arr.into_iter().next() {
                match first {
                    Value::String(text) => Ok(InfoPortalAppDescription {
                        app_id: fallback_id,
                        name: None,
                        description: decode_basic_html_entities(text.trim()),
                        department: None,
                        contact: None,
                    }),
                    Value::Object(obj) => {
                        let app_id = first_string_field(&obj, &["yyfwid", "yyfwId", "id", "appId"])
                            .unwrap_or(fallback_id);
                        let name = first_string_field(&obj, &["yyfwmc", "fwmc", "mc", "name", "title"])
                            .map(|s| decode_basic_html_entities(&s));
                        let description = first_string_field(
                            &obj,
                            &[
                                "yyfwjs",
                                "fwjs",
                                "js",
                                "yyjs",
                                "description",
                                "desc",
                                "content",
                                "remark",
                            ],
                        )
                        .map(|s| decode_basic_html_entities(&s))
                        .unwrap_or_default();
                        let department =
                            first_string_field(&obj, &["fzbmmc", "dwmc", "dwjc", "department"])
                                .map(|s| decode_basic_html_entities(&s));
                        let contact =
                            first_string_field(&obj, &["lxdh", "lxfs", "contact", "phone"]);
                        Ok(InfoPortalAppDescription {
                            app_id,
                            name,
                            description,
                            department,
                            contact,
                        })
                    }
                    _ => Ok(InfoPortalAppDescription {
                        app_id: fallback_id,
                        name: None,
                        description: String::new(),
                        department: None,
                        contact: None,
                    }),
                }
            } else {
                Ok(InfoPortalAppDescription {
                    app_id: fallback_id,
                    name: None,
                    description: String::new(),
                    department: None,
                    contact: None,
                })
            }
        }
        Value::Object(obj) => {
            let app_id = first_string_field(&obj, &["yyfwid", "yyfwId", "id", "appId"])
                .unwrap_or(fallback_id);
            let name = first_string_field(&obj, &["yyfwmc", "fwmc", "mc", "name", "title"])
                .map(|s| decode_basic_html_entities(&s));
            let description = first_string_field(
                &obj,
                &[
                    "yyfwjs",
                    "fwjs",
                    "js",
                    "yyjs",
                    "description",
                    "desc",
                    "content",
                    "remark",
                ],
            )
            .map(|s| decode_basic_html_entities(&s))
            .unwrap_or_default();
            let department = first_string_field(&obj, &["fzbmmc", "dwmc", "dwjc", "department"])
                .map(|s| decode_basic_html_entities(&s));
            let contact = first_string_field(&obj, &["lxdh", "lxfs", "contact", "phone"]);

            Ok(InfoPortalAppDescription {
                app_id,
                name,
                description,
                department,
                contact,
            })
        }
        _ => Err(malformed(CONTEXT, "expected JSON string, null, or object")),
    }
}

/// Parses `GET /b/usersearch_fg/user_search_records/getSearchData`.
pub fn parse_portal_search_history(
    body: &str,
) -> Result<InfoPortalSearchHistory, InfoServiceHallError> {
    const CONTEXT: &str = "portal_search_history";
    let root = parse_info_json_payload(body, CONTEXT)?;

    let mut recent_queries = Vec::new();
    let mut popular_queries = Vec::new();
    let mut entries = Vec::new();
    let mut seen_recent = HashSet::new();
    let mut seen_popular = HashSet::new();

    match &root {
        Value::Array(arr) => {
            collect_search_entries(arr, &mut recent_queries, &mut seen_recent, &mut entries);
        }
        Value::Object(obj) => {
            if let Some(arr) = first_array_field(
                obj,
                &[
                    "historyList",
                    "recentList",
                    "zjss",
                    "zjssList",
                    "searchRecords",
                    "records",
                    "userSearchList",
                    "list",
                    "dataList",
                    "resultList",
                ],
            ) {
                collect_search_entries(arr, &mut recent_queries, &mut seen_recent, &mut entries);
            }

            if let Some(arr) = first_array_field(
                obj,
                &["hotList", "rmss", "rmssList", "popularList", "recommendList"],
            ) {
                collect_search_keywords(arr, &mut popular_queries, &mut seen_popular);
            }
        }
        Value::Null => {}
        _ => return Err(malformed(CONTEXT, "expected JSON array or object")),
    }

    Ok(InfoPortalSearchHistory {
        recent_queries,
        popular_queries,
        entries,
    })
}

/// Parses `GET /b/yyfw/vyyfwxx/info/portal_fg/common/getYwlbAndFzbm?sbsp=p`.
pub fn parse_portal_filter_tree(body: &str) -> Result<InfoPortalFilterTree, InfoServiceHallError> {
    const CONTEXT: &str = "portal_filter_tree";
    let root = parse_info_json_payload(body, CONTEXT)?;
    let obj = root
        .as_object()
        .ok_or_else(|| malformed(CONTEXT, "expected JSON object"))?;

    let raw_categories = first_array_field(
        obj,
        &["ywlbList", "ywlb", "categories", "categoryList", "ywlbTree"],
    );
    let raw_departments = first_array_field(
        obj,
        &[
            "fzbmList",
            "fzbm",
            "departments",
            "departmentList",
            "dwList",
            "fzbmTree",
        ],
    );

    if raw_categories.is_none() && raw_departments.is_none() {
        return Err(malformed(
            CONTEXT,
            "missing both category (ywlbList/ywlb) and department (fzbmList/fzbm) arrays",
        ));
    }

    let categories = match raw_categories {
        Some(arr) => parse_filter_tree_nodes(arr, true, CONTEXT)?,
        None => Vec::new(),
    };
    let departments = match raw_departments {
        Some(arr) => parse_filter_tree_nodes(arr, false, CONTEXT)?,
        None => Vec::new(),
    };

    Ok(InfoPortalFilterTree {
        categories,
        departments,
    })
}

// ---------------------------------------------------------------------------
// Internal parsing & validation helpers
// ---------------------------------------------------------------------------

fn parse_service_item_value(
    value: &Value,
    context: &'static str,
) -> Result<InfoServiceHallItem, InfoServiceHallError> {
    let row = value
        .as_object()
        .ok_or_else(|| malformed(context, "service item must be a JSON object"))?;

    let sxid = first_string_field(row, &["sxid", "id"])
        .ok_or_else(|| malformed(context, "missing sxid"))?;
    let name = first_string_field(row, &["sxmc", "name", "title"])
        .map(|s| decode_basic_html_entities(&s))
        .ok_or_else(|| malformed(context, "missing sxmc"))?;

    let raw_user_role_codes = first_string_field(row, &["yhlbm", "yhlb"]);
    let user_roles = raw_user_role_codes
        .as_deref()
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let detail_url = info_service_hall_detail_url(&sxid)
        .unwrap_or_else(|_| format!("{SERVICE_HALL_DETAIL_URL_PREFIX}{sxid}"));

    let window_location = first_string_field(row, &["ckmc", "windowLocation"])
        .map(|s| decode_basic_html_entities(&s));
    let window_badges = window_location
        .as_deref()
        .map(parse_window_badges)
        .unwrap_or_default();
    let status = first_string_field(row, &["blzt", "status"]);
    let handling_status = status
        .as_deref()
        .and_then(ServiceHallHandlingStatus::from_blzt);

    Ok(InfoServiceHallItem {
        sxid,
        id: first_string_field(row, &["id"]),
        code: first_string_field(row, &["sxbh", "code"]),
        name,
        english_name: first_string_field(row, &["sxywmc", "englishName"])
            .map(|s| decode_basic_html_entities(&s)),
        department: first_string_field(row, &["dwjc", "fzdwmc", "dwmc", "department"])
            .map(|s| decode_basic_html_entities(&s)),
        handling_mode: first_string_field(row, &["blxsmc", "handlingMode"])
            .map(|s| decode_basic_html_entities(&s)),
        user_roles,
        raw_user_role_codes,
        views: first_u64_field(row, &["fwl", "views", "viewCount"]).unwrap_or(0),
        app_id: first_string_field(row, &["yyfwid", "yyfwId", "appId"]),
        window_location,
        window_badges,
        status,
        handling_status,
        detail_url,
    })
}

fn parse_code_options(
    raw: Option<&[Value]>,
    context: &'static str,
) -> Result<Vec<InfoServiceHallCodeOption>, InfoServiceHallError> {
    let Some(items) = raw else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(items.len());
    let mut seen = HashSet::new();
    for item in items {
        let row = item
            .as_object()
            .ok_or_else(|| malformed(context, "code option must be a JSON object"))?;
        let code = first_string_field(
            row,
            &[
                "dm", "code", "id", "yhlbm", "ywlbm", "blxsm", "fzdwm", "fzbmm", "dwbh", "value",
            ],
        )
        .ok_or_else(|| malformed(context, "code option missing code field"))?;
        let name = first_string_field(
            row,
            &[
                "mc", "name", "label", "yhlbmc", "ywlbmc", "blxsmc", "fzdwmc", "fzbmmc", "dwjc",
                "dwmc", "text",
            ],
        )
        .map(|s| decode_basic_html_entities(&s))
        .ok_or_else(|| malformed(context, "code option missing name field"))?;
        if seen.insert(code.clone()) {
            out.push(InfoServiceHallCodeOption { code, name });
        }
    }
    Ok(out)
}

fn parse_filter_tree_nodes(
    items: &[Value],
    is_category: bool,
    context: &'static str,
) -> Result<Vec<InfoPortalFilterTreeNode>, InfoServiceHallError> {
    let code_keys: &[&str] = if is_category {
        &["ywlbm", "dm", "code", "id", "value"]
    } else {
        &["fzbmm", "fzdwm", "dwbh", "dm", "code", "id", "value"]
    };
    let name_keys: &[&str] = if is_category {
        &["ywlbmc", "mc", "name", "label", "text"]
    } else {
        &["fzbmmc", "fzdwmc", "dwjc", "dwmc", "mc", "name", "label", "text"]
    };

    let mut out = Vec::with_capacity(items.len());
    let mut seen = HashSet::new();
    for item in items {
        let row = item
            .as_object()
            .ok_or_else(|| malformed(context, "filter tree node must be a JSON object"))?;
        let Some(code) = first_string_field(row, code_keys) else {
            continue;
        };
        let Some(name) = first_string_field(row, name_keys)
            .map(|s| decode_basic_html_entities(&s))
            .filter(|s| !s.trim().is_empty())
        else {
            continue;
        };
        let parent_code = first_string_field(row, &["parentCode", "parentId", "pid", "sjbm", "fjbm"]);
        let children = match first_array_field(row, &["children", "childList", "subList", "nodes"]) {
            Some(child_arr) => parse_filter_tree_nodes(child_arr, is_category, context)?,
            None => Vec::new(),
        };
        if seen.insert(code.clone()) {
            out.push(InfoPortalFilterTreeNode {
                code,
                name,
                parent_code,
                children,
            });
        }
    }
    Ok(out)
}

fn collect_search_entries(
    items: &[Value],
    recent_queries: &mut Vec<String>,
    seen_recent: &mut HashSet<String>,
    entries: &mut Vec<InfoPortalSearchHistoryEntry>,
) {
    for item in items {
        match item {
            Value::String(s) => {
                let kw = s.trim();
                if !kw.is_empty() && seen_recent.insert(kw.to_owned()) {
                    recent_queries.push(kw.to_owned());
                    entries.push(InfoPortalSearchHistoryEntry {
                        keyword: kw.to_owned(),
                        id: None,
                        search_time: None,
                        search_type: None,
                    });
                }
            }
            Value::Object(row) => {
                if let Some(kw) = first_string_field(
                    row,
                    &[
                        "ssnr",
                        "keyword",
                        "keyWord",
                        "searchKey",
                        "searchContent",
                        "query",
                        "name",
                        "text",
                        "title",
                    ],
                ) {
                    let kw_decoded = decode_basic_html_entities(&kw);
                    if seen_recent.insert(kw_decoded.clone()) {
                        recent_queries.push(kw_decoded.clone());
                    }
                    entries.push(InfoPortalSearchHistoryEntry {
                        keyword: kw_decoded,
                        id: first_string_field(row, &["id", "jlid", "recordId"]),
                        search_time: first_string_field(
                            row,
                            &["sssj", "cjsj", "createTime", "searchTime", "time"],
                        ),
                        search_type: first_string_field(row, &["sslx", "type", "searchType"]),
                    });
                }
            }
            _ => {}
        }
    }
}

fn collect_search_keywords(
    items: &[Value],
    out: &mut Vec<String>,
    seen: &mut HashSet<String>,
) {
    for item in items {
        let maybe_kw = match item {
            Value::String(s) => Some(s.trim().to_owned()),
            Value::Object(row) => first_string_field(
                row,
                &[
                    "ssnr",
                    "keyword",
                    "keyWord",
                    "searchKey",
                    "query",
                    "name",
                    "text",
                    "title",
                ],
            ),
            _ => None,
        };
        if let Some(kw) = maybe_kw {
            let decoded = decode_basic_html_entities(&kw);
            if !decoded.is_empty() && seen.insert(decoded.clone()) {
                out.push(decoded);
            }
        }
    }
}

fn parse_info_json_payload(
    body: &str,
    context: &'static str,
) -> Result<Value, InfoServiceHallError> {
    if body.len() > MAX_RESPONSE_BODY_BYTES {
        return Err(InfoServiceHallError::PayloadTooLarge {
            max_bytes: MAX_RESPONSE_BODY_BYTES,
        });
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(InfoServiceHallError::EmptyBody);
    }
    if looks_like_html_login_page(trimmed) {
        return Err(InfoServiceHallError::HtmlLoginPage);
    }
    if trimmed.starts_with('<') {
        return Err(InfoServiceHallError::UnexpectedHtmlPage);
    }

    let value: Value =
        serde_json::from_str(trimmed).map_err(|err| InfoServiceHallError::InvalidJson {
            message: err.to_string(),
        })?;

    unwrap_info_envelope(value, context)
}

fn unwrap_info_envelope(
    value: Value,
    context: &'static str,
) -> Result<Value, InfoServiceHallError> {
    let Some(obj) = value.as_object() else {
        return Ok(value);
    };

    if let Some(result_val) = obj.get("result") {
        let result_str = result_val
            .as_str()
            .map(str::trim)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_success = matches!(result_str.as_str(), "success" | "ok" | "true" | "0" | "200")
            || result_val.as_bool() == Some(true);
        if !is_success {
            let msg = first_string_field(obj, &["msg", "message", "error", "detail"])
                .unwrap_or_else(|| format!("{context}: server returned result={result_val}"));
            if looks_like_login_message(&msg) {
                return Err(InfoServiceHallError::LoginRequired);
            }
            return Err(InfoServiceHallError::BusinessFailure { message: msg });
        }
        if let Some(inner) = obj.get("object").or_else(|| obj.get("data")) {
            return Ok(inner.clone());
        }
    }

    if let Some(code_val) = obj.get("code") {
        let failed = match code_val {
            Value::Number(n) => n.as_i64().is_some_and(|c| c != 0 && c != 200),
            Value::String(s) => {
                let low = s.trim().to_ascii_lowercase();
                !matches!(low.as_str(), "0" | "200" | "success" | "ok")
            }
            _ => false,
        };
        if failed {
            let msg = first_string_field(obj, &["msg", "message", "error"])
                .unwrap_or_else(|| format!("{context}: server returned code={code_val}"));
            if looks_like_login_message(&msg) {
                return Err(InfoServiceHallError::LoginRequired);
            }
            return Err(InfoServiceHallError::BusinessFailure { message: msg });
        }
        if let Some(inner) = obj.get("object").or_else(|| obj.get("data")) {
            return Ok(inner.clone());
        }
    }

    Ok(value)
}

fn looks_like_html_login_page(trimmed: &str) -> bool {
    if !trimmed.starts_with('<') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("id.tsinghua.edu.cn")
        || lower.contains("i_user")
        || lower.contains("i_pass")
        || lower.contains("统一身份认证")
        || lower.contains("j_spring_security_check")
}

fn looks_like_login_message(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("login")
        || lower.contains("unauth")
        || lower.contains("session")
        || msg.contains("未登录")
        || msg.contains("登录超时")
        || msg.contains("重新登录")
}

fn clean_nullable_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn first_string_field(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            match val {
                Value::String(s) => {
                    if let Some(clean) = clean_nullable_text(s) {
                        return Some(clean);
                    }
                }
                Value::Number(n) => return Some(n.to_string()),
                _ => {}
            }
        }
    }
    None
}

fn first_bool_like_field(obj: &Map<String, Value>, keys: &[&str]) -> Option<bool> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            match val {
                Value::Bool(b) => return Some(*b),
                Value::Number(n) => {
                    if let Some(i) = n.as_i64() {
                        return Some(i != 0);
                    }
                }
                Value::String(s) => {
                    let low = s.trim().to_ascii_lowercase();
                    if low.is_empty() || low == "null" {
                        continue;
                    }
                    if matches!(low.as_str(), "1" | "true" | "y" | "yes" | "是") {
                        return Some(true);
                    }
                    if matches!(low.as_str(), "0" | "false" | "n" | "no" | "否") {
                        return Some(false);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn resolve_primary_or_other_field(
    obj: &Map<String, Value>,
    primary_key: &str,
    other_key: &str,
    fallback_keys: &[&str],
) -> Option<String> {
    let primary = first_string_field(obj, &[primary_key]).map(|s| decode_basic_html_entities(&s));
    let other = first_string_field(obj, &[other_key]).map(|s| decode_basic_html_entities(&s));
    match (primary, other) {
        (Some(p), Some(o)) if p == "其他" || p.eq_ignore_ascii_case("other") => Some(o),
        (Some(p), _) => Some(p),
        (None, Some(o)) => Some(o),
        (None, None) => {
            first_string_field(obj, fallback_keys).map(|s| decode_basic_html_entities(&s))
        }
    }
}

/// Parses raw or HTML-decoded `ckmc` text into structured window badges.
///
/// Live upstream values commonly encode area and counter code separated by
/// `&amp;` / `&`, e.g. `"窗口服务区&amp;C5&amp;"` -> `area="窗口服务区"`,
/// `window_code=Some("C5")`. Plain location names without `&` yield
/// `window_code: None`.
pub fn parse_window_badges(raw: &str) -> Vec<ServiceHallWindowBadge> {
    let Some(clean) = clean_nullable_text(raw) else {
        return Vec::new();
    };
    let decoded = decode_basic_html_entities(&clean);
    let mut out = Vec::new();

    for segment in decoded.split([',', '，', ';', '；', '、', '\n']) {
        let seg = segment.trim();
        if seg.is_empty() || seg.eq_ignore_ascii_case("null") {
            continue;
        }
        if seg.contains('&') {
            let parts: Vec<&str> = seg.split('&').map(str::trim).collect();
            let mut idx = 0;
            while idx < parts.len() {
                let area = parts[idx];
                let code = parts.get(idx + 1).copied().unwrap_or("");
                if area.is_empty() && code.is_empty() {
                    idx += 1;
                    continue;
                }
                let window_code = clean_nullable_text(code);
                let area_clean = clean_nullable_text(area).unwrap_or_default();
                if !area_clean.is_empty() || window_code.is_some() {
                    out.push(ServiceHallWindowBadge {
                        area: area_clean,
                        window_code,
                    });
                }
                idx += 2;
            }
        } else {
            out.push(ServiceHallWindowBadge {
                area: seg.to_owned(),
                window_code: None,
            });
        }
    }

    out
}

fn first_u64_field(obj: &Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            match val {
                Value::Number(n) => {
                    if let Some(u) = n.as_u64() {
                        return Some(u);
                    }
                }
                Value::String(s) => {
                    if let Ok(u) = s.trim().parse::<u64>() {
                        return Some(u);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn first_array_field<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a [Value]> {
    for key in keys {
        if let Some(Value::Array(arr)) = obj.get(*key) {
            return Some(arr.as_slice());
        }
    }
    None
}

fn decode_basic_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&ldquo;", "\u{201C}")
        .replace("&rdquo;", "\u{201D}")
        .replace("&lsquo;", "\u{2018}")
        .replace("&rsquo;", "\u{2019}")
        .replace("&mdash;", "\u{2014}")
        .replace("&ndash;", "\u{2013}")
        .replace("&hellip;", "\u{2026}")
}

fn validate_identifier(value: &str, field: &'static str) -> Result<String, InfoServiceHallError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(InfoServiceHallError::InvalidInput {
            field,
            detail: "must not be empty",
        });
    }
    if trimmed.len() > MAX_ID_CHARS
        || trimmed.chars().any(char::is_control)
        || trimmed.contains(['/', '\\', '?', '#', '&', ' '])
        || trimmed.contains("..")
    {
        return Err(InfoServiceHallError::InvalidInput {
            field,
            detail: "contains forbidden characters or exceeds length limit",
        });
    }
    Ok(trimmed.to_owned())
}

fn validate_optional_text(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<String>, InfoServiceHallError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_KEYWORD_CHARS || trimmed.chars().any(char::is_control) {
        return Err(InfoServiceHallError::InvalidInput {
            field,
            detail: "contains control characters or exceeds length limit",
        });
    }
    Ok(Some(trimmed.to_owned()))
}

fn validate_optional_code(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<String>, InfoServiceHallError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > MAX_ID_CHARS || trimmed.chars().any(char::is_control) {
        return Err(InfoServiceHallError::InvalidInput {
            field,
            detail: "contains control characters or exceeds length limit",
        });
    }
    Ok(Some(trimmed.to_owned()))
}

fn malformed(context: &'static str, detail: impl Into<String>) -> InfoServiceHallError {
    InfoServiceHallError::MalformedPayload {
        context,
        detail: detail.into(),
    }
}

// ---------------------------------------------------------------------------
// Extended Service Hall endpoints: search tips, departments, hall notices
// ---------------------------------------------------------------------------

/// Autocomplete suggestion item returned by [`SERVICE_HALL_SEARCH_TIP_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceSearchTip {
    pub text: String,
    pub id: Option<String>,
    pub category: Option<String>,
}

/// Service department entry returned by [`SERVICE_HALL_DEP_LIST_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceDepartment {
    pub code: String,
    pub name: String,
    pub service_count: Option<u64>,
}

/// Notice item returned by [`SERVICE_HALL_NOTICES_PATH`] with
/// [`SERVICE_HALL_NOTICES_LMID`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallNotice {
    pub id: String,
    pub title: String,
    pub published_at: Option<String>,
    pub source: Option<String>,
    pub url: Option<String>,
    pub topped: bool,
}

/// One handling step inside a structured service hall guide (`getYfbDetail`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallDetailStep {
    /// Step record ID (`sxbzid`).
    #[serde(default)]
    pub id: Option<String>,
    /// Display order (`sxh`).
    #[serde(default)]
    pub order: Option<u32>,
    /// Step title (`bzbt` / legacy `bzmc`).
    pub title: String,
    /// Step detail content (`bznr` / legacy `bzsm`).
    pub description: Option<String>,
    /// Optional English step title (`bzywbt`).
    #[serde(default)]
    pub english_title: Option<String>,
    /// Optional English step description (`bzywnr`).
    #[serde(default)]
    pub english_description: Option<String>,
}

/// Attachment category parsed from upstream `wjlb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceHallAttachmentCategory {
    /// `"1"` — Application material template (申请材料模板).
    MaterialTemplate,
    /// `"2"` — Reference document (参考文件).
    ReferenceDocument,
    /// Any other non-empty raw category code.
    Unknown(String),
}

impl ServiceHallAttachmentCategory {
    pub fn from_wjlb(raw: &str) -> Option<Self> {
        let clean = clean_nullable_text(raw)?;
        Some(match clean.as_str() {
            "1" => Self::MaterialTemplate,
            "2" => Self::ReferenceDocument,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

/// Attachment delivery kind parsed from upstream `wjlx`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceHallAttachmentKind {
    /// `"1"` — Online external link (`url`).
    OnlineLink,
    /// `"2"` — Hosted file download (`/b/info/wj/download/{wjid}`) & preview.
    FileDownload,
    /// Any other non-empty raw kind code.
    Unknown(String),
}

impl ServiceHallAttachmentKind {
    pub fn from_wjlx(raw: &str) -> Option<Self> {
        let clean = clean_nullable_text(raw)?;
        Some(match clean.as_str() {
            "1" => Self::OnlineLink,
            "2" => Self::FileDownload,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

/// One downloadable or external-link attachment inside a service hall guide (`getYfbDetail`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallAttachment {
    pub file_id: String,
    pub name: String,
    pub download_url: String,
    /// Preview URL (`/f/wj/openNewWindow?fileId={wjid}`) for hosted files (`wjlx == "2"`).
    #[serde(default)]
    pub preview_url: Option<String>,
    /// Attachment category (`wjlb`: `"1"` template, `"2"` reference).
    #[serde(default)]
    pub category: Option<ServiceHallAttachmentCategory>,
    /// Attachment kind (`wjlx`: `"1"` online link, `"2"` file download).
    #[serde(default)]
    pub kind: Option<ServiceHallAttachmentKind>,
    /// Explicit external URL (`url`) when provided.
    #[serde(default)]
    pub external_url: Option<String>,
}

/// Structured service guide returned by `POST /b/service/yzs_sxb/getYfbDetail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallDetail {
    pub sxid: String,
    pub code: Option<String>,
    pub name: String,
    pub english_name: Option<String>,
    pub department: Option<String>,
    pub handling_mode: Option<String>,
    pub window_location: Option<String>,
    #[serde(default)]
    pub window_badges: Vec<ServiceHallWindowBadge>,
    pub phone: Option<String>,
    pub online_url: Option<String>,
    pub app_id: Option<String>,
    pub summary: Option<String>,
    #[serde(default)]
    pub english_summary: Option<String>,
    pub conditions: Option<String>,
    pub materials: Option<String>,
    #[serde(default)]
    pub english_materials: Option<String>,
    #[serde(default)]
    pub full_guide_html: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub processing_time_limit: Option<String>,
    #[serde(default)]
    pub working_hours: Option<String>,
    #[serde(default)]
    pub assisting_departments: Vec<String>,
    #[serde(default)]
    pub target_roles: Vec<String>,
    #[serde(default)]
    pub business_categories: Vec<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub handling_status: Option<ServiceHallHandlingStatus>,
    pub process_steps: Vec<InfoServiceHallDetailStep>,
    pub attachments: Vec<InfoServiceHallAttachment>,
    pub is_favorited: bool,
    pub views: u64,
    pub detail_url: String,
}

/// Feedback rating choice for `POST /b/service/Yzs_log_sxfk/add` (`fknr`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceHallFeedbackRating {
    Good,
    Okay,
    Complex,
    Improve,
    Other,
}

impl ServiceHallFeedbackRating {
    /// Returns the wire `fknr` value expected by `/b/service/Yzs_log_sxfk/add`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Okay => "okay",
            Self::Complex => "complex",
            Self::Improve => "improve",
            Self::Other => "other",
        }
    }

    /// Parses a wire `fknr` code into a [`ServiceHallFeedbackRating`].
    pub fn from_wire(raw: &str) -> Result<Self, InfoServiceHallError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "good" => Ok(Self::Good),
            "okay" => Ok(Self::Okay),
            "complex" => Ok(Self::Complex),
            "improve" => Ok(Self::Improve),
            "other" => Ok(Self::Other),
            _ => Err(InfoServiceHallError::InvalidInput {
                field: "fknr",
                detail: "must be one of good, okay, complex, improve, other",
            }),
        }
    }
}

/// Resolved online launch information for a service hall linked app (`yyfwid`),
/// combining `getYyfwjs` and `onlineAppRedirect?yyfwid={yyfwid}&machine=p`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoServiceHallOnlineLaunch {
    pub app_id: String,
    pub is_online: bool,
    pub roaming_url: Option<String>,
    pub next_url: Option<String>,
    pub intro_url: Option<String>,
    #[serde(default)]
    pub app_description: Option<InfoPortalAppDescription>,
}

/// Parses search autocomplete tips from [`SERVICE_HALL_SEARCH_TIP_PATH`].
///
/// Supports both the live grouped object shape (`{zjss: [...], djcs: [...], cyfw: [{sxid, sxmc}]}`)
/// and legacy flat array / `{tips: [...]}` shapes.
pub fn parse_service_search_tips(
    body: &str,
) -> Result<Vec<InfoServiceSearchTip>, InfoServiceHallError> {
    const CTX: &str = "service_search_tips";
    let payload = parse_info_json_payload(body, CTX)?;

    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if let Some(obj) = payload.as_object() {
        let has_live_groups =
            obj.contains_key("cyfw") || obj.contains_key("zjss") || obj.contains_key("djcs");
        if has_live_groups {
            if let Some(cyfw) = first_array_field(obj, &["cyfw"]) {
                for entry in cyfw {
                    if let Some(row) = entry.as_object() {
                        if let Some(text) =
                            first_string_field(row, &["sxmc", "title", "name", "mc"])
                                .map(|s| decode_basic_html_entities(&s))
                        {
                            let id = first_string_field(row, &["sxid", "id", "yyfwid"]);
                            if seen.insert(format!("cyfw:{text}")) {
                                out.push(InfoServiceSearchTip {
                                    text,
                                    id,
                                    category: Some("cyfw".to_owned()),
                                });
                            }
                        }
                    }
                }
            }
            for (group_key, group_cat) in [("zjss", "zjss"), ("djcs", "djcs")] {
                if let Some(arr) = first_array_field(obj, &[group_key]) {
                    for entry in arr {
                        let maybe_text = match entry {
                            Value::String(s) => Some(decode_basic_html_entities(s.trim())),
                            Value::Object(row) => first_string_field(
                                row,
                                &["ssnr", "keyword", "title", "sxmc", "name", "text", "value"],
                            )
                            .map(|s| decode_basic_html_entities(&s)),
                            _ => None,
                        };
                        if let Some(text) = maybe_text {
                            if !text.is_empty() && seen.insert(format!("{group_cat}:{text}")) {
                                out.push(InfoServiceSearchTip {
                                    text,
                                    id: None,
                                    category: Some(group_cat.to_owned()),
                                });
                            }
                        }
                    }
                }
            }
            return Ok(out);
        }
    }

    let items: &[Value] = if let Some(arr) = payload.as_array() {
        arr.as_slice()
    } else if let Some(obj) = payload.as_object() {
        first_array_field(
            obj,
            &["tips", "suggestions", "dataList", "list", "rows", "data", "items"],
        )
        .ok_or_else(|| malformed(CTX, "missing tips array"))?
    } else {
        return Err(malformed(CTX, "expected array or object for search tips"));
    };

    for entry in items {
        match entry {
            Value::String(raw) => {
                let text = decode_basic_html_entities(raw.trim());
                if !text.is_empty() && seen.insert(text.clone()) {
                    out.push(InfoServiceSearchTip {
                        text,
                        id: None,
                        category: None,
                    });
                }
            }
            Value::Object(obj) => {
                let text = first_string_field(
                    obj,
                    &["title", "sxmc", "name", "mc", "keyword", "text", "label", "value"],
                )
                .map(|s| decode_basic_html_entities(&s))
                .ok_or_else(|| malformed(CTX, "search tip object missing text"))?;
                if seen.insert(text.clone()) {
                    let id = first_string_field(obj, &["sxid", "id", "code", "yyfwid"]);
                    let category = first_string_field(obj, &["ywlbmc", "category", "type", "lx"]);
                    out.push(InfoServiceSearchTip { text, id, category });
                }
            }
            _ => return Err(malformed(CTX, "search tip entry must be string or object")),
        }
    }
    Ok(out)
}

/// Parses service departments from [`SERVICE_HALL_DEP_LIST_PATH`].
///
/// Live upstream returns `dwmc: ""` and stores the display name in `dwjc` or `dwmc_show`.
pub fn parse_service_departments(
    body: &str,
) -> Result<Vec<InfoServiceDepartment>, InfoServiceHallError> {
    const CTX: &str = "service_departments";
    let payload = parse_info_json_payload(body, CTX)?;

    let items: &[Value] = if let Some(arr) = payload.as_array() {
        arr.as_slice()
    } else if let Some(obj) = payload.as_object() {
        first_array_field(
            obj,
            &["depList", "dwList", "bmList", "dataList", "list", "rows", "data"],
        )
        .ok_or_else(|| malformed(CTX, "missing department array"))?
    } else {
        return Err(malformed(CTX, "expected array or object for departments"));
    };

    let mut out = Vec::with_capacity(items.len());
    for entry in items {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(CTX, "department entry must be an object"))?;
        let code = first_string_field(obj, &["dwnm", "dwh", "fzdwm", "bmDm", "bmdm", "code", "id", "dm"])
            .ok_or_else(|| malformed(CTX, "department entry missing code"))?;
        let name = first_string_field(
            obj,
            &["dwjc", "dwmc_show", "dwmcShow", "dwmc", "bmMc", "bmmc", "mc", "name", "label"],
        )
        .map(|s| decode_basic_html_entities(&s))
        .unwrap_or_else(|| code.clone());
        let service_count = first_u64_field(obj, &["count", "sxCount", "fwCount", "num", "total"]);
        out.push(InfoServiceDepartment {
            code,
            name,
            service_count,
        });
    }
    Ok(out)
}

fn parse_detail_label_list(
    root: &Map<String, Value>,
    obj: &Map<String, Value>,
    array_keys: &[&str],
    item_name_keys: &[&str],
) -> Vec<String> {
    let Some(arr) =
        first_array_field(root, array_keys).or_else(|| first_array_field(obj, array_keys))
    else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    let mut seen = HashSet::new();
    for entry in arr {
        let maybe_label = match entry {
            Value::String(s) => clean_nullable_text(s).map(|t| decode_basic_html_entities(&t)),
            Value::Object(row) => {
                first_string_field(row, item_name_keys).map(|t| decode_basic_html_entities(&t))
            }
            _ => None,
        };
        if let Some(label) = maybe_label {
            if !label.is_empty() && seen.insert(label.clone()) {
                out.push(label);
            }
        }
    }
    out
}

/// Parses structured service hall guide detail from [`SERVICE_HALL_DETAIL_API_PATH`].
pub fn parse_service_hall_detail(
    sxid: &str,
    body: &str,
) -> Result<InfoServiceHallDetail, InfoServiceHallError> {
    const CTX: &str = "service_hall_detail";
    let clean_sxid = validate_identifier(sxid, "sxid")?;
    let payload = parse_info_json_payload(body, CTX)?;
    let root = payload
        .as_object()
        .ok_or_else(|| malformed(CTX, "expected JSON object for service detail"))?;
    let obj = root
        .get("sxb")
        .or_else(|| root.get("sx"))
        .or_else(|| root.get("detail"))
        .and_then(Value::as_object)
        .unwrap_or(root);

    let resolved_sxid = first_string_field(obj, &["sxid", "id"]).unwrap_or(clean_sxid);
    let name = first_string_field(obj, &["sxmc", "name", "title"])
        .map(|s| decode_basic_html_entities(&s))
        .ok_or_else(|| malformed(CTX, "service detail missing sxmc"))?;

    let mut process_steps = Vec::new();
    if let Some(arr) = first_array_field(
        root,
        &[
            "bzbList",
            "blbzList",
            "lcList",
            "steps",
            "processSteps",
            "hjList",
        ],
    )
    .or_else(|| {
        first_array_field(
            obj,
            &["bzbList", "blbzList", "lcList", "steps", "processSteps"],
        )
    }) {
        for step in arr {
            if let Some(s) = step.as_str() {
                if let Some(clean) = clean_nullable_text(s) {
                    let t = decode_basic_html_entities(&clean);
                    process_steps.push(InfoServiceHallDetailStep {
                        id: None,
                        order: None,
                        title: t,
                        description: None,
                        english_title: None,
                        english_description: None,
                    });
                }
            } else if let Some(s_obj) = step.as_object() {
                let english_title = first_string_field(s_obj, &["bzywbt", "englishTitle"])
                    .map(|s| decode_basic_html_entities(&s));
                let title = first_string_field(
                    s_obj,
                    &["bzbt", "bzmc", "hjmc", "mc", "title", "name"],
                )
                .map(|s| decode_basic_html_entities(&s))
                .or_else(|| english_title.clone());
                if let Some(t) = title {
                    let desc = first_string_field(
                        s_obj,
                        &["bznr", "bzsm", "sm", "nr", "description", "desc"],
                    )
                    .map(|s| decode_basic_html_entities(&s));
                    let english_description =
                        first_string_field(s_obj, &["bzywnr", "englishDescription"])
                            .map(|s| decode_basic_html_entities(&s));
                    let id = first_string_field(s_obj, &["sxbzid", "bzid", "id"]);
                    let order = first_u64_field(s_obj, &["sxh", "xh", "order", "sort"])
                        .map(|n| n.min(u32::MAX as u64) as u32);
                    process_steps.push(InfoServiceHallDetailStep {
                        id,
                        order,
                        title: t,
                        description: desc,
                        english_title,
                        english_description,
                    });
                }
            }
        }
    }

    let mut attachments = Vec::new();
    if let Some(arr) = first_array_field(
        root,
        &[
            "wjlbList",
            "fjList",
            "wjList",
            "files",
            "attachments",
            "clList",
        ],
    )
    .or_else(|| {
        first_array_field(
            obj,
            &["wjlbList", "fjList", "wjList", "files", "attachments"],
        )
    }) {
        for file in arr {
            if let Some(f_obj) = file.as_object() {
                let fid = first_string_field(f_obj, &["wjid", "fjid", "fileId", "id"]);
                let raw_url = first_string_field(f_obj, &["url", "wjurl", "href", "link"]);
                let category = first_string_field(f_obj, &["wjlb", "category"])
                    .and_then(|raw| ServiceHallAttachmentCategory::from_wjlb(&raw));
                let kind = first_string_field(f_obj, &["wjlx", "fileType", "type"])
                    .and_then(|raw| ServiceHallAttachmentKind::from_wjlx(&raw));

                let (file_id, download_url, preview_url, external_url) = match kind {
                    Some(ServiceHallAttachmentKind::OnlineLink) => {
                        if let Some(ext_url) = raw_url {
                            (
                                fid.unwrap_or_default(),
                                ext_url.clone(),
                                None,
                                Some(ext_url),
                            )
                        } else if let Some(fid_val) = fid {
                            let dl = format!(
                                "https://info.tsinghua.edu.cn{SERVICE_HALL_FILE_DOWNLOAD_PREFIX}/{fid_val}"
                            );
                            let pv = format!(
                                "https://info.tsinghua.edu.cn{SERVICE_HALL_FILE_PREVIEW_PATH}?fileId={fid_val}"
                            );
                            (fid_val, dl, Some(pv), None)
                        } else {
                            continue;
                        }
                    }
                    _ => {
                        if let Some(fid_val) = fid {
                            let dl = format!(
                                "https://info.tsinghua.edu.cn{SERVICE_HALL_FILE_DOWNLOAD_PREFIX}/{fid_val}"
                            );
                            let pv = format!(
                                "https://info.tsinghua.edu.cn{SERVICE_HALL_FILE_PREVIEW_PATH}?fileId={fid_val}"
                            );
                            (fid_val, dl, Some(pv), raw_url)
                        } else if let Some(ext_url) = raw_url {
                            (String::new(), ext_url.clone(), None, Some(ext_url))
                        } else {
                            continue;
                        }
                    }
                };

                let fname = first_string_field(f_obj, &["wjmc", "fjmc", "fileName", "name", "mc"])
                    .map(|s| decode_basic_html_entities(&s))
                    .unwrap_or_else(|| {
                        if !file_id.is_empty() {
                            file_id.clone()
                        } else {
                            download_url.clone()
                        }
                    });

                attachments.push(InfoServiceHallAttachment {
                    file_id,
                    name: fname,
                    download_url,
                    preview_url,
                    category,
                    kind,
                    external_url,
                });
            }
        }
    }

    let is_favorited = first_bool_like_field(root, &["sc", "sfsc", "isFavorite"])
        .or_else(|| first_bool_like_field(obj, &["sc", "sfsc", "isFavorite"]))
        .unwrap_or(false);

    let window_location = first_string_field(obj, &["ckmc", "bldd", "windowLocation"])
        .map(|s| decode_basic_html_entities(&s));
    let window_badges = window_location
        .as_deref()
        .map(parse_window_badges)
        .unwrap_or_default();

    let processing_time_limit =
        resolve_primary_or_other_field(obj, "blsxmc", "blsxqtmc", &["processingTimeLimit"]);
    let working_hours =
        resolve_primary_or_other_field(obj, "blsjmc", "blsjqtmc", &["workingHours"]);

    let assisting_departments = parse_detail_label_list(
        root,
        obj,
        &["xzdwList", "assistingDepartments"],
        &["dwjc", "dwmc", "xzdwmc", "mc", "name", "label", "text"],
    );
    let target_roles = parse_detail_label_list(
        root,
        obj,
        &["yhlbList", "targetRoles"],
        &["yhlbmc", "mc", "name", "label", "text"],
    );
    let business_categories = parse_detail_label_list(
        root,
        obj,
        &["ywlbList", "businessCategories"],
        &["ywlbmc", "mc", "name", "label", "text"],
    );

    let handling_status = first_string_field(obj, &["blzt", "status"])
        .as_deref()
        .and_then(ServiceHallHandlingStatus::from_blzt);

    let detail_url = info_service_hall_detail_url(&resolved_sxid)
        .unwrap_or_else(|_| format!("{SERVICE_HALL_DETAIL_URL_PREFIX}{resolved_sxid}"));

    Ok(InfoServiceHallDetail {
        sxid: resolved_sxid,
        code: first_string_field(obj, &["sxbh", "code"]),
        name,
        english_name: first_string_field(obj, &["sxywmc", "englishName"])
            .map(|s| decode_basic_html_entities(&s)),
        department: first_string_field(obj, &["dwjc", "fzdwmc", "dwmc", "department"])
            .map(|s| decode_basic_html_entities(&s)),
        handling_mode: first_string_field(obj, &["blxsmc", "handlingMode"])
            .map(|s| decode_basic_html_entities(&s)),
        window_location,
        window_badges,
        phone: first_string_field(obj, &["zxdh", "lxdh", "phone", "tel"]),
        online_url: first_string_field(obj, &["blurl", "wsblurl", "url", "onlineUrl"]),
        app_id: first_string_field(obj, &["yyfwid", "yyfwId", "appId"]),
        summary: first_string_field(
            obj,
            &["sxsm", "sxjj", "fwjj", "jj", "summary", "description"],
        )
        .map(|s| decode_basic_html_entities(&s)),
        english_summary: first_string_field(obj, &["sxywsm", "englishSummary"])
            .map(|s| decode_basic_html_entities(&s)),
        conditions: first_string_field(obj, &["bltj", "sqtj", "conditions"])
            .map(|s| decode_basic_html_entities(&s)),
        materials: first_string_field(obj, &["clqd", "blcl", "sqcl", "materials"])
            .map(|s| decode_basic_html_entities(&s)),
        english_materials: first_string_field(obj, &["clqdyw", "englishMaterials"])
            .map(|s| decode_basic_html_entities(&s)),
        full_guide_html: first_string_field(obj, &["sxxxsm", "fullGuideHtml"]),
        notes: first_string_field(obj, &["zysx", "notes", "remark"])
            .map(|s| decode_basic_html_entities(&s)),
        processing_time_limit,
        working_hours,
        assisting_departments,
        target_roles,
        business_categories,
        updated_at: first_string_field(obj, &["zhxgsj", "xgsj", "updatedAt", "updateTime"]),
        handling_status,
        process_steps,
        attachments,
        is_favorited,
        views: first_u64_field(obj, &["fwl", "views", "viewCount"]).unwrap_or(0),
        detail_url,
    })
}

/// Parses department name from [`SERVICE_HALL_DEPT_NAME_PREFIX`] (`queryDwmc/{dwh}`).
pub fn parse_service_department_name(body: &str) -> Result<String, InfoServiceHallError> {
    const CTX: &str = "service_department_name";
    let payload = parse_info_json_payload(body, CTX)?;
    match payload {
        Value::String(s) => {
            let clean = decode_basic_html_entities(s.trim());
            if clean.is_empty() {
                Err(malformed(CTX, "department name is empty"))
            } else {
                Ok(clean)
            }
        }
        Value::Object(obj) => first_string_field(&obj, &["dwjc", "dwmc_show", "dwmc", "mc", "name"])
            .map(|s| decode_basic_html_entities(&s))
            .ok_or_else(|| malformed(CTX, "department name object missing dwjc/dwmc")),
        _ => Err(malformed(CTX, "expected string or object for department name")),
    }
}

/// Parses service hall notices from [`SERVICE_HALL_NOTICES_PATH`].
pub fn parse_service_hall_notices(
    body: &str,
) -> Result<Vec<InfoServiceHallNotice>, InfoServiceHallError> {
    const CTX: &str = "service_hall_notices";
    let payload = parse_info_json_payload(body, CTX)?;

    let items: &[Value] = if let Some(arr) = payload.as_array() {
        arr.as_slice()
    } else if let Some(obj) = payload.as_object() {
        first_array_field(
            obj,
            &["dataList", "resultsList", "list", "rows", "notices", "data", "items"],
        )
        .ok_or_else(|| malformed(CTX, "missing notices array"))?
    } else {
        return Err(malformed(CTX, "expected array or object for hall notices"));
    };

    let mut out = Vec::with_capacity(items.len());
    for entry in items {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(CTX, "notice entry must be an object"))?;
        let id = first_string_field(obj, &["xxid", "id", "noticeId"])
            .ok_or_else(|| malformed(CTX, "notice entry missing id"))?;
        let title = first_string_field(obj, &["bt", "title", "mc", "name"])
            .map(|s| decode_basic_html_entities(&s))
            .ok_or_else(|| malformed(CTX, "notice entry missing title"))?;
        let published_at = first_string_field(obj, &["fbsj", "fbDate", "date", "time", "cjsj"]);
        let source = first_string_field(obj, &["fbdw", "fbdwmc", "lydw", "dwmc"]);
        let url = first_string_field(obj, &["url", "xxlj", "link", "href"]);
        let topped = match obj.get("sfzd").or_else(|| obj.get("zd")).or_else(|| obj.get("topped")) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
            Some(Value::String(s)) => {
                matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "y" | "yes")
            }
            _ => false,
        };
        out.push(InfoServiceHallNotice {
            id,
            title,
            published_at,
            source,
            url,
            topped,
        });
    }
    Ok(out)
}

/// Fetches service hall search autocomplete tips via `POST /b/service/searchtip`.
///
/// Passing an empty string (`""`) is allowed and returns the default hot
/// searches (`djcs`), recent searches (`zjss`), and common services (`cyfw`).
pub async fn fetch_service_search_tips(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &str,
) -> Result<Vec<InfoServiceSearchTip>, InfoServiceHallError> {
    let trimmed = validate_search_tips_query(query)?;
    let body = session
        .post_portal_form(
            coordinator,
            SERVICE_HALL_SEARCH_TIP_PATH,
            &[],
            &[("wd", trimmed)],
        )
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    parse_service_search_tips(&body)
}

/// Searches service hall items by keyword via `POST /b/service/search?wd={keyword}`.
pub async fn search_service_hall(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    keyword: &str,
    page: u32,
    per_page: u32,
) -> Result<InfoServiceHallPage, InfoServiceHallError> {
    let (form, query) = build_service_search_request(keyword, page, per_page)?;
    let rows = per_page.clamp(1, MAX_PAGE_SIZE);
    let form_refs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let query_refs: Vec<(&str, &str)> = query
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let body = session
        .post_portal_form(
            coordinator,
            SERVICE_HALL_SEARCH_PATH,
            &form_refs,
            &query_refs,
        )
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    match parse_service_list(&body) {
        Ok(parsed) => Ok(parsed),
        Err(_) => {
            let items = parse_service_items_list(&body)?;
            let total_rows = items.len() as u64;
            Ok(InfoServiceHallPage {
                current_page: page,
                per_page: rows,
                total_rows,
                total_pages: if total_rows == 0 { 0 } else { 1 },
                items,
            })
        }
    }
}

/// Fetches service hall filter dictionary codes via
/// `POST /b/service/yzs_sxb/queryServiceInitCode` without a role filter.
pub async fn fetch_service_init_codes(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<InfoServiceHallInitCodes, InfoServiceHallError> {
    fetch_service_init_codes_for_role(session, coordinator, None).await
}

/// Fetches service hall filter dictionary codes via
/// `POST /b/service/yzs_sxb/queryServiceInitCode`, optionally scoped by `yhlbm`.
pub async fn fetch_service_init_codes_for_role(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    role_code: Option<&str>,
) -> Result<InfoServiceHallInitCodes, InfoServiceHallError> {
    let form = build_service_init_code_form(role_code)?;
    let form_refs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let body = session
        .post_portal_form(coordinator, SERVICE_HALL_INIT_CODE_PATH, &form_refs, &[])
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    parse_service_init_codes(&body)
}

/// Fetches structured service guide detail via `POST /b/service/yzs_sxb/getYfbDetail`.
pub async fn fetch_service_hall_detail(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    sxid: &str,
) -> Result<InfoServiceHallDetail, InfoServiceHallError> {
    let clean = validate_identifier(sxid, "sxid")?;
    let body = session
        .post_portal_form(
            coordinator,
            SERVICE_HALL_DETAIL_API_PATH,
            &[],
            &[("sxid", clean.as_str())],
        )
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    parse_service_hall_detail(&clean, &body)
}

/// Adds or removes a service hall item from the user's favorites via
/// `POST /b/service/yzs_sxb/{addFavorite|delFavorite}/{sxid}`.
pub async fn set_service_hall_favorite(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    sxid: &str,
    favorite: bool,
) -> Result<(), InfoServiceHallError> {
    let clean = validate_identifier(sxid, "sxid")?;
    let prefix = if favorite {
        SERVICE_HALL_ADD_FAVORITE_PREFIX
    } else {
        SERVICE_HALL_DEL_FAVORITE_PREFIX
    };
    let path = format!("{prefix}/{clean}");
    let body = session
        .post_portal_write(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    let _ = parse_info_json_payload(&body, "service_hall_favorite")?;
    Ok(())
}

/// Downloads an INFO portal file attachment via `GET /b/info/wj/download/{wjid}`.
pub async fn download_service_hall_file(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    wjid: &str,
) -> Result<Vec<u8>, InfoServiceHallError> {
    let clean = validate_identifier(wjid, "wjid")?;
    let path = format!("{SERVICE_HALL_FILE_DOWNLOAD_PREFIX}/{clean}");
    let downloaded = session
        .get_portal_bytes(coordinator, &path, &[], 16 * 1024 * 1024)
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    if downloaded.bytes.is_empty() {
        return Err(InfoServiceHallError::EmptyBody);
    }
    Ok(downloaded.bytes)
}

/// Resolves a department short/full name via `POST /b/service/yzs_sxb/queryDwmc/{dwh}`.
pub async fn fetch_service_department_name(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    dwh: &str,
) -> Result<String, InfoServiceHallError> {
    let clean = validate_identifier(dwh, "dwh")?;
    let path = format!("{SERVICE_HALL_DEPT_NAME_PREFIX}/{clean}");
    let body = session
        .post_portal_form(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    parse_service_department_name(&body)
}

/// Fetches service hall responsible departments via
/// `/b/service/yzs_sxb/queryServiceDepList`.
pub async fn fetch_service_departments(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<InfoServiceDepartment>, InfoServiceHallError> {
    fetch_service_departments_filtered(session, coordinator, &InfoServiceHallQuery::default()).await
}

/// Fetches service hall responsible departments filtered by role/business/mode/dept.
pub async fn fetch_service_departments_filtered(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    query: &InfoServiceHallQuery,
) -> Result<Vec<InfoServiceDepartment>, InfoServiceHallError> {
    let mut form: Vec<(String, String)> = Vec::new();
    if let Some(role) = validate_optional_code(query.role_code.as_deref(), "yhlbm")? {
        form.push(("yhlbm".to_owned(), role));
    }
    if let Some(biz) = validate_optional_code(query.business_type_code.as_deref(), "ywlbm")? {
        form.push(("ywlbm".to_owned(), biz));
    }
    if let Some(mode) = validate_optional_code(query.handling_mode_code.as_deref(), "blxsm")? {
        form.push(("blxsm".to_owned(), mode));
    }
    if let Some(dept) = validate_optional_code(query.department_code.as_deref(), "fzdwm")? {
        form.push(("fzdwm".to_owned(), dept));
    }
    let form_refs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let body = session
        .post_portal_form(coordinator, SERVICE_HALL_DEP_LIST_PATH, &[], &form_refs)
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    parse_service_departments(&body)
}

/// Fetches 师生综合服务大厅 notices via
/// `/b/info/xxfb_fg/xnzx/getindex?lmid=LM_XJ_SSZHFWDTTZ`.
pub async fn fetch_service_hall_notices(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<InfoServiceHallNotice>, InfoServiceHallError> {
    let body = session
        .get_portal_page(
            coordinator,
            SERVICE_HALL_NOTICES_PATH,
            &[("lmid", SERVICE_HALL_NOTICES_LMID)],
        )
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    parse_service_hall_notices(&body)
}

// ---------------------------------------------------------------------------
// Wave 2 endpoints: feedback, detail view log, online launch resolution
// ---------------------------------------------------------------------------

/// Validates and builds form parameters for `POST /b/service/Yzs_log_sxfk/add`.
///
/// Enforces `fknr` ∈ `{good, okay, complex, improve, other}` and `fkbc` ≤ 200 chars.
pub fn build_service_hall_feedback_form(
    sxid: &str,
    rating: ServiceHallFeedbackRating,
    comment: Option<&str>,
) -> Result<Vec<(String, String)>, InfoServiceHallError> {
    let clean_sxid = validate_identifier(sxid, "sxid")?;
    let clean_comment = match comment {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.chars().count() > MAX_FEEDBACK_COMMENT_CHARS {
                return Err(InfoServiceHallError::InvalidInput {
                    field: "fkbc",
                    detail: "must not exceed 200 characters",
                });
            }
            if trimmed
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
            {
                return Err(InfoServiceHallError::InvalidInput {
                    field: "fkbc",
                    detail: "contains control characters",
                });
            }
            trimmed.to_owned()
        }
        None => String::new(),
    };
    Ok(vec![
        ("sxid".to_owned(), clean_sxid),
        ("fknr".to_owned(), rating.as_str().to_owned()),
        ("fkbc".to_owned(), clean_comment),
    ])
}

/// Submits user feedback for a service hall item via
/// `POST /b/service/Yzs_log_sxfk/add`.
pub async fn submit_service_hall_feedback(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    sxid: &str,
    rating: ServiceHallFeedbackRating,
    comment: Option<&str>,
) -> Result<(), InfoServiceHallError> {
    let form = build_service_hall_feedback_form(sxid, rating, comment)?;
    let form_refs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let body = session
        .post_portal_write(coordinator, SERVICE_HALL_FEEDBACK_PATH, &form_refs, &[])
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    let _ = parse_info_json_payload(&body, "service_hall_feedback")?;
    Ok(())
}

/// Validates and builds form parameters for
/// `POST /b/service/yzs_sxb/addDetailLog` (`sxid`, `url`, `reqtype`).
pub fn build_service_hall_detail_log_form(
    sxid: &str,
    url: Option<&str>,
    reqtype: Option<&str>,
) -> Result<Vec<(String, String)>, InfoServiceHallError> {
    let clean_sxid = validate_identifier(sxid, "sxid")?;
    let resolved_url = match url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if raw.len() > 2048 || raw.chars().any(char::is_control) {
                return Err(InfoServiceHallError::InvalidInput {
                    field: "url",
                    detail: "contains control characters or exceeds length limit",
                });
            }
            raw.to_owned()
        }
        None => info_service_hall_detail_url(&clean_sxid)?,
    };
    let resolved_reqtype =
        validate_optional_code(reqtype, "reqtype")?.unwrap_or_else(|| "pc".to_owned());
    Ok(vec![
        ("sxid".to_owned(), clean_sxid),
        ("url".to_owned(), resolved_url),
        ("reqtype".to_owned(), resolved_reqtype),
    ])
}

/// Records a service hall detail page visit via
/// `POST /b/service/yzs_sxb/addDetailLog`.
pub async fn record_service_hall_detail_log(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    sxid: &str,
    url: Option<&str>,
    reqtype: Option<&str>,
) -> Result<(), InfoServiceHallError> {
    let form = build_service_hall_detail_log_form(sxid, url, reqtype)?;
    let form_refs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let body = session
        .post_portal_write(coordinator, SERVICE_HALL_DETAIL_LOG_PATH, &form_refs, &[])
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;
    let _ = parse_info_json_payload(&body, "service_hall_detail_log")?;
    Ok(())
}

/// Combines raw response bodies from `getYyfwjs` and
/// `onlineAppRedirect?yyfwid={yyfwid}&machine=p` into an
/// [`InfoServiceHallOnlineLaunch`].
pub fn parse_service_hall_online_launch(
    yyfw_id: &str,
    app_desc_body: Option<&str>,
    redirect_body: Option<&str>,
) -> Result<InfoServiceHallOnlineLaunch, InfoServiceHallError> {
    const CTX: &str = "service_hall_online_launch";
    let clean_id = validate_identifier(yyfw_id, "yyfwid")?;

    let mut intro_url = Some(format!(
        "https://info.tsinghua.edu.cn{PORTAL_APP_DESCRIPTION_PATH}?yyfwid={clean_id}"
    ));
    let mut app_description = None;
    let mut desc_online_hint = None;

    if let Some(desc_raw) = app_desc_body {
        app_description = Some(parse_portal_app_description(&clean_id, desc_raw)?);
        if let Ok(Value::Object(obj)) = parse_info_json_payload(desc_raw, "portal_app_description") {
            if let Some(url) =
                first_string_field(&obj, &["introurl", "introUrl", "jsurl", "jsUrl", "fwjsurl"])
            {
                intro_url = Some(url);
            }
            desc_online_hint = first_bool_like_field(&obj, &["isOnline", "is_online", "sfzx", "sfsx"]);
        }
    }

    let mut roaming_url = None;
    let mut next_url = None;
    let mut redirect_online_hint = None;

    if let Some(redir_raw) = redirect_body {
        let payload = parse_info_json_payload(redir_raw, CTX)?;
        match payload {
            Value::Object(obj) => {
                roaming_url = first_string_field(
                    &obj,
                    &[
                        "roamingurl",
                        "roamingUrl",
                        "roaming_url",
                        "redirectUrl",
                        "url",
                    ],
                );
                next_url = first_string_field(
                    &obj,
                    &["nexturl", "nextUrl", "next_url", "targetUrl", "jumpUrl"],
                );
                if let Some(url) = first_string_field(
                    &obj,
                    &["introurl", "introUrl", "intro_url", "jsurl", "jsUrl"],
                ) {
                    intro_url = Some(url);
                }
                redirect_online_hint =
                    first_bool_like_field(&obj, &["isOnline", "is_online", "online", "sfzx", "sfsx"]);
            }
            Value::String(s) => {
                roaming_url = clean_nullable_text(&s);
            }
            Value::Null => {}
            _ => return Err(malformed(CTX, "expected JSON object, string, or null")),
        }
    }

    let is_online = redirect_online_hint
        .or_else(|| {
            if roaming_url.is_some() || next_url.is_some() {
                Some(true)
            } else {
                None
            }
        })
        .or(desc_online_hint)
        .unwrap_or(false);

    Ok(InfoServiceHallOnlineLaunch {
        app_id: clean_id,
        is_online,
        roaming_url,
        next_url,
        intro_url,
        app_description,
    })
}

/// Resolves online launch metadata for a service hall linked app (`yyfwid`) by
/// chaining `GET getYyfwjs?yyfwid={yyfwid}` and
/// `GET onlineAppRedirect?yyfwid={yyfwid}&machine=p`.
///
/// If `onlineAppRedirect` returns a non-auth business failure (for example,
/// when the application is offline or guide-only), this function still returns
/// `Ok(InfoServiceHallOnlineLaunch)` with `is_online: false` and the resolved
/// `intro_url` / `app_description`.
pub async fn resolve_service_hall_online_launch(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    yyfw_id: &str,
) -> Result<InfoServiceHallOnlineLaunch, InfoServiceHallError> {
    let clean_id = validate_identifier(yyfw_id, "yyfwid")?;
    let desc_query = build_app_description_query(&clean_id)?;
    let desc_refs: Vec<(&str, &str)> = desc_query
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let app_desc_body = session
        .get_portal_page(coordinator, PORTAL_APP_DESCRIPTION_PATH, &desc_refs)
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;

    let redirect_query = build_online_app_redirect_query(&clean_id)?;
    let redirect_refs: Vec<(&str, &str)> = redirect_query
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let redirect_body = session
        .get_portal_page(coordinator, PORTAL_ONLINE_APP_REDIRECT_PATH, &redirect_refs)
        .await
        .map_err(|err| InfoServiceHallError::Session {
            message: err.to_string(),
        })?;

    match parse_service_hall_online_launch(&clean_id, Some(&app_desc_body), Some(&redirect_body)) {
        Ok(launch) => Ok(launch),
        Err(InfoServiceHallError::BusinessFailure { .. }) => {
            parse_service_hall_online_launch(&clean_id, Some(&app_desc_body), None)
                .or_else(|_| parse_service_hall_online_launch(&clean_id, None, Some(&redirect_body)))
        }
        Err(err) => Err(err),
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const LIVE_COUNT_JSON: &str =
        r#"{"result":"success","msg":null,"object":{"xsSum":207,"xmSum":951,"fwlSum":30277}}"#;

    const LIVE_LIST_JSON: &str = r#"{
        "result":"success",
        "msg":null,
        "object":{
            "perPageNum":10,
            "totalRows":538,
            "totalPages":54,
            "currentPage":1,
            "resultList":[
                {
                    "sxid":"sx_abc123",
                    "sxbh":"L0252ZN007",
                    "sxmc":"学生在校证明办理",
                    "sxywmc":null,
                    "dwjc":"党政办",
                    "blxsmc":"线上申请、线下办理",
                    "yhlbm":"01,02",
                    "fwl":293,
                    "yyfwid":"yyfw_999",
                    "ckmc":"窗口服务区&amp;C5&amp;",
                    "blzt":"3",
                    "id":"rec_001"
                }
            ]
        }
    }"#;

    #[test]
    fn parses_live_service_count() {
        let count = parse_service_count(LIVE_COUNT_JSON).expect("valid count");
        assert_eq!(count.online_count, 207);
        assert_eq!(count.total_items, 951);
        assert_eq!(count.total_views, 30277);
    }

    #[test]
    fn parses_live_service_list_and_decodes_entities() {
        let page = parse_service_list(LIVE_LIST_JSON).expect("valid list");
        assert_eq!(page.current_page, 1);
        assert_eq!(page.per_page, 10);
        assert_eq!(page.total_rows, 538);
        assert_eq!(page.total_pages, 54);
        assert_eq!(page.items.len(), 1);

        let item = &page.items[0];
        assert_eq!(item.sxid, "sx_abc123");
        assert_eq!(item.id.as_deref(), Some("rec_001"));
        assert_eq!(item.code.as_deref(), Some("L0252ZN007"));
        assert_eq!(item.name, "学生在校证明办理");
        assert_eq!(item.english_name, None);
        assert_eq!(item.department.as_deref(), Some("党政办"));
        assert_eq!(item.handling_mode.as_deref(), Some("线上申请、线下办理"));
        assert_eq!(item.user_roles, vec!["01", "02"]);
        assert_eq!(item.raw_user_role_codes.as_deref(), Some("01,02"));
        assert_eq!(item.views, 293);
        assert_eq!(item.app_id.as_deref(), Some("yyfw_999"));
        assert_eq!(item.window_location.as_deref(), Some("窗口服务区&C5&"));
        assert_eq!(
            item.window_badges,
            vec![ServiceHallWindowBadge {
                area: "窗口服务区".to_owned(),
                window_code: Some("C5".to_owned()),
            }]
        );
        assert_eq!(item.status.as_deref(), Some("3"));
        assert_eq!(
            item.handling_status,
            Some(ServiceHallHandlingStatus::Available)
        );
        assert_eq!(
            item.detail_url,
            "https://info.tsinghua.edu.cn/f/service/detail/sx_abc123"
        );
    }

    #[test]
    fn parses_common_and_favorite_service_lists() {
        let common_json = r#"{
            "result":"success",
            "msg":null,
            "object":[
                {
                    "sxid":"sx_01",
                    "sxbh":"L001",
                    "sxmc":"成绩单打印",
                    "dwjc":"教务处",
                    "blxsmc":"全流程线上办理",
                    "yhlbm":"01",
                    "fwl":1200,
                    "yyfwid":"app_01",
                    "ckmc":"自助区",
                    "blzt":"3",
                    "id":"id_01"
                }
            ]
        }"#;
        let items = parse_service_items_list(common_json).expect("valid items");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].sxid, "sx_01");
        assert_eq!(items[0].views, 1200);
        assert_eq!(
            items[0].detail_url,
            "https://info.tsinghua.edu.cn/f/service/detail/sx_01"
        );
    }

    #[test]
    fn parses_service_init_codes() {
        let json = r#"{
            "result":"success",
            "msg":null,
            "object":{
                "yhlbList":[{"dm":"01","mc":"学生"},{"dm":"02","mc":"教职工"}],
                "ywlbList":[{"ywlbm":"001","ywlbmc":"教务教学"}],
                "blxsList":[{"code":"1","name":"线上办理"}],
                "fzdwList":[{"fzdwm":"D01","fzdwmc":"党政办"}]
            }
        }"#;
        let codes = parse_service_init_codes(json).expect("valid init codes");
        assert_eq!(codes.roles.len(), 2);
        assert_eq!(codes.roles[0].code, "01");
        assert_eq!(codes.roles[0].name, "学生");
        assert_eq!(codes.business_types[0].code, "001");
        assert_eq!(codes.handling_modes[0].name, "线上办理");
        assert_eq!(codes.departments[0].code, "D01");
    }

    #[test]
    fn parses_portal_app_description_object_and_string() {
        let obj_json = r#"{
            "result":"success",
            "msg":null,
            "object":{
                "yyfwid":"app_42",
                "yyfwmc":"网络学堂",
                "yyfwjs":"提供课程资料、作业与通知服务",
                "fzbmmc":"信息化技术中心",
                "lxdh":"62784859"
            }
        }"#;
        let desc = parse_portal_app_description("app_42", obj_json).expect("valid desc");
        assert_eq!(desc.app_id, "app_42");
        assert_eq!(desc.name.as_deref(), Some("网络学堂"));
        assert_eq!(desc.description, "提供课程资料、作业与通知服务");
        assert_eq!(desc.department.as_deref(), Some("信息化技术中心"));
        assert_eq!(desc.contact.as_deref(), Some("62784859"));

        let str_json = r#"{"result":"success","msg":null,"object":"纯文本应用介绍"}"#;
        let desc2 = parse_portal_app_description("app_42", str_json).expect("valid string desc");
        assert_eq!(desc2.description, "纯文本应用介绍");
    }

    #[test]
    fn parses_portal_search_history() {
        let json = r#"{
            "result":"success",
            "msg":null,
            "object":{
                "historyList":[
                    {"id":"1","ssnr":"成绩单","sssj":"2026-12-10 09:00:00","sslx":"all"},
                    {"id":"2","ssnr":"校历","sssj":"2026-12-09 08:30:00"}
                ],
                "hotList":["教务","财务","网络"]
            }
        }"#;
        let history = parse_portal_search_history(json).expect("valid history");
        assert_eq!(history.recent_queries, vec!["成绩单", "校历"]);
        assert_eq!(history.popular_queries, vec!["教务", "财务", "网络"]);
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[0].id.as_deref(), Some("1"));
        assert_eq!(
            history.entries[0].search_time.as_deref(),
            Some("2026-12-10 09:00:00")
        );
    }

    #[test]
    fn parses_portal_filter_tree_with_children() {
        let json = r#"{
            "result":"success",
            "msg":null,
            "object":{
                "ywlbList":[
                    {
                        "ywlbm":"01",
                        "ywlbmc":"教学教务",
                        "children":[
                            {"ywlbm":"0101","ywlbmc":"选课","parentCode":"01"}
                        ]
                    }
                ],
                "fzbmList":[
                    {"fzbmm":"D10","fzbmmc":"研究生院"}
                ]
            }
        }"#;
        let tree = parse_portal_filter_tree(json).expect("valid filter tree");
        assert_eq!(tree.categories.len(), 1);
        assert_eq!(tree.categories[0].code, "01");
        assert_eq!(tree.categories[0].children.len(), 1);
        assert_eq!(tree.categories[0].children[0].code, "0101");
        assert_eq!(
            tree.categories[0].children[0].parent_code.as_deref(),
            Some("01")
        );
        assert_eq!(tree.departments.len(), 1);
        assert_eq!(tree.departments[0].name, "研究生院");
    }

    #[test]
    fn builds_service_list_form_and_validates_bounds() {
        let query = InfoServiceHallQuery {
            current_page: 2,
            per_page_num: 20,
            keyword: Some("证明".to_owned()),
            role_code: Some("01".to_owned()),
            business_type_code: Some("YW01".to_owned()),
            handling_mode_code: Some("1".to_owned()),
            department_code: Some("D01".to_owned()),
            order_by: Some("fwl".to_owned()),
        };
        let form = build_service_list_form(&query).expect("valid form");
        assert_eq!(
            form,
            vec![
                ("page".to_owned(), "2".to_owned()),
                ("rows".to_owned(), "20".to_owned()),
                ("yhlbm".to_owned(), "01".to_owned()),
                ("ywlbm".to_owned(), "YW01".to_owned()),
                ("blxsm".to_owned(), "1".to_owned()),
                ("fzdwm".to_owned(), "D01".to_owned()),
                ("sidx".to_owned(), "fwl".to_owned()),
            ]
        );

        let bad_page = InfoServiceHallQuery {
            current_page: 0,
            ..Default::default()
        };
        assert!(matches!(
            build_service_list_form(&bad_page),
            Err(InfoServiceHallError::InvalidInput {
                field: "current_page",
                ..
            })
        ));
    }

    #[test]
    fn detail_url_validates_sxid() {
        assert_eq!(
            info_service_hall_detail_url("L0252ZN007").unwrap(),
            "https://info.tsinghua.edu.cn/f/service/detail/L0252ZN007"
        );
        assert!(info_service_hall_detail_url("../evil").is_err());
        assert!(info_service_hall_detail_url("   ").is_err());
    }

    #[test]
    fn rejects_html_login_and_business_failure() {
        let login_html = "<html><body><form action=\"https://id.tsinghua.edu.cn/do/off/ui/auth/login/check\"><input name=\"i_user\"></form></body></html>";
        assert_eq!(
            parse_service_count(login_html),
            Err(InfoServiceHallError::HtmlLoginPage)
        );

        let fail_json = r#"{"result":"error","msg":"请重新登录","object":null}"#;
        assert_eq!(
            parse_service_count(fail_json),
            Err(InfoServiceHallError::LoginRequired)
        );

        let biz_fail = r#"{"result":"error","msg":"参数错误","object":null}"#;
        assert_eq!(
            parse_service_count(biz_fail),
            Err(InfoServiceHallError::BusinessFailure {
                message: "参数错误".to_owned()
            })
        );
    }

    #[test]
    fn parses_service_search_tips_strings_and_objects() {
        let str_body = r#"{"result":"success","object":["成绩单打印","在读证明","成绩单打印"]}"#;
        let tips = parse_service_search_tips(str_body).expect("string tips");
        assert_eq!(tips.len(), 2);
        assert_eq!(tips[0].text, "成绩单打印");

        let obj_body = r#"{
            "result":"success",
            "object":[
                {"sxid":"SX-10","sxmc":"出国成绩单办理","ywlbmc":"教务服务"}
            ]
        }"#;
        let obj_tips = parse_service_search_tips(obj_body).expect("object tips");
        assert_eq!(obj_tips.len(), 1);
        assert_eq!(obj_tips[0].id.as_deref(), Some("SX-10"));
        assert_eq!(obj_tips[0].category.as_deref(), Some("教务服务"));
    }

    #[test]
    fn parses_service_departments_and_hall_notices() {
        let dep_body = r#"{
            "result":"success",
            "object":[
                {"dwnm":"100","dwmc":"教务处","sxCount":24},
                {"dwnm":"200","dwmc":"信息化技术中心","sxCount":15}
            ]
        }"#;
        let deps = parse_service_departments(dep_body).expect("departments");
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0].code, "100");
        assert_eq!(deps[0].name, "教务处");
        assert_eq!(deps[0].service_count, Some(24));

        let notice_body = r#"{
            "result":"success",
            "object":{
                "dataList":[
                    {
                        "xxid":"TZ-01",
                        "bt":"关于服务大厅寒假开放时间的通知",
                        "fbsj":"2026-01-10",
                        "fbdw":"师生综合服务大厅",
                        "xxlj":"/f/info/xxfb_fg/xnzx/template/detail?xxid=TZ-01",
                        "sfzd":"1"
                    }
                ]
            }
        }"#;
        let notices = parse_service_hall_notices(notice_body).expect("notices");
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].id, "TZ-01");
        assert!(notices[0].topped);
        assert_eq!(notices[0].source.as_deref(), Some("师生综合服务大厅"));
    }

    #[test]
    fn parses_live_service_hall_detail_with_real_online_keys() {
        let body = r#"{
            "result":"success",
            "msg":null,
            "object":{
                "sc":true,
                "sxb":{
                    "sxid":"sx_live_01",
                    "sxbh":"L0252ZN007",
                    "sxmc":"学生&ldquo;在校证明&rdquo;办理",
                    "sxywmc":"Enrollment Certificate",
                    "dwjc":"党政办",
                    "blxsmc":"线上申请、线下办理",
                    "ckmc":"窗口服务区&amp;C5&amp;",
                    "zxdh":"null",
                    "blurl":"https://info.tsinghua.edu.cn/online/cert",
                    "yyfwid":"yyfw_cert_01",
                    "sxsm":"用于证明学生在校学籍状态&hellip;",
                    "sxywsm":"Proof of active enrollment.",
                    "bltj":"在籍全日制学生",
                    "clqd":"学生证原件&nbsp;或身份证",
                    "clqdyw":"Student ID or National ID",
                    "sxxxsm":"<p>详细办事指南内容</p>",
                    "zysx":"请提前&mdash;预约",
                    "blsxmc":"其他",
                    "blsxqtmc":"2个工作日内",
                    "blsjmc":"null",
                    "blsjqtmc":"周一至周五 8:00-17:00",
                    "zhxgsj":"2026-11-20 14:30:00",
                    "blzt":"3",
                    "fwl":512
                },
                "bzbList":[
                    {
                        "sxbzid":"step_01",
                        "sxh":1,
                        "bzbt":"在线提交申请",
                        "bznr":"登录服务大厅填写表单",
                        "bzywbt":"Submit Online",
                        "bzywnr":"Fill in the online form"
                    },
                    {
                        "sxbzid":"step_02",
                        "sxh":2,
                        "bzbt":"窗口领取",
                        "bznr":"携带证件至C5窗口领取"
                    }
                ],
                "wjlbList":[
                    {
                        "wjid":"file_tpl_1",
                        "wjmc":"在校证明申请表.docx",
                        "wjlb":"1",
                        "wjlx":"2",
                        "url":null
                    },
                    {
                        "wjid":"file_ext_2",
                        "wjmc":"管理办法参考",
                        "wjlb":"2",
                        "wjlx":"1",
                        "url":"https://www.tsinghua.edu.cn/guide/policy"
                    }
                ],
                "xzdwList":[{"dwjc":"教务处"},{"dwmc":"研究生院"}],
                "yhlbList":[{"yhlbmc":"本科生"},{"yhlbmc":"研究生"}],
                "ywlbList":[{"ywlbmc":"学籍证明"}]
            }
        }"#;

        let detail = parse_service_hall_detail("sx_live_01", body).expect("valid live detail");
        assert_eq!(detail.sxid, "sx_live_01");
        assert_eq!(detail.name, "学生“在校证明”办理");
        assert_eq!(detail.phone, None);
        assert!(detail.is_favorited);
        assert_eq!(detail.summary.as_deref(), Some("用于证明学生在校学籍状态…"));
        assert_eq!(
            detail.english_summary.as_deref(),
            Some("Proof of active enrollment.")
        );
        assert_eq!(detail.materials.as_deref(), Some("学生证原件 或身份证"));
        assert_eq!(
            detail.english_materials.as_deref(),
            Some("Student ID or National ID")
        );
        assert_eq!(
            detail.full_guide_html.as_deref(),
            Some("<p>详细办事指南内容</p>")
        );
        assert_eq!(detail.notes.as_deref(), Some("请提前—预约"));
        assert_eq!(detail.processing_time_limit.as_deref(), Some("2个工作日内"));
        assert_eq!(
            detail.working_hours.as_deref(),
            Some("周一至周五 8:00-17:00")
        );
        assert_eq!(detail.assisting_departments, vec!["教务处", "研究生院"]);
        assert_eq!(detail.target_roles, vec!["本科生", "研究生"]);
        assert_eq!(detail.business_categories, vec!["学籍证明"]);
        assert_eq!(detail.updated_at.as_deref(), Some("2026-11-20 14:30:00"));
        assert_eq!(
            detail.handling_status,
            Some(ServiceHallHandlingStatus::Available)
        );
        assert_eq!(
            detail.window_badges,
            vec![ServiceHallWindowBadge {
                area: "窗口服务区".to_owned(),
                window_code: Some("C5".to_owned()),
            }]
        );

        assert_eq!(detail.process_steps.len(), 2);
        assert_eq!(detail.process_steps[0].id.as_deref(), Some("step_01"));
        assert_eq!(detail.process_steps[0].order, Some(1));
        assert_eq!(detail.process_steps[0].title, "在线提交申请");
        assert_eq!(
            detail.process_steps[0].description.as_deref(),
            Some("登录服务大厅填写表单")
        );
        assert_eq!(
            detail.process_steps[0].english_title.as_deref(),
            Some("Submit Online")
        );
        assert_eq!(
            detail.process_steps[0].english_description.as_deref(),
            Some("Fill in the online form")
        );

        assert_eq!(detail.attachments.len(), 2);
        let tpl = &detail.attachments[0];
        assert_eq!(tpl.file_id, "file_tpl_1");
        assert_eq!(tpl.name, "在校证明申请表.docx");
        assert_eq!(
            tpl.category,
            Some(ServiceHallAttachmentCategory::MaterialTemplate)
        );
        assert_eq!(tpl.kind, Some(ServiceHallAttachmentKind::FileDownload));
        assert_eq!(
            tpl.download_url,
            "https://info.tsinghua.edu.cn/b/info/wj/download/file_tpl_1"
        );
        assert_eq!(
            tpl.preview_url.as_deref(),
            Some("https://info.tsinghua.edu.cn/f/wj/openNewWindow?fileId=file_tpl_1")
        );

        let ext = &detail.attachments[1];
        assert_eq!(ext.file_id, "file_ext_2");
        assert_eq!(ext.name, "管理办法参考");
        assert_eq!(
            ext.category,
            Some(ServiceHallAttachmentCategory::ReferenceDocument)
        );
        assert_eq!(ext.kind, Some(ServiceHallAttachmentKind::OnlineLink));
        assert_eq!(ext.download_url, "https://www.tsinghua.edu.cn/guide/policy");
        assert_eq!(ext.preview_url, None);
        assert_eq!(
            ext.external_url.as_deref(),
            Some("https://www.tsinghua.edu.cn/guide/policy")
        );
    }

    #[test]
    fn parses_legacy_service_hall_detail_keys_for_backward_compat() {
        let legacy_body = r#"{
            "result":"success",
            "object":{
                "sfsc":"1",
                "sxid":"sx_legacy",
                "sxmc":"旧版事项",
                "sxjj":"旧版说明",
                "blcl":"旧版材料",
                "blzt":"1",
                "blbzList":[{"bzmc":"步骤一","bzsm":"内容一"}],
                "fjList":[{"fjid":"f1","fjmc":"附件一.pdf"}]
            }
        }"#;
        let detail = parse_service_hall_detail("sx_legacy", legacy_body).expect("legacy detail");
        assert!(detail.is_favorited);
        assert_eq!(detail.summary.as_deref(), Some("旧版说明"));
        assert_eq!(detail.materials.as_deref(), Some("旧版材料"));
        assert_eq!(
            detail.handling_status,
            Some(ServiceHallHandlingStatus::GuideOnly)
        );
        assert_eq!(detail.process_steps.len(), 1);
        assert_eq!(detail.process_steps[0].title, "步骤一");
        assert_eq!(detail.attachments.len(), 1);
        assert_eq!(
            detail.attachments[0].download_url,
            "https://info.tsinghua.edu.cn/b/info/wj/download/f1"
        );
    }

    #[test]
    fn allows_empty_query_for_search_tips_and_parses_live_groups() {
        assert_eq!(validate_search_tips_query("").unwrap(), "");
        assert_eq!(validate_search_tips_query("   ").unwrap(), "");
        assert_eq!(validate_search_tips_query("  成绩单  ").unwrap(), "成绩单");
        assert!(validate_search_tips_query("bad\nquery").is_err());

        let live_empty_wd = r#"{
            "result":"success",
            "object":{
                "cyfw":[{"sxid":"sx_1","sxmc":"成绩单打印"}],
                "zjss":["校历"],
                "djcs":["在读证明","校园卡"]
            }
        }"#;
        let tips = parse_service_search_tips(live_empty_wd).expect("live grouped tips");
        assert_eq!(tips.len(), 4);
        assert_eq!(tips[0].category.as_deref(), Some("cyfw"));
        assert_eq!(tips[0].id.as_deref(), Some("sx_1"));
        assert_eq!(tips[1].category.as_deref(), Some("zjss"));
        assert_eq!(tips[2].category.as_deref(), Some("djcs"));
    }

    #[test]
    fn builds_service_search_request_with_wd_in_query() {
        let (form, query) = build_service_search_request("成绩单", 2, 20).expect("valid search");
        assert_eq!(
            form,
            vec![
                ("page".to_owned(), "2".to_owned()),
                ("rows".to_owned(), "20".to_owned()),
            ]
        );
        assert_eq!(query, vec![("wd".to_owned(), "成绩单".to_owned())]);
        assert!(build_service_search_request("   ", 1, 10).is_err());
        assert!(build_service_search_request("成绩单", 0, 10).is_err());
    }

    #[test]
    fn decodes_extended_html_entities() {
        let raw = "&ldquo;清华&rdquo;&lsquo;服务&rsquo;&mdash;大厅&ndash;指南&hellip;&nbsp;v1";
        assert_eq!(
            decode_basic_html_entities(raw),
            "“清华”‘服务’—大厅–指南… v1"
        );
    }

    #[test]
    fn parses_window_badges_and_handling_status() {
        assert_eq!(
            parse_window_badges("窗口服务区&amp;C5&amp;"),
            vec![ServiceHallWindowBadge {
                area: "窗口服务区".to_owned(),
                window_code: Some("C5".to_owned()),
            }]
        );
        assert_eq!(
            parse_window_badges("窗口服务区&amp;C5&amp;，综合区&amp;A1&amp;"),
            vec![
                ServiceHallWindowBadge {
                    area: "窗口服务区".to_owned(),
                    window_code: Some("C5".to_owned()),
                },
                ServiceHallWindowBadge {
                    area: "综合区".to_owned(),
                    window_code: Some("A1".to_owned()),
                },
            ]
        );
        assert_eq!(
            parse_window_badges("自助区"),
            vec![ServiceHallWindowBadge {
                area: "自助区".to_owned(),
                window_code: None,
            }]
        );
        assert!(parse_window_badges("null").is_empty());

        assert_eq!(
            ServiceHallHandlingStatus::from_blzt("1"),
            Some(ServiceHallHandlingStatus::GuideOnly)
        );
        assert_eq!(
            ServiceHallHandlingStatus::from_blzt("2"),
            Some(ServiceHallHandlingStatus::EntryDisabled)
        );
        assert_eq!(
            ServiceHallHandlingStatus::from_blzt("3"),
            Some(ServiceHallHandlingStatus::Available)
        );
        assert_eq!(ServiceHallHandlingStatus::from_blzt("null"), None);
    }

    #[test]
    fn builds_service_init_code_form_with_optional_yhlbm() {
        assert_eq!(build_service_init_code_form(None).unwrap(), vec![]);
        assert_eq!(build_service_init_code_form(Some("  ")).unwrap(), vec![]);
        assert_eq!(
            build_service_init_code_form(Some("01")).unwrap(),
            vec![("yhlbm".to_owned(), "01".to_owned())]
        );
    }

    #[test]
    fn builds_and_validates_feedback_form() {
        assert_eq!(
            ServiceHallFeedbackRating::from_wire("complex").unwrap(),
            ServiceHallFeedbackRating::Complex
        );
        assert!(ServiceHallFeedbackRating::from_wire("bad").is_err());

        let form = build_service_hall_feedback_form(
            "sx_01",
            ServiceHallFeedbackRating::Good,
            Some("流程清晰"),
        )
        .expect("valid feedback");
        assert_eq!(
            form,
            vec![
                ("sxid".to_owned(), "sx_01".to_owned()),
                ("fknr".to_owned(), "good".to_owned()),
                ("fkbc".to_owned(), "流程清晰".to_owned()),
            ]
        );

        let exact_200 = "字".repeat(200);
        assert!(
            build_service_hall_feedback_form(
                "sx_01",
                ServiceHallFeedbackRating::Improve,
                Some(&exact_200)
            )
            .is_ok()
        );
        let over_200 = "字".repeat(201);
        assert!(matches!(
            build_service_hall_feedback_form(
                "sx_01",
                ServiceHallFeedbackRating::Other,
                Some(&over_200)
            ),
            Err(InfoServiceHallError::InvalidInput { field: "fkbc", .. })
        ));
    }

    #[test]
    fn builds_and_validates_detail_log_form() {
        let default_form =
            build_service_hall_detail_log_form("sx_01", None, None).expect("default log form");
        assert_eq!(
            default_form,
            vec![
                ("sxid".to_owned(), "sx_01".to_owned()),
                (
                    "url".to_owned(),
                    "https://info.tsinghua.edu.cn/f/service/detail/sx_01".to_owned()
                ),
                ("reqtype".to_owned(), "pc".to_owned()),
            ]
        );

        let custom_form = build_service_hall_detail_log_form(
            "sx_01",
            Some("https://info.tsinghua.edu.cn/f/service/detail/sx_01?from=search"),
            Some("mobile"),
        )
        .expect("custom log form");
        assert_eq!(custom_form[2], ("reqtype".to_owned(), "mobile".to_owned()));
        assert!(build_service_hall_detail_log_form("../bad", None, None).is_err());
    }

    #[test]
    fn parses_service_hall_online_launch_online_and_offline() {
        let desc_json = r#"{
            "result":"success",
            "object":{
                "yyfwid":"yyfw_100",
                "yyfwmc":"在线证明系统",
                "yyfwjs":"提供自助证明开具",
                "fzbmmc":"教务处"
            }
        }"#;
        let redirect_json = r#"{
            "result":"success",
            "object":{
                "roamingurl":"https://info.tsinghua.edu.cn/roam?ticket=abc",
                "nexturl":"https://cert.tsinghua.edu.cn/apply"
            }
        }"#;
        let launch =
            parse_service_hall_online_launch("yyfw_100", Some(desc_json), Some(redirect_json))
                .expect("online launch");
        assert_eq!(launch.app_id, "yyfw_100");
        assert!(launch.is_online);
        assert_eq!(
            launch.roaming_url.as_deref(),
            Some("https://info.tsinghua.edu.cn/roam?ticket=abc")
        );
        assert_eq!(
            launch.next_url.as_deref(),
            Some("https://cert.tsinghua.edu.cn/apply")
        );
        assert_eq!(
            launch.intro_url.as_deref(),
            Some("https://info.tsinghua.edu.cn/b/yyfw/vyyfwxx/info/portal_fg/teacher/getYyfwjs?yyfwid=yyfw_100")
        );
        assert_eq!(
            launch
                .app_description
                .as_ref()
                .and_then(|d| d.name.as_deref()),
            Some("在线证明系统")
        );

        let offline = parse_service_hall_online_launch("yyfw_100", Some(desc_json), None)
            .expect("offline fallback");
        assert!(!offline.is_online);
        assert_eq!(offline.roaming_url, None);
        assert_eq!(offline.next_url, None);
        assert!(offline.intro_url.is_some());

        let redirect_q = build_online_app_redirect_query("yyfw_100").expect("redirect query");
        assert_eq!(
            redirect_q,
            vec![
                ("yyfwid".to_owned(), "yyfw_100".to_owned()),
                ("machine".to_owned(), "p".to_owned()),
            ]
        );
    }
}
