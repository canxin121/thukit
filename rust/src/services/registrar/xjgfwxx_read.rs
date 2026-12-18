//! Read-only Tsinghua Administrative Department Service Guide & Staff Directory
//! (`xjgfwxx.tsinghua.edu.cn`, 校机关部门服务信息导引与员工通讯录).
//!
//! Targets the 5 JSON POST endpoints served by `http://xjgfwxx.tsinghua.edu.cn/`:
//! - `POST /b/xjgfwcx/index/left` — list of administrative departments
//! - `POST /b/xjgfwcx/index/right_init` — initial department detail view (optional `dwbh`)
//! - `POST /b/xjgfwcx/index/right` (form `dwbh`) — department detail (leaders, offices + map coords, services)
//! - `POST /b/xjgfwcx/index/right_txl` (form `dwbh`) — department staff directory
//! - `POST /b/xjgfwcx/index/query_sx` (form `condition`) — cross-department service & office lookup
//!
//! Also provides [`build_campus_map_url`] for building `thmap.jsp?name=...&pos=...` links.

use std::collections::HashMap;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for the Tsinghua administrative service guide.
pub const DEFAULT_XJGFWXX_BASE_URL: &str = "http://xjgfwxx.tsinghua.edu.cn";

/// Endpoint listing administrative departments on the left navigation pane.
pub const XJGFWXX_LEFT_PATH: &str = "/b/xjgfwcx/index/left";

/// Endpoint returning the initial right-pane department detail payload.
pub const XJGFWXX_RIGHT_INIT_PATH: &str = "/b/xjgfwcx/index/right_init";

/// Endpoint returning the right-pane detail payload for a given `dwbh`.
pub const XJGFWXX_RIGHT_PATH: &str = "/b/xjgfwcx/index/right";

/// Endpoint returning the staff directory (`txl`) for a given `dwbh`.
pub const XJGFWXX_RIGHT_TXL_PATH: &str = "/b/xjgfwcx/index/right_txl";

/// Endpoint for cross-department service item & office search (form `condition`).
pub const XJGFWXX_QUERY_SX_PATH: &str = "/b/xjgfwcx/index/query_sx";

/// Campus map viewer JSP path (`?name=...&pos=...`).
pub const XJGFWXX_CAMPUS_MAP_PATH: &str = "/thmap.jsp";

/// Summary record for one administrative department (`xjg_dwb`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgDepartmentSummary {
    pub dwbh: String,
    pub dwmc: String,
    pub px: Option<i64>,
    pub bgdd: Option<String>,
    pub bgdh: Option<String>,
    pub bgyx: Option<String>,
    pub bgcz: Option<String>,
    pub zxfs: Option<String>,
    pub wz: Option<String>,
}

/// Department leadership entry (`xjg_dwldb`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgDepartmentLeader {
    pub id: Option<String>,
    pub dwbh: Option<String>,
    pub xm: String,
    pub zw: Option<String>,
    pub fgnr: Option<String>,
    pub bgdd: Option<String>,
    pub bgdh: Option<String>,
    pub yx: Option<String>,
    pub px: Option<i64>,
}

/// Contact & map location entry for a department office (`xjg_dwks_lxfsb`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgOfficeContact {
    pub id: Option<String>,
    pub ksbh: Option<String>,
    pub dwbh: Option<String>,
    pub lxfs: Option<String>,
    pub bgdd: Option<String>,
    pub bgdh: Option<String>,
    pub bgyx: Option<String>,
    pub bgcz: Option<String>,
    pub wz: Option<String>,
    pub map_url: Option<String>,
}

/// Department office / division record (`xjg_dwksb` combined with `xjg_dwks_lxfsb`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgDepartmentOffice {
    pub ksbh: Option<String>,
    pub dwbh: Option<String>,
    pub ksmc: String,
    pub kszz: Option<String>,
    pub bgdd: Option<String>,
    pub bgdh: Option<String>,
    pub bgyx: Option<String>,
    pub bgcz: Option<String>,
    pub wz: Option<String>,
    pub px: Option<i64>,
    pub contacts: Vec<XjgOfficeContact>,
}

/// Contact & location entry attached to a service item (`sx_lxfsb`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgServiceContact {
    pub id: Option<String>,
    pub sxbh: Option<String>,
    pub ksbh: Option<String>,
    pub ksmc: Option<String>,
    pub lxfs: Option<String>,
    pub bgdd: Option<String>,
    pub bgdh: Option<String>,
    pub bgyx: Option<String>,
    pub wz: Option<String>,
    pub map_url: Option<String>,
}

/// Service item / handling matter (`sx_sxb` combined with `sx_lxfsb`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgServiceItem {
    pub sxbh: Option<String>,
    pub dwbh: Option<String>,
    pub dwmc: Option<String>,
    pub ksbh: Option<String>,
    pub ksmc: Option<String>,
    pub sxmc: String,
    pub sxnr: Option<String>,
    pub blsj: Option<String>,
    pub bldd: Option<String>,
    pub bllx: Option<String>,
    pub fwlj: Option<String>,
    pub px: Option<i64>,
    pub contacts: Vec<XjgServiceContact>,
}

/// Full department detail returned by `right_init` and `right`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgDepartmentDetail {
    pub department: Option<XjgDepartmentSummary>,
    pub leaders: Vec<XjgDepartmentLeader>,
    pub offices: Vec<XjgDepartmentOffice>,
    pub service_items: Vec<XjgServiceItem>,
    pub has_directory: bool,
}

/// Individual staff directory entry returned by `right_txl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgStaffContact {
    pub id: Option<String>,
    pub dwbh: Option<String>,
    pub xm: String,
    pub zw: Option<String>,
    pub fgnr: Option<String>,
    pub bgdh: Option<String>,
    pub yx: Option<String>,
    pub px: Option<i64>,
}

/// Department staff directory returned by `right_txl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgDepartmentDirectory {
    pub department: Option<XjgDepartmentSummary>,
    pub contacts: Vec<XjgStaffContact>,
}

/// Cross-department service search result returned by `query_sx`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XjgServiceSearchResult {
    pub condition: String,
    pub items: Vec<XjgServiceItem>,
    pub departments: Vec<XjgDepartmentSummary>,
    pub offices: Vec<XjgDepartmentOffice>,
}

/// Errors produced by [`XjgfwxxAdapter`] and its JSON parsers.
#[derive(Debug, Error)]
pub enum XjgfwxxAdapterError {
    #[error("invalid xjgfwxx query parameter: {0}")]
    InvalidInput(&'static str),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to decode xjgfwxx JSON response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("xjgfwxx API returned error status {code}: {message}")]
    ApiError { code: String, message: String },
    #[error("failed to parse xjgfwxx response: {0}")]
    Parse(String),
}

/// Builds a campus map URL `http://xjgfwxx.tsinghua.edu.cn/thmap.jsp?name=...&pos=...`.
pub fn build_campus_map_url(name: &str, pos: &str) -> String {
    build_campus_map_url_with_base(DEFAULT_XJGFWXX_BASE_URL, name, pos)
}

/// Builds a campus map URL against a custom base URL (useful for testing or proxying).
pub fn build_campus_map_url_with_base(base_url: &str, name: &str, pos: &str) -> String {
    let trimmed_base = base_url.trim_end_matches('/');
    let raw = format!("{trimmed_base}{XJGFWXX_CAMPUS_MAP_PATH}");
    if let Ok(mut url) = Url::parse(&raw) {
        url.query_pairs_mut()
            .append_pair("name", name.trim())
            .append_pair("pos", pos.trim());
        url.into()
    } else {
        format!("{raw}?name={}&pos={}", name.trim(), pos.trim())
    }
}

/// Read-only adapter for Tsinghua administrative department service guide & staff directory.
#[derive(Clone)]
pub struct XjgfwxxAdapter {
    transport: CampusHttpTransport,
    base_url: String,
}

impl XjgfwxxAdapter {
    /// Creates an adapter targeting `http://xjgfwxx.tsinghua.edu.cn`.
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self::with_base_url(transport, DEFAULT_XJGFWXX_BASE_URL)
    }

    /// Creates an adapter targeting a custom base URL (useful for testing).
    pub fn with_base_url(transport: CampusHttpTransport, base_url: impl Into<String>) -> Self {
        Self {
            transport,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Lists all administrative departments (`POST /b/xjgfwcx/index/left`).
    pub async fn list_departments(&self) -> Result<Vec<XjgDepartmentSummary>, XjgfwxxAdapterError> {
        let endpoint = format!("{}{}", self.base_url, XJGFWXX_LEFT_PATH);
        let form: [(&str, &str); 0] = [];
        let body = self.transport.post_form(&endpoint, &form).await?;
        parse_xjg_departments_json(&body)
    }

    /// Fetches the initial department detail (`POST /b/xjgfwcx/index/right_init`).
    pub async fn fetch_department_detail_init(
        &self,
        dwbh: Option<&str>,
    ) -> Result<XjgDepartmentDetail, XjgfwxxAdapterError> {
        let endpoint = format!("{}{}", self.base_url, XJGFWXX_RIGHT_INIT_PATH);
        let mut form: Vec<(&str, &str)> = Vec::new();
        if let Some(code) = dwbh.map(str::trim).filter(|v| !v.is_empty()) {
            form.push(("dwbh", code));
        }
        let body = self.transport.post_form(&endpoint, &form).await?;
        parse_xjg_department_detail_json(&body)
    }

    /// Fetches detail for a specific department (`POST /b/xjgfwcx/index/right`, form `dwbh`).
    pub async fn fetch_department_detail(
        &self,
        dwbh: &str,
    ) -> Result<XjgDepartmentDetail, XjgfwxxAdapterError> {
        let code = dwbh.trim();
        if code.is_empty() {
            return Err(XjgfwxxAdapterError::InvalidInput("dwbh must not be empty"));
        }
        let endpoint = format!("{}{}", self.base_url, XJGFWXX_RIGHT_PATH);
        let form = [("dwbh", code)];
        let body = self.transport.post_form(&endpoint, &form).await?;
        parse_xjg_department_detail_json(&body)
    }

    /// Fetches the staff directory for a department (`POST /b/xjgfwcx/index/right_txl`, form `dwbh`).
    pub async fn fetch_department_directory(
        &self,
        dwbh: &str,
    ) -> Result<XjgDepartmentDirectory, XjgfwxxAdapterError> {
        let code = dwbh.trim();
        if code.is_empty() {
            return Err(XjgfwxxAdapterError::InvalidInput("dwbh must not be empty"));
        }
        let endpoint = format!("{}{}", self.base_url, XJGFWXX_RIGHT_TXL_PATH);
        let form = [("dwbh", code)];
        let body = self.transport.post_form(&endpoint, &form).await?;
        parse_xjg_department_directory_json(&body)
    }

    /// Searches service items and responsible offices across departments
    /// (`POST /b/xjgfwcx/index/query_sx`, form `condition`).
    pub async fn search_services(
        &self,
        condition: &str,
    ) -> Result<XjgServiceSearchResult, XjgfwxxAdapterError> {
        let query = condition.trim();
        if query.is_empty() {
            return Err(XjgfwxxAdapterError::InvalidInput(
                "condition must not be empty",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, XJGFWXX_QUERY_SX_PATH);
        let form = [("condition", query)];
        let body = self.transport.post_form(&endpoint, &form).await?;
        parse_xjg_service_search_json(&body, query)
    }
}

/// Parses the JSON payload returned by `POST /b/xjgfwcx/index/left`.
pub fn parse_xjg_departments_json(
    body: &str,
) -> Result<Vec<XjgDepartmentSummary>, XjgfwxxAdapterError> {
    let root = parse_json_root(body)?;
    let payload = unwrap_envelope(&root)?;
    let items = locate_array(
        payload,
        &["xjg_dwb", "dwList", "list", "rows", "dataList", "data"],
    )
    .ok_or_else(|| {
        XjgfwxxAdapterError::Parse("could not locate department array in left response".to_owned())
    })?;

    let mut departments = Vec::with_capacity(items.len());
    for item in items {
        if let Some(obj) = item.as_object()
            && let Some(dept) = parse_department_summary(obj)
        {
            departments.push(dept);
        }
    }
    Ok(departments)
}

/// Parses the JSON payload returned by `POST /b/xjgfwcx/index/right_init` or `right`.
pub fn parse_xjg_department_detail_json(
    body: &str,
) -> Result<XjgDepartmentDetail, XjgfwxxAdapterError> {
    let root = parse_json_root(body)?;
    let payload = unwrap_envelope(&root)?;
    let obj = payload.as_object().ok_or_else(|| {
        XjgfwxxAdapterError::Parse("department detail payload must be a JSON object".to_owned())
    })?;

    let department = obj
        .get("xjg_dwb")
        .or_else(|| obj.get("dw"))
        .or_else(|| obj.get("department"))
        .and_then(|v| match v {
            Value::Object(m) => parse_department_summary(m),
            Value::Array(arr) => arr
                .first()
                .and_then(Value::as_object)
                .and_then(parse_department_summary),
            _ => None,
        })
        .or_else(|| parse_department_summary(obj));

    let leaders = obj
        .get("xjg_dwldb")
        .or_else(|| obj.get("leaders"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .filter_map(parse_leader)
                .collect()
        })
        .unwrap_or_default();

    // Standalone `xjg_dwks_lxfsb` array (may also appear nested inside each office object).
    let mut office_contacts_by_ksbh: HashMap<String, Vec<XjgOfficeContact>> = HashMap::new();
    let mut unkeyed_office_contacts: Vec<XjgOfficeContact> = Vec::new();
    if let Some(arr) = obj.get("xjg_dwks_lxfsb").and_then(Value::as_array) {
        for item in arr {
            if let Some(m) = item.as_object() {
                let contact = parse_office_contact(m, None);
                if let Some(ksbh) = contact.ksbh.clone() {
                    office_contacts_by_ksbh
                        .entry(ksbh)
                        .or_default()
                        .push(contact);
                } else {
                    unkeyed_office_contacts.push(contact);
                }
            }
        }
    }

    let mut offices: Vec<XjgDepartmentOffice> = obj
        .get("xjg_dwksb")
        .or_else(|| obj.get("offices"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .filter_map(|m| parse_office(m, &mut office_contacts_by_ksbh))
                .collect()
        })
        .unwrap_or_default();

    if !unkeyed_office_contacts.is_empty() && offices.len() == 1 {
        offices[0].contacts.extend(unkeyed_office_contacts);
    }

    // Standalone `sx_lxfsb` array (may also appear nested inside each service item).
    let mut service_contacts_by_sxbh: HashMap<String, Vec<XjgServiceContact>> = HashMap::new();
    if let Some(arr) = obj.get("sx_lxfsb").and_then(Value::as_array) {
        for item in arr {
            if let Some(m) = item.as_object() {
                let contact = parse_service_contact(m, None);
                if let Some(sxbh) = contact.sxbh.clone() {
                    service_contacts_by_sxbh
                        .entry(sxbh)
                        .or_default()
                        .push(contact);
                }
            }
        }
    }

    let service_items = obj
        .get("sx_sxb")
        .or_else(|| obj.get("service_items"))
        .or_else(|| obj.get("sxList"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .filter_map(|m| parse_service_item(m, &mut service_contacts_by_sxbh))
                .collect()
        })
        .unwrap_or_default();

    let has_directory = obj
        .get("istxl")
        .or_else(|| obj.get("isTxl"))
        .or_else(|| obj.get("has_directory"))
        .and_then(value_as_bool)
        .unwrap_or(false);

    Ok(XjgDepartmentDetail {
        department,
        leaders,
        offices,
        service_items,
        has_directory,
    })
}

/// Parses the JSON payload returned by `POST /b/xjgfwcx/index/right_txl`.
pub fn parse_xjg_department_directory_json(
    body: &str,
) -> Result<XjgDepartmentDirectory, XjgfwxxAdapterError> {
    let root = parse_json_root(body)?;
    let payload = unwrap_envelope(&root)?;

    if let Some(arr) = payload.as_array() {
        let contacts = arr
            .iter()
            .filter_map(Value::as_object)
            .filter_map(parse_staff_contact)
            .collect();
        return Ok(XjgDepartmentDirectory {
            department: None,
            contacts,
        });
    }

    let obj = payload.as_object().ok_or_else(|| {
        XjgfwxxAdapterError::Parse("directory payload must be a JSON object or array".to_owned())
    })?;

    let department = obj
        .get("xjg_dwb")
        .or_else(|| obj.get("dw"))
        .or_else(|| obj.get("department"))
        .and_then(|v| match v {
            Value::Object(m) => parse_department_summary(m),
            Value::Array(arr) => arr
                .first()
                .and_then(Value::as_object)
                .and_then(parse_department_summary),
            _ => None,
        });

    let contacts = locate_array(
        payload,
        &[
            "xjg_dwtxlb",
            "xjg_txlb",
            "txl",
            "txlList",
            "contacts",
            "list",
            "rows",
            "dataList",
        ],
    )
    .map(|arr| {
        arr.iter()
            .filter_map(Value::as_object)
            .filter_map(parse_staff_contact)
            .collect()
    })
    .unwrap_or_default();

    Ok(XjgDepartmentDirectory {
        department,
        contacts,
    })
}

/// Parses the JSON payload returned by `POST /b/xjgfwcx/index/query_sx`.
pub fn parse_xjg_service_search_json(
    body: &str,
    condition: &str,
) -> Result<XjgServiceSearchResult, XjgfwxxAdapterError> {
    let root = parse_json_root(body)?;
    let payload = unwrap_envelope(&root)?;

    if let Some(arr) = payload.as_array() {
        let mut empty_contacts = HashMap::new();
        let items = arr
            .iter()
            .filter_map(Value::as_object)
            .filter_map(|m| parse_service_item(m, &mut empty_contacts))
            .collect();
        return Ok(XjgServiceSearchResult {
            condition: condition.trim().to_owned(),
            items,
            departments: Vec::new(),
            offices: Vec::new(),
        });
    }

    let obj = payload.as_object().ok_or_else(|| {
        XjgfwxxAdapterError::Parse(
            "service search payload must be a JSON object or array".to_owned(),
        )
    })?;

    let mut service_contacts_by_sxbh: HashMap<String, Vec<XjgServiceContact>> = HashMap::new();
    if let Some(arr) = obj.get("sx_lxfsb").and_then(Value::as_array) {
        for item in arr {
            if let Some(m) = item.as_object() {
                let contact = parse_service_contact(m, None);
                if let Some(sxbh) = contact.sxbh.clone() {
                    service_contacts_by_sxbh
                        .entry(sxbh)
                        .or_default()
                        .push(contact);
                }
            }
        }
    }

    let items = locate_array(
        payload,
        &[
            "sx_sxb",
            "sxList",
            "items",
            "list",
            "rows",
            "dataList",
            "resultsList",
        ],
    )
    .map(|arr| {
        arr.iter()
            .filter_map(Value::as_object)
            .filter_map(|m| parse_service_item(m, &mut service_contacts_by_sxbh))
            .collect()
    })
    .unwrap_or_default();

    let departments = obj
        .get("xjg_dwb")
        .or_else(|| obj.get("dwList"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .filter_map(parse_department_summary)
                .collect()
        })
        .unwrap_or_default();

    let mut office_contacts_by_ksbh: HashMap<String, Vec<XjgOfficeContact>> = HashMap::new();
    if let Some(arr) = obj.get("xjg_dwks_lxfsb").and_then(Value::as_array) {
        for item in arr {
            if let Some(m) = item.as_object() {
                let contact = parse_office_contact(m, None);
                if let Some(ksbh) = contact.ksbh.clone() {
                    office_contacts_by_ksbh
                        .entry(ksbh)
                        .or_default()
                        .push(contact);
                }
            }
        }
    }

    let offices = obj
        .get("xjg_dwksb")
        .or_else(|| obj.get("ksList"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .filter_map(|m| parse_office(m, &mut office_contacts_by_ksbh))
                .collect()
        })
        .unwrap_or_default();

    Ok(XjgServiceSearchResult {
        condition: condition.trim().to_owned(),
        items,
        departments,
        offices,
    })
}

fn parse_json_root(body: &str) -> Result<Value, XjgfwxxAdapterError> {
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(XjgfwxxAdapterError::Parse(
            "xjgfwxx response body is empty".to_owned(),
        ));
    }
    Ok(serde_json::from_str(trimmed)?)
}

fn unwrap_envelope(root: &Value) -> Result<&Value, XjgfwxxAdapterError> {
    let Some(obj) = root.as_object() else {
        return Ok(root);
    };

    if let Some(result_str) = obj.get("result").and_then(value_as_clean_string)
        && !matches!(
            result_str.to_ascii_lowercase().as_str(),
            "success" | "ok" | "true" | "0" | "1" | "200"
        )
    {
        let msg = pick_string(obj, &["msg", "message", "error"]).unwrap_or_default();
        return Err(XjgfwxxAdapterError::ApiError {
            code: result_str,
            message: msg,
        });
    }

    if let Some(code_str) = obj
        .get("code")
        .or_else(|| obj.get("status"))
        .and_then(value_as_clean_string)
        && !matches!(
            code_str.to_ascii_lowercase().as_str(),
            "0" | "1" | "200" | "success" | "ok"
        )
    {
        let msg = pick_string(obj, &["msg", "message", "error"]).unwrap_or_default();
        return Err(XjgfwxxAdapterError::ApiError {
            code: code_str,
            message: msg,
        });
    }

    if let Some(inner) = obj.get("object").filter(|v| !v.is_null()) {
        return Ok(inner);
    }
    if let Some(inner) = obj.get("data").filter(|v| !v.is_null()) {
        // Only unwrap `data` if there are no domain keys directly at root.
        let has_domain_keys = obj.contains_key("xjg_dwb")
            || obj.contains_key("xjg_dwldb")
            || obj.contains_key("xjg_dwksb")
            || obj.contains_key("sx_sxb")
            || obj.contains_key("xjg_dwtxlb");
        if !has_domain_keys {
            return Ok(inner);
        }
    }

    Ok(root)
}

fn locate_array<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a [Value]> {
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

fn parse_department_summary(obj: &Map<String, Value>) -> Option<XjgDepartmentSummary> {
    let dwbh = pick_string(obj, &["dwbh", "DWBH", "id"])?;
    let dwmc = pick_string(obj, &["dwmc", "DWMC", "name"])?;
    Some(XjgDepartmentSummary {
        dwbh,
        dwmc,
        px: pick_i64(obj, &["px", "PX", "sort"]),
        bgdd: pick_string(obj, &["bgdd", "BGDD"]),
        bgdh: pick_string(obj, &["bgdh", "BGDH"]),
        bgyx: pick_string(obj, &["bgyx", "BGYX", "yx"]),
        bgcz: pick_string(obj, &["bgcz", "BGCZ"]),
        zxfs: pick_string(obj, &["zxfs", "ZXFS"]),
        wz: pick_string(obj, &["wz", "WZ"]),
    })
}

fn parse_leader(obj: &Map<String, Value>) -> Option<XjgDepartmentLeader> {
    let xm = pick_string(obj, &["xm", "XM", "name"])?;
    Some(XjgDepartmentLeader {
        id: pick_string(obj, &["id", "ID", "ldbh"]),
        dwbh: pick_string(obj, &["dwbh", "DWBH"]),
        xm,
        zw: pick_string(obj, &["zw", "ZW"]),
        fgnr: pick_string(obj, &["fgnr", "FGNR", "fgzz", "zz"]),
        bgdd: pick_string(obj, &["bgdd", "BGDD"]),
        bgdh: pick_string(obj, &["bgdh", "BGDH"]),
        yx: pick_string(obj, &["yx", "YX", "bgyx", "email"]),
        px: pick_i64(obj, &["px", "PX", "sort"]),
    })
}

fn parse_office_contact(obj: &Map<String, Value>, fallback_name: Option<&str>) -> XjgOfficeContact {
    let bgdd = pick_string(obj, &["bgdd", "BGDD"]);
    let wz = pick_string(obj, &["wz", "WZ"]);
    let map_name = bgdd.as_deref().or(fallback_name).unwrap_or_default();
    let map_url = wz.as_deref().map(|pos| build_campus_map_url(map_name, pos));

    XjgOfficeContact {
        id: pick_string(obj, &["id", "ID"]),
        ksbh: pick_string(obj, &["ksbh", "KSBH"]),
        dwbh: pick_string(obj, &["dwbh", "DWBH"]),
        lxfs: pick_string(obj, &["lxfs", "LXFS"]),
        bgdd,
        bgdh: pick_string(obj, &["bgdh", "BGDH"]),
        bgyx: pick_string(obj, &["bgyx", "BGYX", "yx"]),
        bgcz: pick_string(obj, &["bgcz", "BGCZ"]),
        wz,
        map_url,
    }
}

fn parse_office(
    obj: &Map<String, Value>,
    external_contacts: &mut HashMap<String, Vec<XjgOfficeContact>>,
) -> Option<XjgDepartmentOffice> {
    let ksmc = pick_string(obj, &["ksmc", "KSMC", "name"])?;
    let ksbh = pick_string(obj, &["ksbh", "KSBH", "id"]);

    let mut contacts = Vec::new();
    for key in ["xjg_dwks_lxfsb", "lxfsList", "contacts"] {
        if let Some(arr) = obj.get(key).and_then(Value::as_array) {
            for item in arr {
                if let Some(m) = item.as_object() {
                    contacts.push(parse_office_contact(m, Some(&ksmc)));
                }
            }
        }
    }
    if let Some(code) = ksbh.as_deref()
        && let Some(mut matched) = external_contacts.remove(code)
    {
        for contact in &mut matched {
            if contact.map_url.is_none()
                && let Some(pos) = contact.wz.as_deref()
            {
                let name = contact.bgdd.as_deref().unwrap_or(&ksmc);
                contact.map_url = Some(build_campus_map_url(name, pos));
            }
        }
        contacts.extend(matched);
    }

    Some(XjgDepartmentOffice {
        ksbh,
        dwbh: pick_string(obj, &["dwbh", "DWBH"]),
        ksmc,
        kszz: pick_string(obj, &["kszz", "KSZZ", "zz", "fgnr"]),
        bgdd: pick_string(obj, &["bgdd", "BGDD"]),
        bgdh: pick_string(obj, &["bgdh", "BGDH"]),
        bgyx: pick_string(obj, &["bgyx", "BGYX", "yx"]),
        bgcz: pick_string(obj, &["bgcz", "BGCZ"]),
        wz: pick_string(obj, &["wz", "WZ"]),
        px: pick_i64(obj, &["px", "PX", "sort"]),
        contacts,
    })
}

fn parse_service_contact(
    obj: &Map<String, Value>,
    fallback_name: Option<&str>,
) -> XjgServiceContact {
    let bgdd = pick_string(obj, &["bgdd", "BGDD", "bldd"]);
    let ksmc = pick_string(obj, &["ksmc", "KSMC"]);
    let wz = pick_string(obj, &["wz", "WZ"]);
    let map_name = bgdd
        .as_deref()
        .or(ksmc.as_deref())
        .or(fallback_name)
        .unwrap_or_default();
    let map_url = wz.as_deref().map(|pos| build_campus_map_url(map_name, pos));

    XjgServiceContact {
        id: pick_string(obj, &["id", "ID"]),
        sxbh: pick_string(obj, &["sxbh", "SXBH"]),
        ksbh: pick_string(obj, &["ksbh", "KSBH"]),
        ksmc,
        lxfs: pick_string(obj, &["lxfs", "LXFS"]),
        bgdd,
        bgdh: pick_string(obj, &["bgdh", "BGDH"]),
        bgyx: pick_string(obj, &["bgyx", "BGYX", "yx"]),
        wz,
        map_url,
    }
}

fn parse_service_item(
    obj: &Map<String, Value>,
    external_contacts: &mut HashMap<String, Vec<XjgServiceContact>>,
) -> Option<XjgServiceItem> {
    let sxmc = pick_string(obj, &["sxmc", "SXMC", "mc", "name", "title"])?;
    let sxbh = pick_string(obj, &["sxbh", "SXBH", "id"]);

    let mut contacts = Vec::new();
    for key in ["sx_lxfsb", "lxfsList", "contacts"] {
        if let Some(arr) = obj.get(key).and_then(Value::as_array) {
            for item in arr {
                if let Some(m) = item.as_object() {
                    contacts.push(parse_service_contact(m, Some(&sxmc)));
                }
            }
        }
    }
    if let Some(code) = sxbh.as_deref()
        && let Some(mut matched) = external_contacts.remove(code)
    {
        for contact in &mut matched {
            if contact.map_url.is_none()
                && let Some(pos) = contact.wz.as_deref()
            {
                let name = contact
                    .bgdd
                    .as_deref()
                    .or(contact.ksmc.as_deref())
                    .unwrap_or(&sxmc);
                contact.map_url = Some(build_campus_map_url(name, pos));
            }
        }
        contacts.extend(matched);
    }

    Some(XjgServiceItem {
        sxbh,
        dwbh: pick_string(obj, &["dwbh", "DWBH"]),
        dwmc: pick_string(obj, &["dwmc", "DWMC"]),
        ksbh: pick_string(obj, &["ksbh", "KSBH"]),
        ksmc: pick_string(obj, &["ksmc", "KSMC"]),
        sxmc,
        sxnr: pick_string(obj, &["sxnr", "SXNR", "blzn", "nr", "content"]),
        blsj: pick_string(obj, &["blsj", "BLSJ"]),
        bldd: pick_string(obj, &["bldd", "BLDD", "bgdd"]),
        bllx: pick_string(obj, &["bllx", "BLLX"]),
        fwlj: pick_string(obj, &["fwlj", "FWLJ", "wblj", "url"]),
        px: pick_i64(obj, &["px", "PX", "sort"]),
        contacts,
    })
}

fn parse_staff_contact(obj: &Map<String, Value>) -> Option<XjgStaffContact> {
    let xm = pick_string(obj, &["xm", "XM", "name"])?;
    Some(XjgStaffContact {
        id: pick_string(obj, &["id", "ID"]),
        dwbh: pick_string(obj, &["dwbh", "DWBH"]),
        xm,
        zw: pick_string(obj, &["zw", "ZW"]),
        fgnr: pick_string(obj, &["fgnr", "FGNR", "zz"]),
        bgdh: pick_string(obj, &["bgdh", "BGDH", "dh"]),
        yx: pick_string(obj, &["yx", "YX", "bgyx", "email"]),
        px: pick_i64(obj, &["px", "PX", "sort"]),
    })
}

fn value_as_clean_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn value_as_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|v| v != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "y" | "yes" | "是" => Some(true),
            "0" | "false" | "n" | "no" | "否" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn pick_string(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(v) = obj.get(*key).and_then(value_as_clean_string) {
            return Some(v);
        }
    }
    None
}

fn pick_i64(obj: &Map<String, Value>, keys: &[&str]) -> Option<i64> {
    for key in keys {
        if let Some(v) = obj.get(*key) {
            if let Some(n) = v.as_i64() {
                return Some(n);
            }
            if let Some(s) = v.as_str()
                && let Ok(n) = s.trim().parse::<i64>()
            {
                return Some(n);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_campus_map_url_encodes_name_and_pos() {
        let url = build_campus_map_url("李兆基科技大楼", "116.3321,40.0012");
        assert!(url.starts_with("http://xjgfwxx.tsinghua.edu.cn/thmap.jsp?"));
        let parsed = Url::parse(&url).expect("valid map url");
        let pairs: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(
            pairs.get("name").map(String::as_str),
            Some("李兆基科技大楼")
        );
        assert_eq!(
            pairs.get("pos").map(String::as_str),
            Some("116.3321,40.0012")
        );
    }

    #[test]
    fn parse_left_departments_supports_envelope_and_direct_array() {
        let wrapped = r#"{
            "result": "success",
            "object": [
                {
                    "dwbh": "1001",
                    "dwmc": "教务处",
                    "px": 1,
                    "bgdd": "李兆基科技大楼B座",
                    "bgdh": "62782020",
                    "bgyx": "jwc@tsinghua.edu.cn",
                    "bgcz": "62782021",
                    "zxfs": "现场咨询/电话咨询",
                    "wz": "116.331,40.002"
                },
                {
                    "dwbh": "1002",
                    "dwmc": "研究生院",
                    "px": "2",
                    "bgdd": "李兆基科技大楼A座",
                    "bgdh": "62781111",
                    "bgyx": null
                }
            ]
        }"#;
        let depts = parse_xjg_departments_json(wrapped).expect("parse left");
        assert_eq!(depts.len(), 2);
        assert_eq!(depts[0].dwbh, "1001");
        assert_eq!(depts[0].dwmc, "教务处");
        assert_eq!(depts[0].px, Some(1));
        assert_eq!(depts[0].bgcz.as_deref(), Some("62782021"));
        assert_eq!(depts[0].zxfs.as_deref(), Some("现场咨询/电话咨询"));
        assert_eq!(depts[0].wz.as_deref(), Some("116.331,40.002"));
        assert_eq!(depts[1].px, Some(2));
        assert_eq!(depts[1].bgyx, None);
    }

    #[test]
    fn parse_right_detail_merges_sibling_and_nested_contacts() {
        let json = r#"{
            "result": "success",
            "object": {
                "xjg_dwb": {
                    "dwbh": "1001",
                    "dwmc": "教务处",
                    "px": 1,
                    "bgdd": "李兆基科技大楼B座"
                },
                "xjg_dwldb": [
                    {
                        "id": "L1",
                        "dwbh": "1001",
                        "xm": "张老师",
                        "zw": "处长",
                        "fgnr": "全面工作",
                        "bgdh": "62780001",
                        "yx": "zhang@tsinghua.edu.cn",
                        "px": 1
                    }
                ],
                "xjg_dwksb": [
                    {
                        "ksbh": "K1",
                        "dwbh": "1001",
                        "ksmc": "学籍管理办公室",
                        "kszz": "负责学籍异动与毕业审核",
                        "px": 1
                    }
                ],
                "xjg_dwks_lxfsb": [
                    {
                        "id": "C1",
                        "ksbh": "K1",
                        "bgdd": "李兆基科技大楼B326",
                        "bgdh": "62782222",
                        "wz": "116.332,40.003"
                    }
                ],
                "sx_sxb": [
                    {
                        "sxbh": "S1",
                        "dwbh": "1001",
                        "ksbh": "K1",
                        "ksmc": "学籍管理办公室",
                        "sxmc": "在学证明办理",
                        "sxnr": "持学生证到窗口或自助打印",
                        "blsj": "工作日 8:00-17:00",
                        "px": 1
                    }
                ],
                "sx_lxfsb": [
                    {
                        "id": "SC1",
                        "sxbh": "S1",
                        "ksmc": "学籍管理办公室",
                        "bgdd": "学生服务中心",
                        "bgdh": "62782222",
                        "wz": "116.330,40.001"
                    }
                ],
                "istxl": "1"
            }
        }"#;

        let detail = parse_xjg_department_detail_json(json).expect("parse detail");
        assert!(detail.has_directory);
        assert_eq!(detail.department.as_ref().unwrap().dwmc, "教务处");
        assert_eq!(detail.leaders.len(), 1);
        assert_eq!(detail.leaders[0].xm, "张老师");
        assert_eq!(detail.offices.len(), 1);
        assert_eq!(detail.offices[0].contacts.len(), 1);
        assert_eq!(
            detail.offices[0].contacts[0].wz.as_deref(),
            Some("116.332,40.003")
        );
        assert!(
            detail.offices[0].contacts[0]
                .map_url
                .as_deref()
                .unwrap()
                .contains("thmap.jsp?")
        );
        assert_eq!(detail.service_items.len(), 1);
        assert_eq!(detail.service_items[0].sxmc, "在学证明办理");
        assert_eq!(detail.service_items[0].contacts.len(), 1);
        assert_eq!(
            detail.service_items[0].contacts[0].bgdd.as_deref(),
            Some("学生服务中心")
        );
    }

    #[test]
    fn parse_right_txl_extracts_department_and_staff_contacts() {
        let json = r#"{
            "xjg_dwb": {
                "dwbh": "1001",
                "dwmc": "教务处"
            },
            "xjg_dwtxlb": [
                {
                    "id": "T1",
                    "dwbh": "1001",
                    "xm": "李老师",
                    "zw": "主管",
                    "fgnr": "选课与排课",
                    "bgdh": "62783333",
                    "yx": "li@tsinghua.edu.cn",
                    "px": 10
                }
            ]
        }"#;

        let dir = parse_xjg_department_directory_json(json).expect("parse txl");
        assert_eq!(dir.department.as_ref().unwrap().dwbh, "1001");
        assert_eq!(dir.contacts.len(), 1);
        assert_eq!(dir.contacts[0].id.as_deref(), Some("T1"));
        assert_eq!(dir.contacts[0].xm, "李老师");
        assert_eq!(dir.contacts[0].fgnr.as_deref(), Some("选课与排课"));
        assert_eq!(dir.contacts[0].px, Some(10));
    }

    #[test]
    fn parse_query_sx_extracts_cross_department_services() {
        let json = r#"{
            "result": "success",
            "object": {
                "sx_sxb": [
                    {
                        "sxbh": "S99",
                        "dwbh": "1002",
                        "dwmc": "研究生院",
                        "ksbh": "K9",
                        "ksmc": "培养办公室",
                        "sxmc": "研究生培养计划调整",
                        "sxnr": "登录信息门户提交申请"
                    }
                ],
                "sx_lxfsb": [
                    {
                        "sxbh": "S99",
                        "bgdd": "李兆基A座",
                        "bgdh": "62789999",
                        "wz": "116.333,40.004"
                    }
                ]
            }
        }"#;

        let result = parse_xjg_service_search_json(json, "培养计划").expect("parse query_sx");
        assert_eq!(result.condition, "培养计划");
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].dwmc.as_deref(), Some("研究生院"));
        assert_eq!(result.items[0].ksmc.as_deref(), Some("培养办公室"));
        assert_eq!(result.items[0].contacts.len(), 1);
    }

    #[test]
    fn parse_rejects_empty_and_error_envelopes() {
        assert!(parse_xjg_departments_json("  ").is_err());
        let err = parse_xjg_department_detail_json(r#"{"result":"error","msg":"not found"}"#)
            .unwrap_err();
        assert!(matches!(err, XjgfwxxAdapterError::ApiError { .. }));
    }
}
