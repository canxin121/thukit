//! Read-only Tsinghua University Hospital Medicine Query (校医院药品查询) adapter.
//!
//! Targets the unauthenticated WeChat JSON endpoint at
//! `https://wx.pt.tsinghua.edu.cn`:
//! - `POST /a/weChat/medicine/medicineListDateByWeChat`
//!   Form body: `xmmc=<name>&dqys=<page>&bm=5|6|7`
//!   (`5` = 西成药, `6` = 中成药, `7` = 中草药)
//!
//! Write operations (hospital registration and reimbursement submission) are
//! intentionally NOT implemented as native API calls; only their WebView URL
//! constants are exposed.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for the Tsinghua Hospital WeChat service.
pub const DEFAULT_HOSPITAL_BASE_URL: &str = "https://wx.pt.tsinghua.edu.cn";

/// Form-POST JSON endpoint for querying Tsinghua Hospital medicines.
pub const HOSPITAL_MEDICINE_LIST_PATH: &str = "/a/weChat/medicine/medicineListDateByWeChat";

/// WebView URL for Tsinghua Hospital appointment registration (read-only link;
/// booking is intentionally delegated to WebView).
pub const HOSPITAL_REGISTRATION_WEBVIEW_URL: &str =
    "https://wx.pt.tsinghua.edu.cn/a/weChat/register/index";

/// WebView URL for Tsinghua Hospital medical expense reimbursement (read-only
/// link; submission is intentionally delegated to WebView).
pub const HOSPITAL_REIMBURSEMENT_WEBVIEW_URL: &str =
    "https://wx.pt.tsinghua.edu.cn/a/weChat/reimbursement/index";

/// WebView URL for the Tsinghua Hospital WeChat service portal.
pub const HOSPITAL_PORTAL_WEBVIEW_URL: &str = "https://wx.pt.tsinghua.edu.cn";

/// Medicine category (`bm` parameter) supported by the hospital medicine search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HospitalMedicineCategory {
    /// Western / finished chemical medicine (`bm = "5"`, 西成药).
    WesternMedicine,
    /// Chinese patent medicine (`bm = "6"`, 中成药).
    ChinesePatentMedicine,
    /// Chinese herbal medicine (`bm = "7"`, 中草药).
    ChineseHerbalMedicine,
}

impl HospitalMedicineCategory {
    /// Returns the upstream `bm` form parameter value (`"5"`, `"6"`, or `"7"`).
    pub const fn code(self) -> &'static str {
        match self {
            Self::WesternMedicine => "5",
            Self::ChinesePatentMedicine => "6",
            Self::ChineseHerbalMedicine => "7",
        }
    }

    /// Returns the Chinese display label for this medicine category.
    pub const fn label(self) -> &'static str {
        match self {
            Self::WesternMedicine => "西成药",
            Self::ChinesePatentMedicine => "中成药",
            Self::ChineseHerbalMedicine => "中草药",
        }
    }

    /// Parses an upstream `bm` category code (`"5"`, `"6"`, or `"7"`).
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim() {
            "5" => Some(Self::WesternMedicine),
            "6" => Some(Self::ChinesePatentMedicine),
            "7" => Some(Self::ChineseHerbalMedicine),
            _ => None,
        }
    }
}

/// One medicine record returned by `/a/weChat/medicine/medicineListDateByWeChat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HospitalMedicineItem {
    /// Billing category ID (`sflbid`, 收费类别ID).
    pub sflbid: String,
    /// Billing category name (`sflbmc`, 收费类别名称).
    pub sflbmc: String,
    /// Medicine item ID (`xmid`, 项目ID).
    pub xmid: String,
    /// Medicine item name (`xmmc`, 项目名称).
    pub xmmc: String,
    /// Specification / dosage form (`gg`, 规格).
    pub gg: Option<String>,
    /// Manufacturer / origin (`cd`, 产地).
    pub cd: Option<String>,
    /// Dispensing unit (`dw`, 单位).
    pub dw: Option<String>,
    /// Unit price string in CNY (`dj`, 单价).
    pub dj: Option<String>,
}

impl HospitalMedicineItem {
    /// Parses [`Self::dj`] as a floating-point CNY price if present and valid.
    pub fn price_yuan(&self) -> Option<f64> {
        self.dj.as_deref()?.trim().parse::<f64>().ok()
    }
}

/// Errors produced by [`HospitalMedicineAdapter`] and its parser.
#[derive(Debug, Error)]
pub enum HospitalMedicineAdapterError {
    #[error("invalid hospital medicine query parameter: {0}")]
    InvalidInput(&'static str),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to decode hospital medicine JSON response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("hospital medicine API returned error status {code}: {message}")]
    ApiError { code: String, message: String },
    #[error("failed to parse hospital medicine response: {0}")]
    Parse(String),
}

/// Read-only adapter for Tsinghua Hospital medicine search.
#[derive(Clone)]
pub struct HospitalMedicineAdapter {
    transport: CampusHttpTransport,
    base_url: String,
}

impl HospitalMedicineAdapter {
    /// Creates an adapter targeting `https://wx.pt.tsinghua.edu.cn`.
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self::with_base_url(transport, DEFAULT_HOSPITAL_BASE_URL)
    }

    /// Creates an adapter targeting a custom base URL (useful for testing).
    pub fn with_base_url(transport: CampusHttpTransport, base_url: impl Into<String>) -> Self {
        Self {
            transport,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Queries hospital medicines via `POST /a/weChat/medicine/medicineListDateByWeChat`.
    ///
    /// - `query`: medicine name substring (`xmmc`), may be empty to browse by category.
    /// - `category`: `bm` category (`5` = 西成药, `6` = 中成药, `7` = 中草药).
    /// - `page`: 1-indexed page number (`dqys`).
    pub async fn search_medicines(
        &self,
        query: &str,
        category: HospitalMedicineCategory,
        page: u32,
    ) -> Result<Vec<HospitalMedicineItem>, HospitalMedicineAdapterError> {
        if page == 0 {
            return Err(HospitalMedicineAdapterError::InvalidInput(
                "page (dqys) must be at least 1",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, HOSPITAL_MEDICINE_LIST_PATH);
        let form = [
            ("xmmc", query.trim().to_owned()),
            ("dqys", page.to_string()),
            ("bm", category.code().to_owned()),
        ];
        let body = self.transport.post_form(&endpoint, &form).await?;
        parse_hospital_medicine_list_json(&body)
    }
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

fn pick_string(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(v) = obj.get(*key).and_then(value_as_clean_string) {
            return Some(v);
        }
    }
    None
}

fn extract_medicine_array<'a>(
    root: &'a Value,
) -> Result<&'a [Value], HospitalMedicineAdapterError> {
    if let Some(arr) = root.as_array() {
        return Ok(arr.as_slice());
    }
    let Some(obj) = root.as_object() else {
        return Err(HospitalMedicineAdapterError::Parse(
            "expected JSON array or envelope object".to_owned(),
        ));
    };

    if let Some(code_val) = obj.get("code").or_else(|| obj.get("status"))
        && let Some(code_str) = value_as_clean_string(code_val)
        && !matches!(code_str.as_str(), "0" | "200" | "1" | "success" | "ok")
    {
        let msg = pick_string(obj, &["msg", "message", "error"]).unwrap_or_default();
        return Err(HospitalMedicineAdapterError::ApiError {
            code: code_str,
            message: msg,
        });
    }

    for key in ["list", "data", "rows", "result", "records"] {
        if let Some(val) = obj.get(key) {
            if let Some(arr) = val.as_array() {
                return Ok(arr.as_slice());
            }
            if let Some(nested) = val.as_object() {
                for inner in ["list", "rows", "records", "data"] {
                    if let Some(arr) = nested.get(inner).and_then(Value::as_array) {
                        return Ok(arr.as_slice());
                    }
                }
            }
        }
    }

    if let Some(page) = obj.get("page").and_then(Value::as_object)
        && let Some(arr) = page.get("list").and_then(Value::as_array)
    {
        return Ok(arr.as_slice());
    }

    Err(HospitalMedicineAdapterError::Parse(
        "could not locate medicine list array in response".to_owned(),
    ))
}

/// Parses the JSON payload returned by `/a/weChat/medicine/medicineListDateByWeChat`.
///
/// The upstream WeChat endpoint returns HTTP 200 with an empty body (`""`) when
/// a query matches zero medicines in the requested category (for example
/// searching a Chinese patent medicine under the Western medicine category).
pub fn parse_hospital_medicine_list_json(
    body: &str,
) -> Result<Vec<HospitalMedicineItem>, HospitalMedicineAdapterError> {
    let trimmed = body.strip_prefix('\u{feff}').unwrap_or(body).trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('<') {
        return Err(HospitalMedicineAdapterError::Parse(
            "unexpected HTML response from hospital medicine endpoint".to_owned(),
        ));
    }
    let root: Value = serde_json::from_str(trimmed)?;
    if root.is_null() {
        return Ok(Vec::new());
    }
    let items = extract_medicine_array(&root)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(xmmc) = pick_string(obj, &["xmmc", "XMMC", "name"]) else {
            continue;
        };
        let xmid = pick_string(obj, &["xmid", "XMID", "id"]).unwrap_or_default();
        let sflbid = pick_string(obj, &["sflbid", "SFLBID"]).unwrap_or_default();
        let sflbmc = pick_string(obj, &["sflbmc", "SFLBMC"]).unwrap_or_default();
        let gg = pick_string(obj, &["gg", "GG"]);
        let cd = pick_string(obj, &["cd", "CD"]);
        let dw = pick_string(obj, &["dw", "DW"]);
        let dj = pick_string(obj, &["dj", "DJ"]);
        out.push(HospitalMedicineItem {
            sflbid,
            sflbmc,
            xmid,
            xmmc,
            gg,
            cd,
            dw,
            dj,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_codes_and_labels_match_upstream() {
        assert_eq!(HospitalMedicineCategory::WesternMedicine.code(), "5");
        assert_eq!(HospitalMedicineCategory::WesternMedicine.label(), "西成药");
        assert_eq!(HospitalMedicineCategory::ChinesePatentMedicine.code(), "6");
        assert_eq!(
            HospitalMedicineCategory::ChinesePatentMedicine.label(),
            "中成药"
        );
        assert_eq!(HospitalMedicineCategory::ChineseHerbalMedicine.code(), "7");
        assert_eq!(
            HospitalMedicineCategory::ChineseHerbalMedicine.label(),
            "中草药"
        );
        assert_eq!(
            HospitalMedicineCategory::from_code("5"),
            Some(HospitalMedicineCategory::WesternMedicine)
        );
        assert_eq!(HospitalMedicineCategory::from_code("9"), None);
    }

    #[test]
    fn parses_raw_array_medicine_response() {
        let fixture = r#"[
            {
                "sflbid": "5",
                "sflbmc": "西成药",
                "xmid": "YP00123",
                "xmmc": "布洛芬缓释胶囊",
                "gg": "0.3g*20粒",
                "cd": "中美天津史克制药有限公司",
                "dw": "盒",
                "dj": "18.50"
            },
            {
                "sflbid": 6,
                "sflbmc": "中成药",
                "xmid": 90012,
                "xmmc": "连花清瘟胶囊",
                "gg": "0.35g*24粒",
                "cd": "以岭药业",
                "dw": "盒",
                "dj": 14.8
            }
        ]"#;
        let items =
            parse_hospital_medicine_list_json(fixture).expect("should parse medicine array");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].sflbid, "5");
        assert_eq!(items[0].sflbmc, "西成药");
        assert_eq!(items[0].xmid, "YP00123");
        assert_eq!(items[0].xmmc, "布洛芬缓释胶囊");
        assert_eq!(items[0].gg.as_deref(), Some("0.3g*20粒"));
        assert_eq!(items[0].cd.as_deref(), Some("中美天津史克制药有限公司"));
        assert_eq!(items[0].dw.as_deref(), Some("盒"));
        assert_eq!(items[0].dj.as_deref(), Some("18.50"));
        assert_eq!(items[0].price_yuan(), Some(18.5));

        assert_eq!(items[1].sflbid, "6");
        assert_eq!(items[1].xmid, "90012");
        assert_eq!(items[1].dj.as_deref(), Some("14.8"));
        assert_eq!(items[1].price_yuan(), Some(14.8));
    }

    #[test]
    fn parses_enveloped_medicine_response() {
        let fixture = r#"{
            "code": 200,
            "page": {
                "list": [
                    {
                        "sflbid": "7",
                        "sflbmc": "中草药",
                        "xmid": "ZY088",
                        "xmmc": "金银花",
                        "gg": "饮片",
                        "cd": "山东",
                        "dw": "克",
                        "dj": "0.45"
                    }
                ]
            }
        }"#;
        let items =
            parse_hospital_medicine_list_json(fixture).expect("should parse enveloped response");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].xmmc, "金银花");
        assert_eq!(items[0].dw.as_deref(), Some("克"));
    }

    #[test]
    fn exposes_webview_constants() {
        assert!(HOSPITAL_REGISTRATION_WEBVIEW_URL.starts_with("https://wx.pt.tsinghua.edu.cn"));
        assert!(HOSPITAL_REIMBURSEMENT_WEBVIEW_URL.starts_with("https://wx.pt.tsinghua.edu.cn"));
    }

    #[test]
    fn treats_empty_body_and_json_null_as_empty_medicine_list() {
        assert!(parse_hospital_medicine_list_json("").unwrap().is_empty());
        assert!(parse_hospital_medicine_list_json("   \r\n\t ").unwrap().is_empty());
        assert!(parse_hospital_medicine_list_json("\u{feff}").unwrap().is_empty());
        assert!(parse_hospital_medicine_list_json("null").unwrap().is_empty());
    }

    #[test]
    fn rejects_html_error_page_from_medicine_endpoint() {
        let err = parse_hospital_medicine_list_json("<!doctype html><html><body>502</body></html>")
            .expect_err("HTML must still fail");
        assert!(matches!(err, HospitalMedicineAdapterError::Parse(_)));
    }

    #[test]
    fn parses_live_lianhua_qingwen_chinese_patent_response() {
        let fixture = r#"[{"sflbid":"6","sflbmc":"中成药","xmid":"3000149801","xmmc":"连花清瘟颗粒","gg":"6g*10袋","cd":"衡水以岭药业有限公司","dw":"袋","dj":"2.33"}]"#;
        let items = parse_hospital_medicine_list_json(fixture).expect("live response");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].sflbid, "6");
        assert_eq!(items[0].sflbmc, "中成药");
        assert_eq!(items[0].xmmc, "连花清瘟颗粒");
        assert_eq!(items[0].price_yuan(), Some(2.33));
    }
}
