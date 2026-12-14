//! Tsinghua INFO Department Portal (`xxfb_fg/bmsymbb/*` +
//! `gxfw_fg/common/{is,add,del}Favorite/departmentcode/{code}`) protocol
//! definitions, path builders, strict JSON parsers, and `InfoSessionAdapter`
//! async helpers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::info_session::InfoSessionAdapter;
use crate::session::SessionCoordinator;

// ---------------------------------------------------------------------------
// Endpoint path constants
// ---------------------------------------------------------------------------

/// Department portal metadata endpoint (`GET`/`POST ?departmentCode={code}`).
pub const DEPARTMENT_INFO_PATH: &str = "/b/xxfb_fg/bmsymbb/getDepartmentInfo";

/// Department portal banner/carousel rotation items endpoint.
pub const DEPARTMENT_ROTATIONS_PATH: &str = "/b/xxfb_fg/bmsymbb/department/rotationList";

/// Department portal column list endpoint (`GET ?dwh={dwh}`).
pub const DEPARTMENT_COLUMNS_PATH: &str = "/b/xxfb_fg/bmsymbb/department/getLmListByDwh";

/// Check whether a department is favorited (`/{code}`).
pub const DEPARTMENT_IS_FAVORITE_PREFIX: &str = "/b/info/gxfw_fg/common/isFavorite/departmentcode";

/// Add a department to favorites (`/{code}`).
pub const DEPARTMENT_ADD_FAVORITE_PREFIX: &str =
    "/b/info/gxfw_fg/common/addFavorite/departmentcode";

/// Remove a department from favorites (`/{code}`).
pub const DEPARTMENT_DEL_FAVORITE_PREFIX: &str =
    "/b/info/gxfw_fg/common/delFavorite/departmentcode";

/// Canonical INFO news article ID listing the 72-unit Tsinghua department directory.
pub const DEPARTMENT_DIRECTORY_XXID: &str = "372d05527bf1574c017bf16bfa0d0000";

/// Detail endpoint used to fetch the 72-unit Tsinghua department directory.
pub const DEPARTMENT_DIRECTORY_DETAIL_PATH: &str = "/b/info/xxfb_fg/xnzx/template/detail";

/// Recent news items scoped to a department (`POST`).
pub const DEPARTMENT_RECENT_INFO_PATH: &str =
    "/b/xnzx/search/info/xxfb_fg/teacher/getRecentlyInfo";

/// Apps scoped to one or more responsible department codes (`POST fzbmmArray`).
pub const DEPARTMENT_APPS_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/teacher/getAppList";

const MAX_RESPONSE_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_ID_CHARS: usize = 128;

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

/// Metadata for a Tsinghua department portal page from [`DEPARTMENT_INFO_PATH`].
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

/// News/information column belonging to a department from
/// [`DEPARTMENT_COLUMNS_PATH`].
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
    })
}

/// Parses department portal rotation/carousel banners from
/// [`DEPARTMENT_ROTATIONS_PATH`].
pub fn parse_department_rotations(
    body: &str,
) -> Result<Vec<DepartmentRotationItem>, InfoDepartmentError> {
    const CTX: &str = "department_rotations";
    let payload = parse_info_json_payload(body, CTX)?;
    let arr = extract_array(&payload, &["rotationList", "bannerList", "dataList", "list", "rows", "data"])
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
            &["tplj", "imgUrl", "imageUrl", "picUrl", "tpdz", "imgPath", "wjid"],
        );
        let link_url = first_string_field(
            obj,
            &["ljdz", "linkUrl", "href", "jumpUrl", "tzdz", "xxlj", "url"],
        );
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

// ---------------------------------------------------------------------------
// Async InfoSessionAdapter helpers
// ---------------------------------------------------------------------------

/// Fetches department portal metadata via
/// `/b/xxfb_fg/bmsymbb/getDepartmentInfo`.
pub async fn fetch_department_info(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<DepartmentInfo, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let body = session
        .post_portal_form(
            coordinator,
            DEPARTMENT_INFO_PATH,
            &[
                ("departmentCode", code.as_str()),
                ("code", code.as_str()),
                ("dwh", code.as_str()),
            ],
            &[("departmentCode", code.as_str())],
        )
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_info(&body, &code)
}

/// Fetches department portal banner rotations via
/// `/b/xxfb_fg/bmsymbb/department/rotationList`.
pub async fn fetch_department_rotations(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    code: &str,
) -> Result<Vec<DepartmentRotationItem>, InfoDepartmentError> {
    let code = validate_identifier(code, "code")?;
    let body = session
        .post_portal_form(
            coordinator,
            DEPARTMENT_ROTATIONS_PATH,
            &[
                ("departmentCode", code.as_str()),
                ("code", code.as_str()),
                ("dwh", code.as_str()),
            ],
            &[("departmentCode", code.as_str())],
        )
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_rotations(&body)
}

/// Fetches department portal columns via
/// `/b/xxfb_fg/bmsymbb/department/getLmListByDwh?dwh={dwh}`.
pub async fn fetch_department_columns(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    dwh: &str,
) -> Result<Vec<DepartmentColumn>, InfoDepartmentError> {
    let dwh = validate_identifier(dwh, "dwh")?;
    let body = session
        .get_portal_page(
            coordinator,
            DEPARTMENT_COLUMNS_PATH,
            &[("dwh", dwh.as_str())],
        )
        .await
        .map_err(|err| InfoDepartmentError::Session {
            message: err.to_string(),
        })?;
    parse_department_columns(&body)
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

/// One Tsinghua department/unit entry from the canonical 72-unit INFO directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepartmentDirectoryEntry {
    pub code: String,
    pub name: String,
    pub category: Option<String>,
    pub url: Option<String>,
}

/// Parses the 72-unit Tsinghua department directory returned by
/// [`DEPARTMENT_DIRECTORY_DETAIL_PATH`] (JSON envelope with HTML `nr` or raw HTML).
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
            first_string_field(obj, &["nr", "content", "html", "xxnr"]).unwrap_or_default()
        } else if let Some(s) = payload.as_str() {
            s.to_owned()
        } else {
            String::new()
        }
    } else {
        trimmed.to_owned()
    };

    if html_content.trim().is_empty() {
        return Ok(Vec::new());
    }

    let document = scraper::Html::parse_document(&html_content);
    let a_sel = scraper::Selector::parse("a[href]").expect("valid selector");
    let mut entries = Vec::new();
    let mut seen_codes = std::collections::HashSet::new();

    for el in document.select(&a_sel) {
        let Some(href) = el.value().attr("href") else {
            continue;
        };
        let name: String = el
            .text()
            .collect::<Vec<_>>()
            .join("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let name = name.trim().to_owned();
        if name.is_empty() {
            continue;
        }
        let code = extract_department_code_from_href(href).unwrap_or_default();
        if code.is_empty() || !seen_codes.insert(code.clone()) {
            continue;
        }
        entries.push(DepartmentDirectoryEntry {
            code,
            name,
            category: None,
            url: Some(href.trim().to_owned()),
        });
    }

    Ok(entries)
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

/// Fetches the canonical 72-unit Tsinghua department directory via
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
}
