//! Tsinghua INFO Department Portal (`xxfb_fg/bmsymbb/*` +
//! `gxfw_fg/common/{is,add,del}Favorite/departmentcode/{code}`) protocol
//! definitions, path builders, strict JSON/HTML parsers, and `InfoSessionAdapter`
//! async helpers.

use std::collections::HashSet;

use reqwest::header::LOCATION;
use reqwest::{Method, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::info_session::InfoSessionAdapter;
use crate::session::SessionCoordinator;

// ---------------------------------------------------------------------------
// Endpoint path constants
// ---------------------------------------------------------------------------

/// Department portal column article list endpoint (`POST` with `code`, `lmid`, `lmmc`, `dwh`).
pub const DEPARTMENT_INFO_PATH: &str = "/b/xxfb_fg/bmsymbb/getDepartmentInfo";

/// Department portal template endpoint (`POST ?type=zs&code={code}`), returning
/// HTML-encoded template `object.zsnr` with `.lanmu` columns, `#lunbo` carousel
/// `lmid`, sidebar `.btn[id="<xxid>"]` buttons, and `/f/image/<btwjid>` QR codes.
pub const DEPARTMENT_TEMPLATE_PATH: &str = "/b/xxfb_fg/bmsymbb/getBmmbinfo";

/// Department portal sidebar link resolver (`POST` JSON array of `xxid` strings).
pub const DEPARTMENT_SIDEBAR_LINKS_PATH: &str = "/b/xxfb_fg/bmsymbb/getZyHref";

/// Department portal banner/carousel rotation items endpoint (`POST` with `lmid`).
pub const DEPARTMENT_ROTATIONS_PATH: &str = "/b/xxfb_fg/bmsymbb/department/rotationList";

/// Legacy department portal column list endpoint (`GET ?dwh={dwh}`).
/// Note: returns HTTP 403 for standard student/faculty accounts; use
/// [`DEPARTMENT_TEMPLATE_PATH`] instead.
pub const DEPARTMENT_COLUMNS_PATH: &str = "/b/xxfb_fg/bmsymbb/department/getLmListByDwh";

/// Department directory route redirect endpoint (`/f/info/route?id=route<32hex>`).
pub const DEPARTMENT_ROUTE_PATH: &str = "/f/info/route";

/// Check whether a department is favorited (`/{code}`).
pub const DEPARTMENT_IS_FAVORITE_PREFIX: &str = "/b/info/gxfw_fg/common/isFavorite/departmentcode";

/// Add a department to favorites (`/{code}`).
pub const DEPARTMENT_ADD_FAVORITE_PREFIX: &str =
    "/b/info/gxfw_fg/common/addFavorite/departmentcode";

/// Remove a department from favorites (`/{code}`).
pub const DEPARTMENT_DEL_FAVORITE_PREFIX: &str =
    "/b/info/gxfw_fg/common/delFavorite/departmentcode";

/// Canonical INFO news article ID listing the Tsinghua department directory.
pub const DEPARTMENT_DIRECTORY_XXID: &str = "372d05527bf1574c017bf16bfa0d0000";

/// Detail endpoint used to fetch the Tsinghua department directory.
pub const DEPARTMENT_DIRECTORY_DETAIL_PATH: &str = "/b/info/xxfb_fg/xnzx/template/detail";

/// Paginated news listing endpoint for a department sub-site (`POST ?oType=bm&lydw=...`).
pub const DEPARTMENT_NEWS_MORE_PATH: &str = "/b/info/xxfb_fg/xnzx/template/more";

/// Recent news items scoped to a department (`POST`).
pub const DEPARTMENT_RECENT_INFO_PATH: &str =
    "/b/xnzx/search/info/xxfb_fg/teacher/getRecentlyInfo";

/// Apps scoped to one or more responsible department codes (`POST` JSON `fzbmmArray`).
pub const DEPARTMENT_APPS_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getAppList";

/// Total count of apps scoped to one or more responsible department codes (`POST` JSON `fzbmmArray`).
pub const DEPARTMENT_APPS_SIZE_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getAppSize";

/// Monthly campus events scoped to a department (`POST` form `cjf={code}`).
pub const DEPARTMENT_EVENTS_MONTH_PATH: &str = "/b/hdrc_fg/index/month";

/// Daily campus events scoped to a department (`POST` form `cjf={code}`).
pub const DEPARTMENT_EVENTS_DAY_PATH: &str = "/b/hdrc_fg/index/day";

const INFO_PORTAL_ORIGIN: &str = "https://info.tsinghua.edu.cn";
const MAX_RESPONSE_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_ID_CHARS: usize = 128;
const MAX_ROUTE_REDIRECT_HOPS: usize = 5;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Errors produced while validating inputs, executing department portal
/// requests, or parsing INFO department portal responses.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InfoDepartmentError {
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

    #[error("INFO department portal returned a business failure: {message}")]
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

    #[error("INFO department session request failed: {message}")]
    Session { message: String },
}

// ---------------------------------------------------------------------------
// Typed DTOs
// ---------------------------------------------------------------------------

/// Metadata and assembled overview for a Tsinghua department portal page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentInfo {
    pub code: String,
    pub dwh: Option<String>,
    pub name: String,
    pub english_name: Option<String>,
    pub description: Option<String>,
    pub logo_url: Option<String>,
    pub banner_url: Option<String>,
    pub website_url: Option<String>,
    pub contact_phone: Option<String>,
    pub contact_email: Option<String>,
    pub address: Option<String>,
    /// Columns parsed from the department template (`.lanmu`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<DepartmentColumn>,
    /// Sidebar quick links resolved via `getZyHref`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidebar_links: Vec<DepartmentSidebarLink>,
    /// Carousel `lmid` parsed from `#lunbo`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_lmid: Option<String>,
    /// QR code image paths (`/f/image/<btwjid>`) parsed from the template.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qr_code_urls: Vec<String>,
}

/// Carousel/rotation banner item from [`DEPARTMENT_ROTATIONS_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentRotationItem {
    pub id: String,
    pub title: String,
    pub image_url: Option<String>,
    pub link_url: Option<String>,
    pub sort_order: Option<i64>,
}

/// News/information column belonging to a department.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentColumn {
    pub lmid: String,
    pub name: String,
    pub english_name: Option<String>,
    pub dwh: Option<String>,
    pub parent_id: Option<String>,
    pub sort_order: Option<i64>,
    pub url: Option<String>,
}

/// One article entry returned by [`DEPARTMENT_INFO_PATH`] (`getDepartmentInfo`)
/// or [`DEPARTMENT_NEWS_MORE_PATH`] (`template/more?oType=bm`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentColumnArticle {
    pub xxid: String,
    pub title: String,
    pub publish_time: Option<String>,
    pub department_name: Option<String>,
    pub lmid: Option<String>,
    pub lmmc: Option<String>,
    pub url: Option<String>,
    pub is_top: bool,
    pub is_new: bool,
    pub read_count: Option<i64>,
}

/// Sidebar quick-link entry returned by [`DEPARTMENT_SIDEBAR_LINKS_PATH`] (`getZyHref`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentSidebarLink {
    pub xxid: String,
    pub title: String,
    pub url: Option<String>,
    pub url_mobile: Option<String>,
    pub btwjid: Option<String>,
}

/// Parsed department portal template returned by [`DEPARTMENT_TEMPLATE_PATH`]
/// (`getBmmbinfo?type=zs&code={code}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentTemplate {
    pub code: String,
    pub dwh: Option<String>,
    pub name: Option<String>,
    pub english_name: Option<String>,
    pub description: Option<String>,
    pub logo_url: Option<String>,
    pub banner_url: Option<String>,
    pub columns: Vec<DepartmentColumn>,
    pub rotation_lmid: Option<String>,
    pub sidebar_button_ids: Vec<String>,
    pub qr_code_urls: Vec<String>,
    pub raw_html: String,
}

/// Result of resolving a `/f/info/route?id=route<32hex>` department route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentRouteResolution {
    pub route_id: Option<String>,
    pub target_url: String,
    pub department_code: Option<String>,
    pub is_external: bool,
    pub status_code: u16,
}

/// Paginated news response for a department sub-site from
/// [`DEPARTMENT_NEWS_MORE_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentNewsPage {
    pub current_page: u32,
    pub page_size: u32,
    pub total_count: Option<u64>,
    pub total_pages: Option<u64>,
    pub items: Vec<DepartmentColumnArticle>,
}

/// One portal app belonging to a department from [`DEPARTMENT_APPS_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentAppItem {
    pub yyfwid: String,
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub department_name: Option<String>,
    pub department_code: Option<String>,
    pub icon_url: Option<String>,
    pub url: Option<String>,
    pub is_favorite: bool,
}

/// Paginated department apps response from [`DEPARTMENT_APPS_PATH`] and
/// optional [`DEPARTMENT_APPS_SIZE_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentAppsPage {
    pub current_page: u32,
    pub total_count: Option<u64>,
    pub items: Vec<DepartmentAppItem>,
}

/// Campus event item scoped to a department (`cjf={code}`) from
/// [`DEPARTMENT_EVENTS_MONTH_PATH`] or [`DEPARTMENT_EVENTS_DAY_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentEventItem {
    pub id: String,
    pub title: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub date: Option<String>,
    pub location: Option<String>,
    pub organizer: Option<String>,
    pub category: Option<String>,
    pub url: Option<String>,
}

/// Outcome of a department favorite write endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentWriteResult {
    pub success: bool,
    pub message: Option<String>,
}

// ---------------------------------------------------------------------------
// Path & query builders
// ---------------------------------------------------------------------------

/// Builds `/b/info/gxfw_fg/common/isFavorite/departmentcode/{code}`.
pub fn build_department_is_favorite_path(code: &str) -> Result<String, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    Ok(format!("{DEPARTMENT_IS_FAVORITE_PREFIX}/{code}"))
}

/// Builds `/b/info/gxfw_fg/common/addFavorite/departmentcode/{code}`.
pub fn build_department_add_favorite_path(code: &str) -> Result<String, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    Ok(format!("{DEPARTMENT_ADD_FAVORITE_PREFIX}/{code}"))
}

/// Builds `/b/info/gxfw_fg/common/delFavorite/departmentcode/{code}`.
pub fn build_department_del_favorite_path(code: &str) -> Result<String, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    Ok(format!("{DEPARTMENT_DEL_FAVORITE_PREFIX}/{code}"))
}

// ---------------------------------------------------------------------------
// Strict response parsers
// ---------------------------------------------------------------------------

/// Parses department metadata from [`DEPARTMENT_INFO_PATH`].
pub fn parse_department_info(
    body: &str,
    fallback_code: &str,
) -> Result<DepartmentInfo, InfoDepartmentError> {
    const CTX: &str = "department_info";
    let payload = parse_info_json_payload(body, CTX)?;
    let obj = payload
        .as_object()
        .ok_or_else(|| malformed(CTX, "expected department info object"))?;

    let inner = obj
        .get("department")
        .or_else(|| obj.get("bmInfo"))
        .or_else(|| obj.get("info"))
        .and_then(Value::as_object)
        .unwrap_or(obj);

    let code = first_string_field(inner, &["departmentCode", "departmentcode", "code", "bmdm", "dwnm"])
        .unwrap_or_else(|| fallback_code.trim().to_owned());
    let dwh = first_string_field(inner, &["dwh", "dwnm", "orgCode", "deptId"]);
    let name = first_string_field(inner, &["dwmc", "bmmc", "name", "mc", "departmentName", "title"])
        .ok_or_else(|| malformed(CTX, "department info missing name"))?;

    Ok(DepartmentInfo {
        code,
        dwh,
        name,
        english_name: first_string_field(inner, &["ywmc", "enName", "englishName", "dwmcEn"]),
        description: first_string_field(inner, &["jj", "bmjj", "dwjj", "description", "intro", "remark"]),
        logo_url: first_string_field(inner, &["logo", "logoUrl", "tbUrl", "iconUrl"]),
        banner_url: first_string_field(inner, &["banner", "bannerUrl", "bgUrl", "tplj"]),
        website_url: first_string_field(inner, &["wz", "website", "url", "homeUrl", "gwUrl"]),
        contact_phone: first_string_field(inner, &["lxdh", "dh", "phone", "tel"]),
        contact_email: first_string_field(inner, &["email", "yx", "lxyx", "mail"]),
        address: first_string_field(inner, &["dz", "bgdz", "address", "location"]),
        columns: Vec::new(),
        sidebar_links: Vec::new(),
        rotation_lmid: None,
        qr_code_urls: Vec::new(),
    })
}

/// Parses department portal rotation/carousel banners from
/// [`DEPARTMENT_ROTATIONS_PATH`] (`object.dataList` or top-level array).
pub fn parse_department_rotations(
    body: &str,
) -> Result<Vec<DepartmentRotationItem>, InfoDepartmentError> {
    const CTX: &str = "department_rotations";
    let payload = parse_info_json_payload(body, CTX)?;
    let arr = extract_array(&payload, &["dataList", "rotationList", "bannerList", "list", "rows", "data"])
        .ok_or_else(|| malformed(CTX, "missing rotation list array"))?;

    let mut out = Vec::with_capacity(arr.len());
    for (idx, entry) in arr.iter().enumerate() {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(CTX, "rotation item must be an object"))?;
        let id = first_string_field(obj, &["id", "lbid", "bannerId", "xxid", "tpid"])
            .unwrap_or_else(|| format!("rotation-{idx}"));
        let title = first_string_field(obj, &["bt", "title", "mc", "name", "alt"]).unwrap_or_default();
        let image_url = first_string_field(
            obj,
            &["tplj", "imgUrl", "imageUrl", "picUrl", "tpdz", "imgPath", "btwjid", "wjid"],
        )
        .map(|raw| {
            if raw.starts_with('/') || raw.starts_with("http://") || raw.starts_with("https://") {
                raw
            } else if obj.get("btwjid").is_some() || obj.get("wjid").is_some() {
                format!("/f/image/{raw}")
            } else {
                raw
            }
        });
        let link_url = first_string_field(
            obj,
            &["ljdz", "linkUrl", "href", "jumpUrl", "tzdz", "xxlj", "url"],
        )
        .or_else(|| {
            first_string_field(obj, &["xxid"])
                .map(|xxid| format!("/f/info/xxfb_fg/xnzx/template/detail?xxid={xxid}"))
        });
        let sort_order = first_i64_field(obj, &["px", "sort", "orderNum", "xh"]);
        out.push(DepartmentRotationItem {
            id,
            title,
            image_url,
            link_url,
            sort_order,
        });
    }
    Ok(out)
}

/// Parses department portal columns from [`DEPARTMENT_COLUMNS_PATH`].
pub fn parse_department_columns(
    body: &str,
) -> Result<Vec<DepartmentColumn>, InfoDepartmentError> {
    const CTX: &str = "department_columns";
    let payload = parse_info_json_payload(body, CTX)?;
    let arr = extract_array(&payload, &["lmList", "columnList", "dataList", "list", "rows", "data"])
        .ok_or_else(|| malformed(CTX, "missing column list array"))?;

    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(CTX, "column item must be an object"))?;
        let lmid = first_string_field(obj, &["lmid", "lmId", "id", "code"])
            .ok_or_else(|| malformed(CTX, "column item missing lmid"))?;
        let name = first_string_field(obj, &["lmmc", "mc", "name", "title", "label"])
            .unwrap_or_else(|| lmid.clone());
        let english_name = first_string_field(obj, &["lmmcEn", "ywmc", "enName", "englishName"]);
        let dwh = first_string_field(obj, &["dwh", "dwnm", "deptCode"]);
        let parent_id = first_string_field(obj, &["flmid", "parentId", "pid"]);
        let sort_order = first_i64_field(obj, &["px", "sort", "orderNum", "xh"]);
        let url = first_string_field(obj, &["url", "ljdz", "href", "linkUrl"]);
        out.push(DepartmentColumn {
            lmid,
            name,
            english_name,
            dwh,
            parent_id,
            sort_order,
            url,
        });
    }
    Ok(out)
}

/// Parses the boolean favorite status from
/// `/b/info/gxfw_fg/common/isFavorite/departmentcode/{code}`.
pub fn parse_department_is_favorite(body: &str) -> Result<bool, InfoDepartmentError> {
    const CTX: &str = "department_is_favorite";
    let payload = parse_info_json_payload(body, CTX)?;
    match &payload {
        Value::Bool(flag) => Ok(*flag),
        Value::Number(num) => Ok(num.as_i64().unwrap_or(0) != 0),
        Value::String(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "y" => Ok(true),
            "false" | "0" | "no" | "n" | "" => Ok(false),
            other => Err(malformed(CTX, format!("unexpected boolean string: {other}"))),
        },
        Value::Object(obj) => {
            for key in ["isFavorite", "favorite", "sfsc", "favorited", "flag", "status"] {
                if let Some(val) = obj.get(key) {
                    if let Some(b) = value_as_bool(val) {
                        return Ok(b);
                    }
                }
            }
            Err(malformed(CTX, "favorite status object missing boolean flag"))
        }
        Value::Null => Ok(false),
        _ => Err(malformed(CTX, "unexpected payload type for isFavorite")),
    }
}

/// Parses the write response from `addFavorite/departmentcode/{code}` or
/// `delFavorite/departmentcode/{code}`.
pub fn parse_department_write_result(
    body: &str,
) -> Result<DepartmentWriteResult, InfoDepartmentError> {
    const CTX: &str = "department_favorite_write";
    let root = parse_raw_json_root(body, CTX)?;
    let Some(obj) = root.as_object() else {
        return Err(malformed(CTX, "expected JSON object for write result"));
    };
    let message = first_string_field(obj, &["msg", "message", "errorMsg", "errMsg"]);
    if let Some(msg) = message.as_deref() {
        if looks_like_login_message(msg) {
            return Err(InfoDepartmentError::LoginRequired);
        }
    }
    if let Some(result_str) = obj.get("result").and_then(Value::as_str) {
        let lower = result_str.trim().to_ascii_lowercase();
        if lower == "success" || lower == "ok" || lower == "true" {
            return Ok(DepartmentWriteResult {
                success: true,
                message,
            });
        }
        return Err(InfoDepartmentError::BusinessFailure {
            message: message.unwrap_or_else(|| format!("result={result_str}")),
        });
    }
    if let Some(success) = obj.get("success").and_then(Value::as_bool) {
        if success {
            return Ok(DepartmentWriteResult {
                success: true,
                message,
            });
        }
        return Err(InfoDepartmentError::BusinessFailure {
            message: message.unwrap_or_else(|| "success=false".to_owned()),
        });
    }
    Err(malformed(CTX, "write response missing result/success field"))
}

/// Parses column article entries from [`DEPARTMENT_INFO_PATH`]
/// (`POST /b/xxfb_fg/bmsymbb/getDepartmentInfo`, `object.dataList`).
pub fn parse_department_column_articles(
    body: &str,
) -> Result<Vec<DepartmentColumnArticle>, InfoDepartmentError> {
    const CTX: &str = "department_column_articles";
    let payload = parse_info_json_payload(body, CTX)?;
    let arr = extract_array(&payload, &["dataList", "list", "rows", "data", "xxList"])
        .ok_or_else(|| malformed(CTX, "missing column articles dataList array"))?;
    parse_article_items(arr, CTX)
}

/// Parses department portal template metadata, `.lanmu` columns, `#lunbo`
/// carousel `lmid`, sidebar `.btn[id="<xxid>"]` quick-button IDs, and
/// `/f/image/<btwjid>` QR code URLs from [`DEPARTMENT_TEMPLATE_PATH`]
/// (`POST /b/xxfb_fg/bmsymbb/getBmmbinfo?type=zs&code={code}`).
pub fn parse_department_template(
    body: &str,
    fallback_code: &str,
) -> Result<DepartmentTemplate, InfoDepartmentError> {
    const CTX: &str = "department_template";
    let payload = parse_info_json_payload(body, CTX)?;
    let obj = payload
        .as_object()
        .ok_or_else(|| malformed(CTX, "expected template object"))?;

    let code = first_string_field(obj, &["code", "departmentCode", "bmdm", "dwh", "dwnm"])
        .unwrap_or_else(|| fallback_code.trim().to_owned());
    let dwh = first_string_field(obj, &["dwh", "dwnm", "bmdm", "code"])
        .or_else(|| Some(code.clone()));

    let raw_zsnr = first_string_field(obj, &["zsnr", "mbnr", "html", "nr", "content"])
        .unwrap_or_default();
    let decoded_html = decode_template_html(&raw_zsnr);

    let (columns, rotation_lmid, sidebar_button_ids, qr_code_urls, html_name) =
        parse_department_template_html(&decoded_html, dwh.as_deref());

    let name = first_string_field(
        obj,
        &["bmmc", "dwmc", "mbmc", "name", "mc", "departmentName", "title"],
    )
    .or(html_name);

    Ok(DepartmentTemplate {
        code,
        dwh,
        name,
        english_name: first_string_field(obj, &["ywmc", "enName", "englishName", "dwmcEn"]),
        description: first_string_field(
            obj,
            &["jj", "bmjj", "dwjj", "description", "intro", "remark"],
        ),
        logo_url: first_string_field(obj, &["logo", "logoUrl", "tbUrl", "iconUrl"]),
        banner_url: first_string_field(obj, &["banner", "bannerUrl", "bgUrl", "tplj"]),
        columns,
        rotation_lmid,
        sidebar_button_ids,
        qr_code_urls,
        raw_html: decoded_html,
    })
}

/// Parses sidebar quick-link entries returned by [`DEPARTMENT_SIDEBAR_LINKS_PATH`]
/// (`POST /b/xxfb_fg/bmsymbb/getZyHref`).
pub fn parse_department_sidebar_links(
    body: &str,
) -> Result<Vec<DepartmentSidebarLink>, InfoDepartmentError> {
    const CTX: &str = "department_sidebar_links";
    let payload = parse_info_json_payload(body, CTX)?;
    let arr = extract_array(&payload, &["dataList", "list", "rows", "data", "zyList"])
        .ok_or_else(|| malformed(CTX, "missing sidebar links array"))?;

    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(CTX, "sidebar link item must be an object"))?;
        let xxid = first_string_field(obj, &["xxid", "id", "xxId"])
            .ok_or_else(|| malformed(CTX, "sidebar link item missing xxid"))?;
        let title = first_string_field(obj, &["bt", "title", "mc", "name"]).unwrap_or_default();
        let url = first_string_field(obj, &["url", "href", "ljdz", "pcUrl"]);
        let url_mobile = first_string_field(
            obj,
            &["url_mobile", "urlMobile", "mobileUrl", "ydUrl", "sjUrl"],
        );
        let btwjid = first_string_field(obj, &["btwjid", "btWjid", "wjid", "imageId"]);
        out.push(DepartmentSidebarLink {
            xxid,
            title,
            url,
            url_mobile,
            btwjid,
        });
    }
    Ok(out)
}

/// Assembles a backward-compatible [`DepartmentInfo`] overview from a parsed
/// [`DepartmentTemplate`] (`getBmmbinfo`) and resolved [`DepartmentSidebarLink`]
/// entries (`getZyHref`).
pub fn assemble_department_info(
    template: &DepartmentTemplate,
    sidebar_links: &[DepartmentSidebarLink],
) -> DepartmentInfo {
    let website_url = sidebar_links
        .iter()
        .find(|link| {
            link.url.is_some()
                && (link.title.contains("官网")
                    || link.title.contains("主页")
                    || link.title.contains("网站")
                    || link.title.contains("首页")
                    || link.title.contains("概况"))
        })
        .or_else(|| sidebar_links.iter().find(|link| link.url.is_some()))
        .and_then(|link| link.url.clone());

    let description = template.description.clone().or_else(|| {
        let titles: Vec<&str> = sidebar_links
            .iter()
            .map(|link| link.title.trim())
            .filter(|t| !t.is_empty())
            .collect();
        if titles.is_empty() {
            None
        } else {
            Some(titles.join(" / "))
        }
    });

    DepartmentInfo {
        code: template.code.clone(),
        dwh: template.dwh.clone().or_else(|| Some(template.code.clone())),
        name: template
            .name
            .clone()
            .unwrap_or_else(|| template.code.clone()),
        english_name: template.english_name.clone(),
        description,
        logo_url: template
            .logo_url
            .clone()
            .or_else(|| template.qr_code_urls.first().cloned()),
        banner_url: template.banner_url.clone(),
        website_url,
        contact_phone: None,
        contact_email: None,
        address: None,
        columns: template.columns.clone(),
        sidebar_links: sidebar_links.to_vec(),
        rotation_lmid: template.rotation_lmid.clone(),
        qr_code_urls: template.qr_code_urls.clone(),
    }
}

/// Parses a redirect `Location` (or final URL) from `/f/info/route?id=route<32hex>`
/// into a [`DepartmentRouteResolution`].
pub fn parse_department_route_location(
    route_id: Option<&str>,
    location: &str,
    status_code: u16,
) -> Result<DepartmentRouteResolution, InfoDepartmentError> {
    let target_url = location.trim();
    if target_url.is_empty() {
        return Err(malformed("department_route", "empty redirect location"));
    }
    if looks_like_login_url(target_url) {
        return Err(InfoDepartmentError::LoginRequired);
    }

    let is_portal_view = target_url.contains("departmentalView")
        || target_url.contains("/bmsymbb/")
        || target_url.contains("/f/info/");
    let department_code = if is_portal_view {
        extract_department_code_from_href(target_url)
    } else {
        None
    };
    let is_external = department_code.is_none()
        && (target_url.starts_with("http://") || target_url.starts_with("https://"))
        && !target_url.contains("departmentalView");

    Ok(DepartmentRouteResolution {
        route_id: route_id.map(str::to_owned),
        target_url: target_url.to_owned(),
        department_code,
        is_external,
        status_code,
    })
}

/// Parses paginated department sub-site news from [`DEPARTMENT_NEWS_MORE_PATH`].
pub fn parse_department_news_page(
    body: &str,
    current_page: u32,
    page_size: u32,
) -> Result<DepartmentNewsPage, InfoDepartmentError> {
    const CTX: &str = "department_news_page";
    let payload = parse_info_json_payload(body, CTX)?;
    let arr = extract_array(&payload, &["dataList", "list", "rows", "data", "xxList"])
        .ok_or_else(|| malformed(CTX, "missing news page dataList array"))?;
    let items = parse_article_items(arr, CTX)?;

    let (parsed_page, total_count, mut total_pages) = if let Some(obj) = payload.as_object() {
        let parsed_page = first_i64_field(obj, &["currentPage", "pageNo", "page", "pageNum"])
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| v > 0)
            .unwrap_or(current_page.max(1));
        let total_count = first_i64_field(
            obj,
            &[
                "totalCount",
                "total",
                "recordsTotal",
                "totalRecord",
                "count",
                "iTotalRecords",
                "totalRows",
            ],
        )
        .and_then(|v| u64::try_from(v).ok());
        let total_pages = first_i64_field(obj, &["totalPage", "totalPages", "pages", "pageCount"])
            .and_then(|v| u64::try_from(v).ok());
        (parsed_page, total_count, total_pages)
    } else {
        (current_page.max(1), None, None)
    };

    if total_pages.is_none() {
        if let (Some(total), true) = (total_count, page_size > 0) {
            total_pages = Some(total.div_ceil(u64::from(page_size)));
        }
    }

    Ok(DepartmentNewsPage {
        current_page: parsed_page,
        page_size,
        total_count,
        total_pages,
        items,
    })
}

/// Parses paginated department apps from [`DEPARTMENT_APPS_PATH`].
pub fn parse_department_apps_page(
    body: &str,
    current_page: u32,
) -> Result<DepartmentAppsPage, InfoDepartmentError> {
    const CTX: &str = "department_apps_page";
    let payload = parse_info_json_payload(body, CTX)?;
    let arr = extract_array(&payload, &["dataList", "appList", "list", "rows", "data"])
        .ok_or_else(|| malformed(CTX, "missing apps list array"))?;

    let mut flattened: Vec<&Value> = Vec::with_capacity(arr.len());
    for entry in arr {
        if let Some(group_items) = entry
            .as_object()
            .and_then(|o| o.get("item"))
            .and_then(Value::as_array)
        {
            flattened.extend(group_items.iter());
        } else {
            flattened.push(entry);
        }
    }

    let mut items = Vec::with_capacity(flattened.len());
    for entry in flattened {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(CTX, "app item must be an object"))?;
        let yyfwid = first_string_field(obj, &["yyfwid", "yyfwId", "id", "appId"])
            .ok_or_else(|| malformed(CTX, "app item missing yyfwid"))?;
        let name = first_string_field(obj, &["yyfwmc", "mc", "name", "title", "appName"])
            .unwrap_or_else(|| yyfwid.clone());
        let description =
            first_string_field(obj, &["yyfwjj", "jj", "description", "intro", "sm", "bz"]);
        let category = first_string_field(obj, &["ywlbmc", "ywlb", "category", "flmc"]);
        let department_name = first_string_field(obj, &["fzbmmc", "dwmc", "bmmc", "fzbmMc"]);
        let department_code = first_string_field(obj, &["fzbmm", "dwh", "code", "fzbm"]);
        let icon_url = first_string_field(obj, &["tbUrl", "iconUrl", "logo", "tplj", "tbid"]);
        let url = first_string_field(obj, &["url", "ljdz", "yyfwlj", "roamingUrl", "href"])
            .or_else(|| {
                Some(format!(
                    "/f/info/portal_fg/common/roamingToApp?yyfwid={yyfwid}"
                ))
            });
        let is_favorite = obj
            .get("sfsc")
            .or_else(|| obj.get("isFavorite"))
            .or_else(|| obj.get("favorite"))
            .and_then(value_as_bool)
            .unwrap_or(false);

        items.push(DepartmentAppItem {
            yyfwid,
            name,
            description,
            category,
            department_name,
            department_code,
            icon_url,
            url,
            is_favorite,
        });
    }

    let total_count = payload.as_object().and_then(|obj| {
        first_i64_field(
            obj,
            &["totalCount", "total", "size", "count", "appSize", "totalRows"],
        )
        .and_then(|v| u64::try_from(v).ok())
    });

    Ok(DepartmentAppsPage {
        current_page: current_page.max(1),
        total_count,
        items,
    })
}

/// Parses the total app count returned by [`DEPARTMENT_APPS_SIZE_PATH`].
pub fn parse_department_apps_size(body: &str) -> Result<u64, InfoDepartmentError> {
    const CTX: &str = "department_apps_size";
    let payload = parse_info_json_payload(body, CTX)?;
    match &payload {
        Value::Number(n) => n
            .as_u64()
            .ok_or_else(|| malformed(CTX, "negative app size value")),
        Value::String(s) => s
            .trim()
            .parse::<u64>()
            .map_err(|_| malformed(CTX, format!("invalid numeric app size: {s}"))),
        Value::Object(obj) => {
            first_i64_field(obj, &["total", "size", "count", "appSize", "totalCount"])
                .and_then(|v| u64::try_from(v).ok())
                .ok_or_else(|| malformed(CTX, "app size object missing count field"))
        }
        Value::Null => Ok(0),
        _ => Err(malformed(CTX, "unexpected payload type for app size")),
    }
}

/// Parses department-scoped campus events returned by
/// [`DEPARTMENT_EVENTS_MONTH_PATH`] or [`DEPARTMENT_EVENTS_DAY_PATH`].
pub fn parse_department_events(
    body: &str,
) -> Result<Vec<DepartmentEventItem>, InfoDepartmentError> {
    const CTX: &str = "department_events";
    let payload = parse_info_json_payload(body, CTX)?;

    let mut out = Vec::new();
    if let Some(arr) = extract_array(
        &payload,
        &[
            "resultList",
            "hdList",
            "dataList",
            "daylist",
            "dayList",
            "monthList",
            "list",
            "rows",
            "events",
            "data",
        ],
    ) {
        collect_event_entries(arr, None, &mut out, CTX)?;
        return Ok(out);
    }

    if let Some(obj) = payload.as_object() {
        let mut keys: Vec<&String> = obj.keys().collect();
        keys.sort();
        let mut found_any_array = false;
        for key in keys {
            if let Some(arr) = obj.get(key).and_then(Value::as_array) {
                found_any_array = true;
                let date_hint = if looks_like_date_key(key) {
                    Some(key.as_str())
                } else {
                    None
                };
                collect_event_entries(arr, date_hint, &mut out, CTX)?;
            }
        }
        if found_any_array || obj.is_empty() {
            return Ok(out);
        }
    }

    if payload.is_null() {
        return Ok(Vec::new());
    }

    Err(malformed(CTX, "missing department events list"))
}

// ---------------------------------------------------------------------------
// Async InfoSessionAdapter helpers
// ---------------------------------------------------------------------------

/// Fetches and parses a department portal template via
/// `POST /b/xxfb_fg/bmsymbb/getBmmbinfo?type=zs&code={code}`.
pub async fn fetch_department_template(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<DepartmentTemplate, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let body = session
        .post_portal_form(
            coordinator,
            DEPARTMENT_TEMPLATE_PATH,
            &[],
            &[("type", "zs"), ("code", code.as_str())],
        )
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_template(&body, &code)
}

/// Fetches sidebar quick-link metadata via
/// `POST /b/xxfb_fg/bmsymbb/getZyHref` with a JSON array of `xxid` strings.
pub async fn fetch_department_sidebar_links(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    xxids: &[String],
) -> Result<Vec<DepartmentSidebarLink>, InfoDepartmentError> {
    if xxids.is_empty() {
        return Ok(Vec::new());
    }
    let mut validated = Vec::with_capacity(xxids.len());
    for raw in xxids {
        validated.push(validate_identifier(raw, "xxid")?);
    }
    let json_body = serde_json::to_string(&validated).map_err(|err| {
        InfoDepartmentError::InvalidJson {
            message: format!("department_sidebar_links request: {err}"),
        }
    })?;
    let body = session
        .post_portal_json(coordinator, DEPARTMENT_SIDEBAR_LINKS_PATH, &json_body)
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_sidebar_links(&body)
}

/// Fetches articles for a specific department column via
/// `POST /b/xxfb_fg/bmsymbb/getDepartmentInfo` (`code`, `lmid`, `lmmc`, `dwh`).
pub async fn fetch_department_column_articles(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
    lmid: &str,
    lmmc: &str,
    dwh: &str,
) -> Result<Vec<DepartmentColumnArticle>, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let lmid = validate_identifier(lmid, "lmid")?;
    let dwh = validate_identifier(dwh, "dwh")?;
    let lmmc = lmmc.trim();
    if lmmc.is_empty() || lmmc.chars().any(char::is_control) {
        return Err(InfoDepartmentError::InvalidInput {
            field: "lmmc",
            detail: "must be non-empty without control characters",
        });
    }
    let body = session
        .post_portal_form(
            coordinator,
            DEPARTMENT_INFO_PATH,
            &[
                ("code", code.as_str()),
                ("lmid", lmid.as_str()),
                ("lmmc", lmmc),
                ("dwh", dwh.as_str()),
            ],
            &[],
        )
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_column_articles(&body)
}

/// Fetches department portal overview by loading the department template
/// (`getBmmbinfo?type=zs&code={code}`) and resolving sidebar quick links
/// (`getZyHref`).
pub async fn fetch_department_info(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<DepartmentInfo, InfoDepartmentError> {
    let template = fetch_department_template(session, coordinator, code).await?;
    let sidebar_links = if template.sidebar_button_ids.is_empty() {
        Vec::new()
    } else {
        match fetch_department_sidebar_links(session, coordinator, &template.sidebar_button_ids)
            .await
        {
            Ok(links) => links,
            Err(
                err @ (InfoDepartmentError::LoginRequired | InfoDepartmentError::HtmlLoginPage),
            ) => return Err(err),
            Err(_) => Vec::new(),
        }
    };
    Ok(assemble_department_info(&template, &sidebar_links))
}

/// Fetches department portal banner rotations directly by carousel `lmid`
/// via `POST /b/xxfb_fg/bmsymbb/department/rotationList`.
pub async fn fetch_department_rotations_by_lmid(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    lmid: &str,
) -> Result<Vec<DepartmentRotationItem>, InfoDepartmentError> {
    let lmid = validate_identifier(lmid, "lmid")?;
    let body = session
        .post_portal_form(
            coordinator,
            DEPARTMENT_ROTATIONS_PATH,
            &[("lmid", lmid.as_str())],
            &[],
        )
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_rotations(&body)
}

/// Fetches department portal banner rotations via
/// `/b/xxfb_fg/bmsymbb/department/rotationList`.
///
/// If `code` already starts with `LM_`, it is sent directly as `lmid`.
/// Otherwise, `getBmmbinfo` is queried first to resolve `#lunbo`'s `lmid`.
pub async fn fetch_department_rotations(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<Vec<DepartmentRotationItem>, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    if code.starts_with("LM_") {
        return fetch_department_rotations_by_lmid(session, coordinator, &code).await;
    }
    let template = fetch_department_template(session, coordinator, &code).await?;
    let Some(lmid) = template.rotation_lmid.as_deref() else {
        return Ok(Vec::new());
    };
    fetch_department_rotations_by_lmid(session, coordinator, lmid).await
}

/// Fetches department portal columns by parsing `.lanmu` elements from
/// `getBmmbinfo?type=zs&code={dwh}` (avoids `getLmListByDwh`, which returns
/// HTTP 403 for standard student/faculty sessions).
pub async fn fetch_department_columns(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    dwh: &str,
) -> Result<Vec<DepartmentColumn>, InfoDepartmentError> {
    let template = fetch_department_template(session, coordinator, dwh).await?;
    Ok(template.columns)
}

/// Fetches paginated news for a department sub-site via
/// `POST /b/info/xxfb_fg/xnzx/template/more?oType=bm&lydw={code}&lmid={lmid}&currentPage={page}&length={len}&xxflid={xxflid}`.
pub async fn fetch_department_news_page(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
    lmid: Option<&str>,
    current_page: u32,
    length: u32,
    xxflid: Option<&str>,
) -> Result<DepartmentNewsPage, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let lmid_clean = match lmid.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => validate_identifier(v, "lmid")?,
        None => String::new(),
    };
    let xxflid_clean = match xxflid.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => validate_identifier(v, "xxflid")?,
        None => String::new(),
    };
    let page = current_page.max(1);
    let len = length.clamp(1, 200);
    let page_str = page.to_string();
    let len_str = len.to_string();

    let body = session
        .post_portal_form(
            coordinator,
            DEPARTMENT_NEWS_MORE_PATH,
            &[],
            &[
                ("oType", "bm"),
                ("lydw", code.as_str()),
                ("lmid", lmid_clean.as_str()),
                ("currentPage", page_str.as_str()),
                ("length", len_str.as_str()),
                ("xxflid", xxflid_clean.as_str()),
            ],
        )
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_news_page(&body, page, len)
}

/// Fetches the total number of portal apps belonging to a department via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/teacher/getAppSize`.
pub async fn fetch_department_apps_size(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<u64, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let json_body = json!({
        "fzbmmArray": [code],
    })
    .to_string();
    let body = session
        .post_portal_json(coordinator, DEPARTMENT_APPS_SIZE_PATH, &json_body)
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_apps_size(&body)
}

/// Fetches a page of portal apps belonging to a department via
/// `POST /b/yyfw/vyyfwxx/info/portal_fg/teacher/getAppList` (and queries
/// `getAppSize` when the list payload omits `total_count`).
pub async fn fetch_department_apps_page(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
    current_page: u32,
) -> Result<DepartmentAppsPage, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let page = current_page.max(1);
    let json_body = json!({
        "fzbmmArray": [code.as_str()],
        "currentPage": page,
    })
    .to_string();
    let body = session
        .post_portal_json(coordinator, DEPARTMENT_APPS_PATH, &json_body)
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    let mut parsed = parse_department_apps_page(&body, page)?;
    if parsed.total_count.is_none() {
        match fetch_department_apps_size(session, coordinator, &code).await {
            Ok(total) => parsed.total_count = Some(total),
            Err(
                err @ (InfoDepartmentError::LoginRequired | InfoDepartmentError::HtmlLoginPage),
            ) => return Err(err),
            Err(_) => {}
        }
    }
    Ok(parsed)
}

/// Fetches monthly campus events scoped to a department (`cjf={code}`) via
/// `POST /b/hdrc_fg/index/month`.
pub async fn fetch_department_events_month(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
    month: Option<&str>,
) -> Result<Vec<DepartmentEventItem>, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let month_clean = match month.map(str::trim).filter(|s| !s.is_empty()) {
        Some(m) => Some(validate_identifier(m, "month")?),
        None => None,
    };
    let mut form: Vec<(&str, &str)> = vec![("cjf", code.as_str())];
    if let Some(ref m) = month_clean {
        form.push(("rq", m.as_str()));
        form.push(("month", m.as_str()));
    }
    let body = session
        .post_portal_form(coordinator, DEPARTMENT_EVENTS_MONTH_PATH, &form, &[])
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_events(&body)
}

/// Fetches single-day campus events scoped to a department (`cjf={code}`) via
/// `POST /b/hdrc_fg/index/day`.
pub async fn fetch_department_events_day(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
    date: Option<&str>,
) -> Result<Vec<DepartmentEventItem>, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let date_clean = match date.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => Some(validate_identifier(d, "date")?),
        None => None,
    };
    let mut form: Vec<(&str, &str)> = vec![("cjf", code.as_str())];
    if let Some(ref d) = date_clean {
        form.push(("rq", d.as_str()));
        form.push(("date", d.as_str()));
    }
    let body = session
        .post_portal_form(coordinator, DEPARTMENT_EVENTS_DAY_PATH, &form, &[])
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_events(&body)
}

/// Checks whether a department is favorited via
/// `/b/info/gxfw_fg/common/isFavorite/departmentcode/{code}`.
pub async fn is_department_favorite(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<bool, InfoDepartmentError> {
    let path = build_department_is_favorite_path(code)?;
    let body = session
        .post_portal_form(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_is_favorite(&body)
}

/// Adds a department to the authenticated user's favorites via
/// `/b/info/gxfw_fg/common/addFavorite/departmentcode/{code}`.
pub async fn add_department_favorite(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<DepartmentWriteResult, InfoDepartmentError> {
    let path = build_department_add_favorite_path(code)?;
    let body = session
        .post_portal_write(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_write_result(&body)
}

/// Removes a department from the authenticated user's favorites via
/// `/b/info/gxfw_fg/common/delFavorite/departmentcode/{code}`.
pub async fn remove_department_favorite(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<DepartmentWriteResult, InfoDepartmentError> {
    let path = build_department_del_favorite_path(code)?;
    let body = session
        .post_portal_write(coordinator, &path, &[], &[])
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_write_result(&body)
}

/// One Tsinghua department/unit entry from the canonical INFO directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentDirectoryEntry {
    /// Extracted department code (`code=`/`dwh=`) if present, otherwise `route_id` fallback.
    pub code: String,
    /// Explicit department code (matches `code` when extracted, or `route_id` fallback).
    #[serde(default)]
    pub department_code: String,
    /// Route ID extracted from `/f/info/route?id=route<32hex>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_id: Option<String>,
    /// Full normalized route URL (e.g. `https://info.tsinghua.edu.cn/f/info/route?id=route...`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_url: Option<String>,
    pub name: String,
    pub category: Option<String>,
    pub url: Option<String>,
}

/// Parses the Tsinghua department directory returned by
/// [`DEPARTMENT_DIRECTORY_DETAIL_PATH`] (JSON envelope with HTML `nr` or raw HTML).
///
/// Supports both live `/f/info/route?id=route<32hex>` links and legacy
/// `code=`/`dwh=`/`departmentCode=` links, preserving group headings (`category`).
pub fn parse_department_directory_html(
    body: &str,
) -> Result<Vec<DepartmentDirectoryEntry>, InfoDepartmentError> {
    if body.len() > MAX_RESPONSE_BODY_BYTES {
        return Err(InfoDepartmentError::PayloadTooLarge {
            max_bytes: MAX_RESPONSE_BODY_BYTES,
        });
    }
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(InfoDepartmentError::EmptyBody);
    }
    if looks_like_html_login_page(trimmed) {
        return Err(InfoDepartmentError::HtmlLoginPage);
    }

    let html_content = if trimmed.starts_with('{') {
        let payload = parse_info_json_payload(trimmed, "department directory")?;
        if let Some(obj) = payload.as_object() {
            first_string_field(obj, &["nr", "content", "html", "xxnr"])
                .or_else(|| {
                    obj.get("xxDto")
                        .and_then(Value::as_object)
                        .and_then(|dto| first_string_field(dto, &["nr", "content", "html", "xxnr"]))
                })
                .unwrap_or_default()
        } else if let Some(s) = payload.as_str() {
            s.to_owned()
        } else {
            String::new()
        }
    } else {
        trimmed.to_owned()
    };

    let html_content = decode_template_html(&html_content);
    if html_content.trim().is_empty() {
        return Ok(Vec::new());
    }

    let document = scraper::Html::parse_document(&html_content);
    let node_sel = scraper::Selector::parse(
        "h1, h2, h3, h4, h5, h6, th, dt, caption, p, div, td, li, a[href]",
    )
    .expect("valid selector");
    let a_sel = scraper::Selector::parse("a[href]").expect("valid selector");
    let strong_sel = scraper::Selector::parse("strong, b").expect("valid selector");

    let mut entries = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut current_category: Option<String> = None;

    for el in document.select(&node_sel) {
        let tag = el.value().name();
        if tag == "a" {
            let Some(href) = el.value().attr("href") else {
                continue;
            };
            let href = href.trim();
            if href.is_empty() {
                continue;
            }
            let name = normalize_whitespace(&el.text().collect::<Vec<_>>().join(""));
            if name.is_empty() {
                continue;
            }
            let route_id = extract_route_id_from_href(href);
            let explicit_code = extract_department_code_from_href(href);
            let Some(department_code) = explicit_code.or_else(|| route_id.clone()) else {
                continue;
            };
            if !seen_keys.insert(department_code.clone()) {
                continue;
            }
            let route_url = Some(normalize_department_route_url(href));
            entries.push(DepartmentDirectoryEntry {
                code: department_code.clone(),
                department_code,
                route_id,
                route_url,
                name,
                category: current_category.clone(),
                url: Some(href.to_owned()),
            });
            continue;
        }

        // Update current group/category heading when encountering a link-free
        // heading or bold group label.
        if el.select(&a_sel).next().is_some() {
            continue;
        }
        let is_heading_tag = matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" | "dt" | "caption");
        let is_label_block = !is_heading_tag
            && (el.select(&strong_sel).next().is_some()
                || el.value().attr("colspan").is_some()
                || el
                    .value()
                    .attr("class")
                    .map(|c| {
                        let lower = c.to_ascii_lowercase();
                        lower.contains("title")
                            || lower.contains("head")
                            || lower.contains("group")
                            || lower.contains("cat")
                            || lower.contains("fl")
                            || lower.contains("bt")
                    })
                    .unwrap_or(false));
        if is_heading_tag || is_label_block {
            let raw_text = normalize_whitespace(&el.text().collect::<Vec<_>>().join(""));
            let cleaned = raw_text
                .trim_end_matches(|c: char| matches!(c, '：' | ':'))
                .trim();
            if !cleaned.is_empty() && cleaned.chars().count() <= 40 {
                current_category = Some(cleaned.to_owned());
            }
        }
    }

    Ok(entries)
}

/// Resolves a department route (`/f/info/route?id=route<32hex>`, full URL, or
/// bare `route_id`) by issuing `HEAD`/`GET` without dropping 302 `Location`
/// headers, extracting either the INFO `departmentalView?code={dwh}` code or
/// an external standalone website URL.
pub async fn resolve_department_route(
    session: &InfoSessionAdapter,
    _coordinator: &SessionCoordinator,
    route_id_or_url: &str,
) -> Result<DepartmentRouteResolution, InfoDepartmentError> {
    let (initial_path, initial_query, route_id) = build_department_route_target(route_id_or_url)?;
    let mut current_url = session
        .config()
        .target_url(&initial_path)
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    if !initial_query.is_empty() {
        let mut pairs = current_url.query_pairs_mut();
        for (k, v) in &initial_query {
            pairs.append_pair(k, v);
        }
    }

    let client = session.transport().client();
    let mut use_get = false;

    for _hop in 0..MAX_ROUTE_REDIRECT_HOPS {
        let method = if use_get { Method::GET } else { Method::HEAD };
        let request = client
            .request(method.clone(), current_url.clone())
            .build()
            .map_err(|err| InfoDepartmentError::Session {
                message: format!("build department route request: {err}"),
            })?;
        let response = session
            .transport()
            .execute_once(client, request)
            .await
            .map_err(|err| InfoDepartmentError::Session {
                message: format!("department route request failed: {err}"),
            })?;

        let status = response.status();
        let status_code = status.as_u16();

        if status.is_redirection() {
            let Some(loc_raw) = response
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return Err(malformed(
                    "department_route",
                    format!("redirect HTTP {status_code} missing Location header"),
                ));
            };

            let resolved_location = current_url
                .join(loc_raw)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| loc_raw.to_owned());
            let resolution =
                parse_department_route_location(route_id.as_deref(), &resolved_location, status_code)?;

            // If this hop already resolved to a department code or an external site, return immediately.
            if resolution.department_code.is_some() || resolution.is_external {
                return Ok(resolution);
            }

            // Otherwise, follow same-origin intermediate route redirects.
            if let Ok(next_url) = Url::parse(&resolved_location) {
                if next_url.origin() == current_url.origin() && next_url != current_url {
                    current_url = next_url;
                    continue;
                }
            }
            return Ok(resolution);
        }

        // Some endpoints/WebVPN proxies reject HEAD (403/405/501) or require GET to emit a redirect/body.
        if !use_get
            && (status == StatusCode::FORBIDDEN
                || status == StatusCode::METHOD_NOT_ALLOWED
                || status == StatusCode::NOT_IMPLEMENTED
                || status.is_success())
        {
            use_get = true;
            continue;
        }

        if status.is_success() {
            let final_url = response.url().to_string();
            let body = response
                .text()
                .await
                .map_err(|err| InfoDepartmentError::Session {
                    message: format!("read department route body: {err}"),
                })?;
            if looks_like_html_login_page(body.trim()) {
                return Err(InfoDepartmentError::HtmlLoginPage);
            }
            if let Some(meta_target) = extract_html_redirect_target(&body) {
                let resolved = current_url
                    .join(&meta_target)
                    .map(|u| u.to_string())
                    .unwrap_or(meta_target);
                return parse_department_route_location(
                    route_id.as_deref(),
                    &resolved,
                    status_code,
                );
            }
            return parse_department_route_location(route_id.as_deref(), &final_url, status_code);
        }

        return Err(InfoDepartmentError::Session {
            message: format!("department route returned HTTP {status_code}"),
        });
    }

    Err(malformed(
        "department_route",
        "exceeded maximum redirect hops without resolving target",
    ))
}

fn extract_department_code_from_href(href: &str) -> Option<String> {
    for key in ["departmentCode=", "dwh=", "dwnm=", "code="] {
        if let Some(idx) = href.find(key) {
            let rest = &href[idx + key.len()..];
            let end = rest
                .find(|c: char| matches!(c, '&' | '#' | '"' | '\'' | ' '))
                .unwrap_or(rest.len());
            let token = rest[..end].trim();
            if !token.is_empty() && token.len() <= MAX_ID_CHARS {
                return Some(token.to_owned());
            }
        }
    }
    None
}

fn extract_route_id_from_href(href: &str) -> Option<String> {
    let lower = href.to_ascii_lowercase();
    let is_route_path = lower.contains("/info/route") || lower.contains("/route?");
    for key in ["?id=", "&id="] {
        if let Some(idx) = href.find(key) {
            let rest = &href[idx + key.len()..];
            let end = rest
                .find(|c: char| matches!(c, '&' | '#' | '"' | '\'' | ' '))
                .unwrap_or(rest.len());
            let token = rest[..end].trim();
            if !token.is_empty()
                && token.len() <= MAX_ID_CHARS
                && (is_route_path || token.starts_with("route"))
            {
                return Some(token.to_owned());
            }
        }
    }
    None
}

fn normalize_department_route_url(href: &str) -> String {
    let trimmed = href.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_owned()
    } else if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.starts_with('/') {
        format!("{INFO_PORTAL_ORIGIN}{trimmed}")
    } else {
        format!("{INFO_PORTAL_ORIGIN}/{trimmed}")
    }
}

fn build_department_route_target(
    input: &str,
) -> Result<(String, Vec<(String, String)>, Option<String>), InfoDepartmentError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(InfoDepartmentError::InvalidInput {
            field: "route_id_or_url",
            detail: "must not be empty",
        });
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let parsed = Url::parse(trimmed).map_err(|_| InfoDepartmentError::InvalidInput {
            field: "route_id_or_url",
            detail: "invalid route URL",
        })?;
        let route_id = extract_route_id_from_href(trimmed);
        let path = parsed.path().to_owned();
        let query: Vec<(String, String)> = parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        return Ok((path, query, route_id));
    }
    if trimmed.starts_with('/') {
        let route_id = extract_route_id_from_href(trimmed);
        if let Some((path, qs)) = trimmed.split_once('?') {
            let query = qs
                .split('&')
                .filter(|pair| !pair.is_empty())
                .map(|pair| match pair.split_once('=') {
                    Some((k, v)) => (k.to_owned(), v.to_owned()),
                    None => (pair.to_owned(), String::new()),
                })
                .collect();
            return Ok((path.to_owned(), query, route_id));
        }
        return Ok((trimmed.to_owned(), Vec::new(), route_id));
    }

    let route_id = validate_identifier(trimmed, "route_id")?;
    Ok((
        DEPARTMENT_ROUTE_PATH.to_owned(),
        vec![("id".to_owned(), route_id.clone())],
        Some(route_id),
    ))
}

/// Fetches the canonical Tsinghua department directory via
/// `/b/info/xxfb_fg/xnzx/template/detail?xxid=372d05527bf1574c017bf16bfa0d0000`.
pub async fn fetch_department_directory(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
) -> Result<Vec<DepartmentDirectoryEntry>, InfoDepartmentError> {
    let body = session
        .get_portal_page(
            coordinator,
            DEPARTMENT_DIRECTORY_DETAIL_PATH,
            &[("xxid", DEPARTMENT_DIRECTORY_XXID)],
        )
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_directory_html(&body)
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn parse_raw_json_root(body: &str, context: &'static str) -> Result<Value, InfoDepartmentError> {
    if body.len() > MAX_RESPONSE_BODY_BYTES {
        return Err(InfoDepartmentError::PayloadTooLarge {
            max_bytes: MAX_RESPONSE_BODY_BYTES,
        });
    }
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(InfoDepartmentError::EmptyBody);
    }
    if looks_like_html_login_page(trimmed) {
        return Err(InfoDepartmentError::HtmlLoginPage);
    }
    if trimmed.starts_with('<') {
        return Err(InfoDepartmentError::UnexpectedHtmlPage);
    }
    serde_json::from_str::<Value>(trimmed).map_err(|err| InfoDepartmentError::InvalidJson {
        message: format!("{context}: {err}"),
    })
}

fn parse_info_json_payload(body: &str, context: &'static str) -> Result<Value, InfoDepartmentError> {
    let root = parse_raw_json_root(body, context)?;
    let Some(obj) = root.as_object() else {
        return Ok(root);
    };

    if let Some(msg) = first_string_field(obj, &["msg", "message", "errorMsg", "errMsg"]) {
        if looks_like_login_message(&msg) {
            return Err(InfoDepartmentError::LoginRequired);
        }
    }

    if let Some(result_str) = obj.get("result").and_then(Value::as_str) {
        let lower = result_str.trim().to_ascii_lowercase();
        if !matches!(lower.as_str(), "success" | "ok" | "true" | "0" | "200") {
            let message = first_string_field(obj, &["msg", "message", "errorMsg", "errMsg"])
                .unwrap_or_else(|| format!("result={result_str}"));
            return Err(InfoDepartmentError::BusinessFailure { message });
        }
    } else if let Some(false) = obj.get("success").and_then(Value::as_bool) {
        let message = first_string_field(obj, &["msg", "message", "errorMsg", "errMsg"])
            .unwrap_or_else(|| "success=false".to_owned());
        return Err(InfoDepartmentError::BusinessFailure { message });
    }

    if let Some(inner) = obj.get("object").or_else(|| obj.get("data")) {
        return Ok(inner.clone());
    }
    Ok(root)
}

fn looks_like_html_login_page(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    (lower.contains("<html") || lower.contains("<!doctype html") || lower.contains("<form"))
        && (lower.contains("id.tsinghua.edu.cn")
            || lower.contains("统一身份认证")
            || lower.contains("i_user")
            || lower.contains("j_username")
            || lower.contains("do/off/ui/auth/login"))
}

fn looks_like_login_message(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("login")
        || lower.contains("session")
        || lower.contains("unauthorized")
        || msg.contains("请登录")
        || msg.contains("重新登录")
        || msg.contains("未登录")
        || msg.contains("登录超时")
}

fn extract_array<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a [Value]> {
    if let Some(arr) = value.as_array() {
        return Some(arr.as_slice());
    }
    let obj = value.as_object()?;
    for key in keys {
        if let Some(arr) = obj.get(*key).and_then(Value::as_array) {
            return Some(arr.as_slice());
        }
    }
    None
}

fn first_string_field(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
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

fn first_i64_field(obj: &Map<String, Value>, keys: &[&str]) -> Option<i64> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(n) = val.as_i64() {
                return Some(n);
            }
            if let Some(s) = val.as_str() {
                if let Ok(n) = s.trim().parse::<i64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn value_as_bool(val: &Value) -> Option<bool> {
    match val {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_i64().unwrap_or(0) != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "y" => Some(true),
            "false" | "0" | "no" | "n" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn validate_identifier(raw: &str, field: &'static str) -> Result<String, InfoDepartmentError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(InfoDepartmentError::InvalidInput {
            field,
            detail: "must not be empty",
        });
    }
    if trimmed.len() > MAX_ID_CHARS {
        return Err(InfoDepartmentError::InvalidInput {
            field,
            detail: "exceeds maximum length",
        });
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#' | '&'))
    {
        return Err(InfoDepartmentError::InvalidInput {
            field,
            detail: "contains forbidden characters",
        });
    }
    Ok(trimmed.to_owned())
}

fn malformed(context: &'static str, detail: impl Into<String>) -> InfoDepartmentError {
    InfoDepartmentError::MalformedPayload {
        context,
        detail: detail.into(),
    }
}

fn normalize_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_template_html(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let once = decode_html_entities(trimmed);
    if !once.contains('<') && once.contains("&lt;") {
        decode_html_entities(&once)
    } else {
        once
    }
}

fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        let Some(semi_idx) = after_amp.find(';') else {
            out.push_str(&rest[amp_idx..]);
            return out;
        };
        if semi_idx == 0 || semi_idx > 12 {
            out.push('&');
            rest = after_amp;
            continue;
        }
        let entity = &after_amp[..semi_idx];
        let decoded = match entity {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => entity[1..]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32),
            _ => None,
        };
        if let Some(ch) = decoded {
            out.push(ch);
            rest = &after_amp[semi_idx + 1..];
        } else {
            out.push('&');
            rest = after_amp;
        }
    }
    out.push_str(rest);
    out
}

fn parse_department_template_html(
    html: &str,
    dwh: Option<&str>,
) -> (
    Vec<DepartmentColumn>,
    Option<String>,
    Vec<String>,
    Vec<String>,
    Option<String>,
) {
    if html.trim().is_empty() {
        return (Vec::new(), None, Vec::new(), Vec::new(), None);
    }

    let document = scraper::Html::parse_document(html);

    // 1. Extract `.lanmu` columns (`lmid`, `lmmc`).
    let lanmu_sel = scraper::Selector::parse(".lanmu").expect("valid selector");
    let title_sel = scraper::Selector::parse(
        ".lanmu-title, .lm-title, .title, .head, h1, h2, h3, h4, span, a",
    )
    .expect("valid selector");
    let link_sel = scraper::Selector::parse("a[href]").expect("valid selector");
    let attr_lmid_sel =
        scraper::Selector::parse("[lmid], [data-lmid], [data-id]").expect("valid selector");

    let mut columns = Vec::new();
    let mut seen_lmids = HashSet::new();

    for el in document.select(&lanmu_sel) {
        let mut lmid = first_attr(el, &["lmid", "data-lmid", "id", "data-id", "data-lm"]);
        if lmid.is_none() {
            for child in el.select(&attr_lmid_sel) {
                if let Some(found) = first_attr(child, &["lmid", "data-lmid", "data-id"]) {
                    lmid = Some(found);
                    break;
                }
            }
        }
        let mut col_url: Option<String> = None;
        for a in el.select(&link_sel) {
            if let Some(href) = a.value().attr("href").map(str::trim).filter(|s| !s.is_empty()) {
                if col_url.is_none() {
                    col_url = Some(href.to_owned());
                }
                if lmid.is_none() {
                    if let Some(found) = extract_query_param(href, "lmid") {
                        lmid = Some(found);
                    }
                }
            }
        }
        if lmid.is_none() {
            if let Some(onclick) = el.value().attr("onclick") {
                lmid = extract_lm_token(onclick);
            }
        }
        let Some(lmid) = lmid else {
            continue;
        };
        if lmid.eq_ignore_ascii_case("lunbo") || !seen_lmids.insert(lmid.clone()) {
            continue;
        }

        let name = first_attr(el, &["lmmc", "data-lmmc", "data-name", "title", "name"])
            .or_else(|| {
                for child in el.select(&title_sel) {
                    let candidate = clean_column_title(&child.text().collect::<Vec<_>>().join(""));
                    if !candidate.is_empty() {
                        return Some(candidate);
                    }
                }
                None
            })
            .or_else(|| {
                let candidate = clean_column_title(&el.text().collect::<Vec<_>>().join(""));
                (!candidate.is_empty()).then_some(candidate)
            })
            .unwrap_or_else(|| lmid.clone());

        let sort_order = Some((columns.len() + 1) as i64);
        columns.push(DepartmentColumn {
            lmid,
            name,
            english_name: first_attr(el, &["lmmc-en", "data-en", "ywmc"]),
            dwh: dwh.map(str::to_owned),
            parent_id: None,
            sort_order,
            url: col_url,
        });
    }

    // 2. Extract `#lunbo` carousel `lmid`.
    let lunbo_sel = scraper::Selector::parse("#lunbo, .lunbo").expect("valid selector");
    let hidden_input_sel = scraper::Selector::parse("input[value]").expect("valid selector");
    let mut rotation_lmid: Option<String> = None;
    for el in document.select(&lunbo_sel) {
        if let Some(found) = first_attr(el, &["lmid", "data-lmid", "data-id", "data-lm", "value"])
        {
            rotation_lmid = Some(found);
            break;
        }
        if let Some(name_attr) = el.value().attr("name").map(str::trim) {
            if name_attr.starts_with("LM_") {
                rotation_lmid = Some(name_attr.to_owned());
                break;
            }
        }
        for child in el.select(&attr_lmid_sel) {
            if let Some(found) = first_attr(child, &["lmid", "data-lmid", "data-id"]) {
                rotation_lmid = Some(found);
                break;
            }
        }
        if rotation_lmid.is_some() {
            break;
        }
        for input in el.select(&hidden_input_sel) {
            if let Some(val) = input.value().attr("value").map(str::trim) {
                if val.starts_with("LM_")
                    || input
                        .value()
                        .attr("name")
                        .map(|n| n.eq_ignore_ascii_case("lmid"))
                        .unwrap_or(false)
                {
                    if !val.is_empty() {
                        rotation_lmid = Some(val.to_owned());
                        break;
                    }
                }
            }
        }
        if rotation_lmid.is_some() {
            break;
        }
        for a in el.select(&link_sel) {
            if let Some(href) = a.value().attr("href") {
                if let Some(found) = extract_query_param(href, "lmid") {
                    rotation_lmid = Some(found);
                    break;
                }
            }
        }
        if rotation_lmid.is_none() {
            rotation_lmid = extract_lm_token(&el.html());
        }
        if rotation_lmid.is_some() {
            break;
        }
    }

    // 3. Extract sidebar `.btn[id="<xxid>"]` quick-button IDs.
    let btn_sel = scraper::Selector::parse(".btn[id], .btn[data-xxid]").expect("valid selector");
    let mut sidebar_button_ids = Vec::new();
    let mut seen_btns = HashSet::new();
    for el in document.select(&btn_sel) {
        if let Some(id) = first_attr(el, &["id", "data-xxid"]) {
            if seen_btns.insert(id.clone()) {
                sidebar_button_ids.push(id);
            }
        }
    }

    // 4. Extract QR code `/f/image/<btwjid>` URLs.
    let mut qr_code_urls = Vec::new();
    let mut seen_qrs = HashSet::new();
    let img_sel = scraper::Selector::parse("[src], [data-src], [style]").expect("valid selector");
    for el in document.select(&img_sel) {
        for attr in ["src", "data-src", "style"] {
            if let Some(val) = el.value().attr(attr) {
                for found in extract_image_paths(val) {
                    if seen_qrs.insert(found.clone()) {
                        qr_code_urls.push(found);
                    }
                }
            }
        }
    }
    // Also catch any `/f/image/<btwjid>` embedded in raw template text/scripts.
    for found in extract_image_paths(html) {
        if seen_qrs.insert(found.clone()) {
            qr_code_urls.push(found);
        }
    }

    // 5. Fallback department name from HTML if present.
    let name_sel =
        scraper::Selector::parse(".bm-name, .dept-name, .header-title, h1, title")
            .expect("valid selector");
    let html_name = document
        .select(&name_sel)
        .filter_map(|el| {
            let text = normalize_whitespace(&el.text().collect::<Vec<_>>().join(""));
            (!text.is_empty()).then_some(text)
        })
        .next();

    (
        columns,
        rotation_lmid,
        sidebar_button_ids,
        qr_code_urls,
        html_name,
    )
}

fn first_attr(el: scraper::ElementRef<'_>, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(val) = el.value().attr(name) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn clean_column_title(raw: &str) -> String {
    let text = normalize_whitespace(raw);
    let trimmed = text
        .trim_end_matches("更多>>")
        .trim_end_matches("更多>")
        .trim_end_matches("更多")
        .trim_end_matches("More>>")
        .trim_end_matches("MORE")
        .trim_end_matches("More")
        .trim_end_matches(">>")
        .trim_end_matches('»')
        .trim();
    trimmed.to_owned()
}

fn extract_query_param(url_or_href: &str, key: &str) -> Option<String> {
    let prefix_q = format!("?{key}=");
    let prefix_a = format!("&{key}=");
    for prefix in [prefix_q.as_str(), prefix_a.as_str()] {
        if let Some(idx) = url_or_href.find(prefix) {
            let rest = &url_or_href[idx + prefix.len()..];
            let end = rest
                .find(|c: char| matches!(c, '&' | '#' | '"' | '\'' | ' '))
                .unwrap_or(rest.len());
            let token = rest[..end].trim();
            if !token.is_empty() && token.len() <= MAX_ID_CHARS {
                return Some(token.to_owned());
            }
        }
    }
    None
}

fn extract_lm_token(text: &str) -> Option<String> {
    let idx = text.find("LM_")?;
    let rest = &text[idx..];
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .unwrap_or(rest.len());
    let token = &rest[..end];
    if token.len() > 3 && token.len() <= MAX_ID_CHARS {
        Some(token.to_owned())
    } else {
        None
    }
}

fn extract_image_paths(text: &str) -> Vec<String> {
    const PREFIX: &str = "/f/image/";
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(idx) = rest.find(PREFIX) {
        let after = &rest[idx + PREFIX.len()..];
        let end = after
            .find(|c: char| {
                matches!(
                    c,
                    '"' | '\'' | ')' | ' ' | '\t' | '\r' | '\n' | '<' | '>' | '?' | '#'
                )
            })
            .unwrap_or(after.len());
        let id = after[..end].trim();
        if !id.is_empty() && id.len() <= MAX_ID_CHARS {
            out.push(format!("{PREFIX}{id}"));
        }
        rest = &after[end..];
    }
    out
}

fn parse_article_items(
    arr: &[Value],
    context: &'static str,
) -> Result<Vec<DepartmentColumnArticle>, InfoDepartmentError> {
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(context, "article item must be an object"))?;
        let xxid = first_string_field(obj, &["xxid", "id", "xxId", "articleId"])
            .ok_or_else(|| malformed(context, "article item missing xxid"))?;
        let title =
            first_string_field(obj, &["bt", "title", "xxbt", "mc", "name"]).unwrap_or_default();
        let publish_time =
            first_string_field(obj, &["fbsj", "publishTime", "fbDate", "cjsj", "sj", "date"]);
        let department_name =
            first_string_field(obj, &["fbdwmc", "dwmc", "lydwmc", "bmmc", "fbdw"]);
        let lmid = first_string_field(obj, &["lmid", "lmId"]);
        let lmmc = first_string_field(obj, &["lmmc", "lmMc"]);
        let url = first_string_field(obj, &["url", "xxlj", "ljdz", "href", "detailUrl"])
            .or_else(|| Some(format!("/f/info/xxfb_fg/xnzx/template/detail?xxid={xxid}")));
        let is_top = obj
            .get("sfzd")
            .or_else(|| obj.get("isTop"))
            .and_then(value_as_bool)
            .unwrap_or(false);
        let is_new = obj
            .get("sfnew")
            .or_else(|| obj.get("isNew"))
            .and_then(value_as_bool)
            .unwrap_or(false);
        let read_count = first_i64_field(obj, &["ydcs", "llcs", "readCount", "hits", "clickCount"]);

        out.push(DepartmentColumnArticle {
            xxid,
            title,
            publish_time,
            department_name,
            lmid,
            lmmc,
            url,
            is_top,
            is_new,
            read_count,
        });
    }
    Ok(out)
}

fn collect_event_entries(
    arr: &[Value],
    date_hint: Option<&str>,
    out: &mut Vec<DepartmentEventItem>,
    context: &'static str,
) -> Result<(), InfoDepartmentError> {
    for entry in arr {
        let obj = entry
            .as_object()
            .ok_or_else(|| malformed(context, "event entry must be an object"))?;

        // Support date-grouped buckets such as `{"date": "2026-04-01", "list": [...]}`.
        if let Some(nested) = obj
            .get("list")
            .or_else(|| obj.get("hdList"))
            .or_else(|| obj.get("events"))
            .or_else(|| obj.get("dataList"))
            .and_then(Value::as_array)
        {
            let bucket_date = first_string_field(obj, &["rq", "date", "hdrq", "day"]);
            collect_event_entries(nested, bucket_date.as_deref().or(date_hint), out, context)?;
            continue;
        }

        let id = first_string_field(obj, &["hdrc_id", "hdrcId", "hdid", "id"])
            .ok_or_else(|| malformed(context, "event item missing id"))?;
        let title = first_string_field(obj, &["hdmc", "bt", "title", "name", "mc"])
            .unwrap_or_default();
        let start_time = first_string_field(
            obj,
            &["kssj", "hdkssj", "startTime", "start", "kssjStr"],
        );
        let end_time =
            first_string_field(obj, &["jssj", "hdjssj", "endTime", "end", "jssjStr"]);
        let date = first_string_field(obj, &["hdrq", "rq", "date", "ksrq"])
            .or_else(|| date_hint.map(str::to_owned));
        let location = first_string_field(obj, &["hddd", "dd", "location", "address", "place"]);
        let organizer = first_string_field(
            obj,
            &["fbdwmc", "zbdw", "cjfmc", "cjf", "organizer", "dwmc"],
        );
        let category = first_string_field(obj, &["hdlxmc", "hdlx", "category", "type"]);
        let url = first_string_field(obj, &["url", "ljdz", "href", "detailUrl"])
            .or_else(|| Some(format!("/f/info/hdrc_fg/common/detail?hdrc_id={id}")));

        out.push(DepartmentEventItem {
            id,
            title,
            start_time,
            end_time,
            date,
            location,
            organizer,
            category,
            url,
        });
    }
    Ok(())
}

fn looks_like_date_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..10].iter().all(u8::is_ascii_digit)
}

fn looks_like_login_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("id.tsinghua.edu.cn")
        || lower.contains("do/off/ui/auth/login")
        || lower.contains("/login?")
}

fn extract_html_redirect_target(html: &str) -> Option<String> {
    let document = scraper::Html::parse_document(html);
    let meta_sel = scraper::Selector::parse("meta[http-equiv]").expect("valid selector");
    for meta in document.select(&meta_sel) {
        if meta
            .value()
            .attr("http-equiv")
            .map(|v| v.eq_ignore_ascii_case("refresh"))
            .unwrap_or(false)
        {
            if let Some(content) = meta.value().attr("content") {
                let lower = content.to_ascii_lowercase();
                if let Some(pos) = lower.find("url=") {
                    let target = content[pos + 4..]
                        .trim()
                        .trim_matches(|c: char| matches!(c, '"' | '\''));
                    if !target.is_empty() {
                        return Some(target.to_owned());
                    }
                }
            }
        }
    }
    for marker in ["window.location.href", "location.href", "location.replace("] {
        if let Some(idx) = html.find(marker) {
            let rest = &html[idx + marker.len()..];
            if let Some(q_idx) = rest.find(|c: char| matches!(c, '"' | '\'')) {
                let quote = rest.as_bytes()[q_idx] as char;
                let after = &rest[q_idx + 1..];
                if let Some(end) = after.find(quote) {
                    let target = after[..end].trim();
                    if !target.is_empty() {
                        return Some(target.to_owned());
                    }
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_department_favorite_paths_and_rejects_bad_codes() {
        assert_eq!(
            build_department_is_favorite_path("JWC").unwrap(),
            "/b/info/gxfw_fg/common/isFavorite/departmentcode/JWC"
        );
        assert_eq!(
            build_department_add_favorite_path("JWC").unwrap(),
            "/b/info/gxfw_fg/common/addFavorite/departmentcode/JWC"
        );
        assert_eq!(
            build_department_del_favorite_path("JWC").unwrap(),
            "/b/info/gxfw_fg/common/delFavorite/departmentcode/JWC"
        );
        assert!(build_department_is_favorite_path("").is_err());
        assert!(build_department_add_favorite_path("../etc").is_err());
    }

    #[test]
    fn parses_department_info_payload() {
        let body = r#"{
            "result": "success",
            "object": {
                "departmentCode": "JWC",
                "dwh": "0101",
                "dwmc": "教务处",
                "ywmc": "Academic Affairs Office",
                "bmjj": "负责本科教学管理与服务。",
                "logoUrl": "/img/jwc-logo.png",
                "lxdh": "010-62781234",
                "email": "jwc@tsinghua.edu.cn"
            }
        }"#;
        let info = parse_department_info(body, "FALLBACK").expect("department info");
        assert_eq!(info.code, "JWC");
        assert_eq!(info.dwh.as_deref(), Some("0101"));
        assert_eq!(info.name, "教务处");
        assert_eq!(info.english_name.as_deref(), Some("Academic Affairs Office"));
        assert_eq!(info.contact_phone.as_deref(), Some("010-62781234"));
    }

    #[test]
    fn parses_department_rotations_and_columns() {
        let rot_body = r#"{
            "result": "success",
            "object": [
                {
                    "id": "ROT-1",
                    "bt": "春季学期选课指南",
                    "tplj": "/upload/rot1.jpg",
                    "ljdz": "/f/info/xxfb_fg/xnzx/template/detail?xxid=555",
                    "px": 1
                }
            ]
        }"#;
        let rots = parse_department_rotations(rot_body).expect("rotations");
        assert_eq!(rots.len(), 1);
        assert_eq!(rots[0].id, "ROT-1");
        assert_eq!(rots[0].image_url.as_deref(), Some("/upload/rot1.jpg"));
        assert_eq!(rots[0].sort_order, Some(1));

        let col_body = r#"{
            "result": "success",
            "object": [
                {"lmid": "LM_JWC_TZ", "lmmc": "教务通知", "dwh": "0101", "px": 1},
                {"lmid": "LM_JWC_XW", "lmmc": "教务新闻", "dwh": "0101", "px": 2}
            ]
        }"#;
        let cols = parse_department_columns(col_body).expect("columns");
        assert_eq!(cols.len(), 2);
        assert_eq!(cols[0].lmid, "LM_JWC_TZ");
        assert_eq!(cols[0].name, "教务通知");
        assert_eq!(cols[1].sort_order, Some(2));
    }

    #[test]
    fn parses_department_favorite_status_and_write_results() {
        assert!(parse_department_is_favorite(r#"{"result":"success","object":true}"#).unwrap());
        assert!(!parse_department_is_favorite(r#"{"result":"success","object":false}"#).unwrap());
        assert!(
            parse_department_is_favorite(r#"{"result":"success","object":{"isFavorite":"1"}}"#)
                .unwrap()
        );

        let write_ok = parse_department_write_result(r#"{"result":"success","msg":"收藏成功"}"#)
            .expect("write ok");
        assert!(write_ok.success);
        assert_eq!(write_ok.message.as_deref(), Some("收藏成功"));

        let write_err = parse_department_write_result(r#"{"result":"error","msg":"请重新登录"}"#);
        assert_eq!(write_err, Err(InfoDepartmentError::LoginRequired));
    }

    #[test]
    fn rejects_html_login_and_business_failure() {
        let html = "<html><form><input name='i_user'>id.tsinghua.edu.cn</form></html>";
        assert_eq!(
            parse_department_info(html, "JWC"),
            Err(InfoDepartmentError::HtmlLoginPage)
        );
        let biz = r#"{"result":"error","msg":"部门不存在","object":null}"#;
        assert_eq!(
            parse_department_columns(biz),
            Err(InfoDepartmentError::BusinessFailure {
                message: "部门不存在".to_owned()
            })
        );
    }

    #[test]
    fn parses_directory_html_with_route_links_groups_and_legacy_codes() {
        let body = r#"{
            "result": "success",
            "object": {
                "nr": "<h3>党政机构</h3><ul><li><a href=\"/f/info/route?id=route0123456789abcdef0123456789abcdef\">教务处</a></li><li><a href=\"/f/info/route?id=route11112222333344445555666677778888\">研究生院</a></li></ul><p><strong>院系：</strong></p><table><tr><td><a href=\"/f/info/route?id=routefedcba9876543210fedcba9876543210\">计算机系</a></td><td><a href=\"/f/info/xxfb_fg/bmsymbb/departmentalView?code=0109\">物理系</a></td></tr></table>"
            }
        }"#;

        let entries = parse_department_directory_html(body).expect("directory entries");
        assert_eq!(entries.len(), 4);

        assert_eq!(entries[0].name, "教务处");
        assert_eq!(
            entries[0].route_id.as_deref(),
            Some("route0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            entries[0].department_code,
            "route0123456789abcdef0123456789abcdef"
        );
        assert_eq!(entries[0].code, entries[0].department_code);
        assert_eq!(
            entries[0].route_url.as_deref(),
            Some("https://info.tsinghua.edu.cn/f/info/route?id=route0123456789abcdef0123456789abcdef")
        );
        assert_eq!(entries[0].category.as_deref(), Some("党政机构"));

        assert_eq!(entries[1].name, "研究生院");
        assert_eq!(entries[1].category.as_deref(), Some("党政机构"));

        assert_eq!(entries[2].name, "计算机系");
        assert_eq!(
            entries[2].route_id.as_deref(),
            Some("routefedcba9876543210fedcba9876543210")
        );
        assert_eq!(entries[2].category.as_deref(), Some("院系"));

        // Legacy `code=` link remains supported.
        assert_eq!(entries[3].name, "物理系");
        assert_eq!(entries[3].code, "0109");
        assert_eq!(entries[3].department_code, "0109");
        assert_eq!(entries[3].route_id, None);
        assert_eq!(entries[3].category.as_deref(), Some("院系"));
    }

    #[test]
    fn parses_department_route_locations_and_targets() {
        let internal = parse_department_route_location(
            Some("route0123456789abcdef0123456789abcdef"),
            "https://info.tsinghua.edu.cn/f/info/xxfb_fg/bmsymbb/departmentalView?code=0101",
            302,
        )
        .expect("internal route");
        assert_eq!(internal.department_code.as_deref(), Some("0101"));
        assert!(!internal.is_external);
        assert_eq!(internal.status_code, 302);

        let external = parse_department_route_location(
            Some("routefedcba9876543210fedcba9876543210"),
            "https://www.cs.tsinghua.edu.cn/",
            302,
        )
        .expect("external route");
        assert_eq!(external.department_code, None);
        assert!(external.is_external);
        assert_eq!(external.target_url, "https://www.cs.tsinghua.edu.cn/");

        let login = parse_department_route_location(
            Some("route0123456789abcdef0123456789abcdef"),
            "https://id.tsinghua.edu.cn/do/off/ui/auth/login/form/123",
            302,
        );
        assert_eq!(login, Err(InfoDepartmentError::LoginRequired));

        let (path, query, rid) =
            build_department_route_target("route0123456789abcdef0123456789abcdef")
                .expect("bare route_id");
        assert_eq!(path, DEPARTMENT_ROUTE_PATH);
        assert_eq!(
            query,
            vec![(
                "id".to_owned(),
                "route0123456789abcdef0123456789abcdef".to_owned()
            )]
        );
        assert_eq!(rid.as_deref(), Some("route0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn parses_department_template_sidebar_and_assembles_overview() {
        let template_body = r#"{
            "result": "success",
            "object": {
                "code": "0101",
                "dwh": "0101",
                "bmmc": "教务处",
                "zsnr": "&lt;div class=&quot;wrap&quot;&gt;&lt;div id=&quot;lunbo&quot; lmid=&quot;LM_JWC_LB&quot;&gt;&lt;/div&gt;&lt;div class=&quot;lanmu&quot; id=&quot;LM_JWC_TZ&quot; lmmc=&quot;教务通知&quot;&gt;&lt;span class=&quot;title&quot;&gt;教务通知&lt;/span&gt;&lt;/div&gt;&lt;div class=&quot;lanmu&quot; data-lmid=&quot;LM_JWC_XW&quot;&gt;&lt;span class=&quot;title&quot;&gt;教务新闻 更多&gt;&gt;&lt;/span&gt;&lt;/div&gt;&lt;div class=&quot;sidebar&quot;&gt;&lt;button class=&quot;btn&quot; id=&quot;xxid_gk_01&quot;&gt;部门概况&lt;/button&gt;&lt;button class=&quot;btn&quot; id=&quot;xxid_lx_02&quot;&gt;联系我们&lt;/button&gt;&lt;/div&gt;&lt;img src=&quot;/f/image/qr_file_001&quot; /&gt;&lt;/div&gt;"
            }
        }"#;

        let tpl = parse_department_template(template_body, "0101").expect("template");
        assert_eq!(tpl.code, "0101");
        assert_eq!(tpl.name.as_deref(), Some("教务处"));
        assert_eq!(tpl.rotation_lmid.as_deref(), Some("LM_JWC_LB"));
        assert_eq!(tpl.columns.len(), 2);
        assert_eq!(tpl.columns[0].lmid, "LM_JWC_TZ");
        assert_eq!(tpl.columns[0].name, "教务通知");
        assert_eq!(tpl.columns[1].lmid, "LM_JWC_XW");
        assert_eq!(tpl.columns[1].name, "教务新闻");
        assert_eq!(
            tpl.sidebar_button_ids,
            vec!["xxid_gk_01".to_owned(), "xxid_lx_02".to_owned()]
        );
        assert_eq!(tpl.qr_code_urls, vec!["/f/image/qr_file_001".to_owned()]);

        let sidebar_body = r#"{
            "result": "success",
            "object": [
                {
                    "xxid": "xxid_gk_01",
                    "bt": "部门概况",
                    "url": "/f/info/xxfb_fg/xnzx/template/detail?xxid=xxid_gk_01",
                    "url_mobile": "/m/detail?xxid=xxid_gk_01",
                    "btwjid": "file_gk_01"
                },
                {
                    "xxid": "xxid_lx_02",
                    "bt": "联系我们",
                    "url": "/f/info/xxfb_fg/xnzx/template/detail?xxid=xxid_lx_02",
                    "url_mobile": null,
                    "btwjid": null
                }
            ]
        }"#;
        let links = parse_department_sidebar_links(sidebar_body).expect("sidebar links");
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].xxid, "xxid_gk_01");
        assert_eq!(links[0].title, "部门概况");
        assert_eq!(links[0].url_mobile.as_deref(), Some("/m/detail?xxid=xxid_gk_01"));
        assert_eq!(links[0].btwjid.as_deref(), Some("file_gk_01"));

        let info = assemble_department_info(&tpl, &links);
        assert_eq!(info.code, "0101");
        assert_eq!(info.name, "教务处");
        assert_eq!(info.columns.len(), 2);
        assert_eq!(info.sidebar_links.len(), 2);
        assert_eq!(info.rotation_lmid.as_deref(), Some("LM_JWC_LB"));
        assert_eq!(
            info.website_url.as_deref(),
            Some("/f/info/xxfb_fg/xnzx/template/detail?xxid=xxid_gk_01")
        );
        assert_eq!(info.description.as_deref(), Some("部门概况 / 联系我们"));
    }

    #[test]
    fn parses_column_articles_and_rotation_data_list() {
        let articles_body = r#"{
            "result": "success",
            "object": {
                "dataList": [
                    {
                        "xxid": "art_001",
                        "bt": "关于2026年春季学期选课的通知",
                        "fbsj": "2026-02-20 09:00",
                        "fbdwmc": "教务处",
                        "lmid": "LM_JWC_TZ",
                        "lmmc": "教务通知",
                        "sfzd": "1",
                        "sfnew": true,
                        "ydcs": 1234
                    }
                ]
            }
        }"#;
        let articles = parse_department_column_articles(articles_body).expect("column articles");
        assert_eq!(articles.len(), 1);
        assert_eq!(articles[0].xxid, "art_001");
        assert_eq!(articles[0].title, "关于2026年春季学期选课的通知");
        assert!(articles[0].is_top);
        assert!(articles[0].is_new);
        assert_eq!(articles[0].read_count, Some(1234));
        assert_eq!(
            articles[0].url.as_deref(),
            Some("/f/info/xxfb_fg/xnzx/template/detail?xxid=art_001")
        );

        let rot_body = r#"{
            "result": "success",
            "object": {
                "dataList": [
                    {
                        "xxid": "rot_xx_99",
                        "bt": "新生报到专题",
                        "btwjid": "img_99",
                        "px": 1
                    }
                ]
            }
        }"#;
        let rots = parse_department_rotations(rot_body).expect("rotations dataList");
        assert_eq!(rots.len(), 1);
        assert_eq!(rots[0].id, "rot_xx_99");
        assert_eq!(rots[0].image_url.as_deref(), Some("/f/image/img_99"));
        assert_eq!(
            rots[0].link_url.as_deref(),
            Some("/f/info/xxfb_fg/xnzx/template/detail?xxid=rot_xx_99")
        );
    }

    #[test]
    fn parses_department_news_apps_and_events() {
        let news_body = r#"{
            "result": "success",
            "object": {
                "currentPage": 2,
                "totalCount": 45,
                "dataList": [
                    {"xxid": "n1", "bt": "本科教学成果奖公示", "fbsj": "2026-03-01"}
                ]
            }
        }"#;
        let news_page = parse_department_news_page(news_body, 2, 20).expect("news page");
        assert_eq!(news_page.current_page, 2);
        assert_eq!(news_page.total_count, Some(45));
        assert_eq!(news_page.total_pages, Some(3));
        assert_eq!(news_page.items.len(), 1);
        assert_eq!(news_page.items[0].xxid, "n1");

        let apps_body = r#"{
            "result": "success",
            "object": [
                {
                    "yyfwid": "app_xk",
                    "yyfwmc": "本科选课系统",
                    "yyfwjj": "本科生选课与退课服务",
                    "ywlbmc": "教学科研",
                    "fzbmmc": "教务处",
                    "fzbmm": "0101",
                    "sfsc": true
                }
            ]
        }"#;
        let apps_page = parse_department_apps_page(apps_body, 1).expect("apps page");
        assert_eq!(apps_page.items.len(), 1);
        assert_eq!(apps_page.items[0].yyfwid, "app_xk");
        assert_eq!(apps_page.items[0].name, "本科选课系统");
        assert!(apps_page.items[0].is_favorite);
        assert_eq!(
            apps_page.items[0].url.as_deref(),
            Some("/f/info/portal_fg/common/roamingToApp?yyfwid=app_xk")
        );
        assert_eq!(
            parse_department_apps_size(r#"{"result":"success","object":18}"#).unwrap(),
            18
        );
        assert_eq!(
            parse_department_apps_size(r#"{"result":"success","object":{"total":"24"}}"#).unwrap(),
            24
        );

        let month_events_body = r#"{
            "result": "success",
            "object": {
                "2026-04-10": [
                    {
                        "hdrc_id": "ev_1",
                        "hdmc": "教务处开放日",
                        "kssj": "14:00",
                        "jssj": "16:00",
                        "hddd": "六教6A101",
                        "fbdwmc": "教务处"
                    }
                ]
            }
        }"#;
        let month_events = parse_department_events(month_events_body).expect("month events");
        assert_eq!(month_events.len(), 1);
        assert_eq!(month_events[0].id, "ev_1");
        assert_eq!(month_events[0].date.as_deref(), Some("2026-04-10"));
        assert_eq!(month_events[0].location.as_deref(), Some("六教6A101"));

        let day_events_body = r#"{
            "result": "success",
            "object": {
                "resultList": [
                    {
                        "hdrc_id": "ev_2",
                        "hdmc": "培养方案宣讲会",
                        "hdrq": "2026-04-11",
                        "kssj": "10:00"
                    }
                ]
            }
        }"#;
        let day_events = parse_department_events(day_events_body).expect("day events");
        assert_eq!(day_events.len(), 1);
        assert_eq!(day_events[0].id, "ev_2");
        assert_eq!(day_events[0].title, "培养方案宣讲会");
    }

    #[test]
    fn parses_department_directory_from_nested_xx_dto_nr() {
        let body = r#"{
            "result": "success",
            "object": {
                "pxfs": "1",
                "xxDto": {
                    "nr": "<h3>院系机构</h3><a href=\"/f/info/route?id=route0123456789abcdef0123456789abcdef\">计算机科学与技术系</a>"
                }
            }
        }"#;
        let entries = parse_department_directory_html(body).expect("parse nested xxDto directory");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "计算机科学与技术系");
        assert_eq!(entries[0].category.as_deref(), Some("院系机构"));
        assert_eq!(
            entries[0].route_id.as_deref(),
            Some("route0123456789abcdef0123456789abcdef")
        );
    }
}
