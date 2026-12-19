//! Read-only Tsinghua 93001 Campus Phonebook (校内电话查号) adapter.
//!
//! Targets the unauthenticated JSON REST service at
//! `http://kf.93001.tsinghua.edu.cn:9000`:
//! - `GET /ivrapi/WeChatOneCompanyName` — top-level units (`company_type`:
//!   `"1"` = 部门, `"2"` = 院系, `"4"` = 生活服务).
//! - `GET /ivrapi/WeChatTwoCompanyName?oneCompanyName=<encoded>` — sub-units
//!   under a given top-level unit.
//! - `GET /ivrapi/WeChatList?companyAlias=<q>` or
//!   `?oneCompanyName=<>&twoCompanyName=<>` (with optional `campusCard` for
//!   internal numbers) — directory entries with phone numbers, locations,
//!   addresses, and handling matters.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for the Tsinghua 93001 campus phonebook JSON API.
pub const DEFAULT_PHONEBOOK_BASE_URL: &str = "http://kf.93001.tsinghua.edu.cn:9000";

/// Endpoint listing top-level campus units.
pub const PHONEBOOK_ONE_COMPANY_PATH: &str = "/ivrapi/WeChatOneCompanyName";

/// Endpoint listing sub-units for a top-level unit.
pub const PHONEBOOK_TWO_COMPANY_PATH: &str = "/ivrapi/WeChatTwoCompanyName";

/// Endpoint querying phonebook entries by alias or unit hierarchy.
pub const PHONEBOOK_LIST_PATH: &str = "/ivrapi/WeChatList";

/// Top-level unit category returned by `/ivrapi/WeChatOneCompanyName`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PhonebookCompanyType {
    /// Administrative department (`"1"` = 部门).
    Department,
    /// Academic school or faculty (`"2"` = 院系).
    SchoolOrFaculty,
    /// Campus life service (`"4"` = 生活服务).
    LifeService,
    /// Any other uncategorized type code returned by upstream.
    Other(String),
}

impl Serialize for PhonebookCompanyType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let s = match self {
            Self::Department => "department",
            Self::SchoolOrFaculty => "school_or_faculty",
            Self::LifeService => "life_service",
            Self::Other(code) => code.as_str(),
        };
        serializer.serialize_str(s)
    }
}

impl<'de> Deserialize<'de> for PhonebookCompanyType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum RawCompanyType {
            Str(String),
            LegacyTagged { other: String },
        }

        match RawCompanyType::deserialize(deserializer)? {
            RawCompanyType::Str(s) => match s.as_str() {
                "department" => Ok(Self::Department),
                "school_or_faculty" => Ok(Self::SchoolOrFaculty),
                "life_service" => Ok(Self::LifeService),
                other => Ok(Self::Other(other.to_owned())),
            },
            RawCompanyType::LegacyTagged { other } => Ok(Self::Other(other)),
        }
    }
}

impl PhonebookCompanyType {
    /// Parses an upstream `company_type` code (`"1"`, `"2"`, `"4"`, etc.).
    pub fn from_code(code: &str) -> Self {
        match code.trim() {
            "1" => Self::Department,
            "2" => Self::SchoolOrFaculty,
            "4" => Self::LifeService,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Returns the raw upstream `company_type` code.
    pub fn code(&self) -> &str {
        match self {
            Self::Department => "1",
            Self::SchoolOrFaculty => "2",
            Self::LifeService => "4",
            Self::Other(code) => code.as_str(),
        }
    }

    /// Returns a human-readable Chinese category label.
    pub fn label(&self) -> &str {
        match self {
            Self::Department => "部门",
            Self::SchoolOrFaculty => "院系",
            Self::LifeService => "生活服务",
            Self::Other(_) => "其他",
        }
    }
}

/// Top-level campus unit entry returned by `/ivrapi/WeChatOneCompanyName`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhonebookTopUnit {
    pub name: String,
    pub company_type: PhonebookCompanyType,
    pub company_type_code: String,
}

/// Sub-unit entry returned by `/ivrapi/WeChatTwoCompanyName`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhonebookSubUnit {
    pub name: String,
    pub parent_unit: Option<String>,
}

/// Directory contact entry returned by `/ivrapi/WeChatList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhonebookEntry {
    pub one_company_name: Option<String>,
    pub two_company_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub three_company_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub four_company_name: Option<String>,
    pub company_alias: Option<String>,
    pub phone1: Option<String>,
    pub phone2: Option<String>,
    pub location: Option<String>,
    pub address: Option<String>,
    pub handling_matters: Option<String>,
    pub company_type: Option<PhonebookCompanyType>,
}

/// Errors produced by [`PhonebookAdapter`] and its JSON parsers.
#[derive(Debug, Error)]
pub enum PhonebookAdapterError {
    #[error("invalid phonebook query parameter: {0}")]
    InvalidInput(&'static str),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to decode phonebook JSON response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("phonebook API returned error status {code}: {message}")]
    ApiError { code: String, message: String },
    #[error("failed to parse phonebook response: {0}")]
    Parse(String),
}

/// Read-only adapter for Tsinghua 93001 campus phonebook lookup.
#[derive(Clone)]
pub struct PhonebookAdapter {
    transport: CampusHttpTransport,
    base_url: String,
}

impl PhonebookAdapter {
    /// Creates an adapter targeting `http://kf.93001.tsinghua.edu.cn:9000`.
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self::with_base_url(transport, DEFAULT_PHONEBOOK_BASE_URL)
    }

    /// Creates an adapter targeting a custom base URL (useful for testing).
    pub fn with_base_url(transport: CampusHttpTransport, base_url: impl Into<String>) -> Self {
        Self {
            transport,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Lists all top-level campus units (`GET /ivrapi/WeChatOneCompanyName`).
    pub async fn list_top_units(&self) -> Result<Vec<PhonebookTopUnit>, PhonebookAdapterError> {
        let endpoint = format!("{}{}", self.base_url, PHONEBOOK_ONE_COMPANY_PATH);
        let body = self.transport.get_text(&endpoint).await?;
        parse_phonebook_top_units_json(&body)
    }

    /// Lists sub-units belonging to `one_company_name`
    /// (`GET /ivrapi/WeChatTwoCompanyName?oneCompanyName=<encoded>`).
    ///
    /// Note: The live 93001 WAF rejects top-level unit names containing `-`
    /// (e.g. `学生部-（学生处）`). When that happens, this method falls back to
    /// deriving distinct sub-units from [`Self::list_by_unit`].
    pub async fn list_sub_units(
        &self,
        one_company_name: &str,
    ) -> Result<Vec<PhonebookSubUnit>, PhonebookAdapterError> {
        let unit = one_company_name.trim();
        if unit.is_empty() {
            return Err(PhonebookAdapterError::InvalidInput(
                "one_company_name must not be empty",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, PHONEBOOK_TWO_COMPANY_PATH);
        let query = [("oneCompanyName", unit)];
        let body = self.transport.get_text_with_query(&endpoint, &query).await?;
        match parse_phonebook_sub_units_json(&body, Some(unit)) {
            Ok(subs) => Ok(subs),
            Err(PhonebookAdapterError::ApiError { ref code, .. })
                if code == "WAF_REJECTED" && waf_alias_prefix(unit).is_some() =>
            {
                let entries = self.list_by_unit_via_alias_fallback(unit, None, None).await?;
                let mut seen = std::collections::BTreeSet::new();
                let mut subs = Vec::new();
                for entry in entries {
                    if let Some(sub_name) = entry.two_company_name
                        && seen.insert(sub_name.clone())
                    {
                        subs.push(PhonebookSubUnit {
                            name: sub_name,
                            parent_unit: Some(unit.to_owned()),
                        });
                    }
                }
                Ok(subs)
            }
            Err(err) => Err(err),
        }
    }

    /// Searches phonebook entries by keyword alias
    /// (`GET /ivrapi/WeChatList?companyAlias=<q>` with optional `campusCard`).
    pub async fn search_by_alias(
        &self,
        query: &str,
        campus_card: Option<&str>,
    ) -> Result<Vec<PhonebookEntry>, PhonebookAdapterError> {
        let keyword = query.trim();
        if keyword.is_empty() {
            return Err(PhonebookAdapterError::InvalidInput(
                "company alias query must not be empty",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, PHONEBOOK_LIST_PATH);
        let mut params: Vec<(&str, &str)> = vec![("companyAlias", keyword)];
        if let Some(card) = campus_card.map(str::trim).filter(|c| !c.is_empty()) {
            params.push(("campusCard", card));
        }
        let body = self
            .transport
            .get_text_with_query(&endpoint, &params)
            .await?;
        parse_phonebook_entries_json(&body)
    }

    /// Lists phonebook entries for a top-level unit and optional sub-unit
    /// (`GET /ivrapi/WeChatList?oneCompanyName=<>&twoCompanyName=<>` with
    /// optional `campusCard`).
    ///
    /// Live 93001 requires `twoCompanyName` to always be present (as an empty
    /// string `""` when listing all sub-units under `one_company_name`); omitting
    /// `twoCompanyName` causes the upstream API to return `[]`.
    pub async fn list_by_unit(
        &self,
        one_company_name: &str,
        two_company_name: Option<&str>,
        campus_card: Option<&str>,
    ) -> Result<Vec<PhonebookEntry>, PhonebookAdapterError> {
        let one = one_company_name.trim();
        if one.is_empty() {
            return Err(PhonebookAdapterError::InvalidInput(
                "one_company_name must not be empty",
            ));
        }
        let two = two_company_name.map(str::trim).unwrap_or("");
        let endpoint = format!("{}{}", self.base_url, PHONEBOOK_LIST_PATH);
        let mut params: Vec<(&str, &str)> =
            vec![("oneCompanyName", one), ("twoCompanyName", two)];
        if let Some(card) = campus_card.map(str::trim).filter(|c| !c.is_empty()) {
            params.push(("campusCard", card));
        }
        let body = self
            .transport
            .get_text_with_query(&endpoint, &params)
            .await?;
        match parse_phonebook_entries_json(&body) {
            Ok(entries) if !entries.is_empty() => Ok(entries),
            Ok(entries) => {
                // Some top-level unit names returned by `WeChatOneCompanyName`
                // are aliases (e.g. `网络研究院` -> `网络科学与网络空间研究院`,
                // `法务办` -> `法治与法务办公室`) whose exact `oneCompanyName`
                // lookup returns `[]` while `WeChatSearch?companyAlias=<name>`
                // returns their real public entries.
                if two.is_empty() {
                    if let Ok(fallback) = self
                        .list_by_unit_via_empty_alias_fallback(one, campus_card)
                        .await
                    {
                        if !fallback.is_empty() {
                            return Ok(fallback);
                        }
                    }
                }
                Ok(entries)
            }
            Err(PhonebookAdapterError::ApiError { ref code, .. }) if code == "WAF_REJECTED" => {
                // Case A: `two` contains WAF-rejected characters (e.g. `物业-（总馆）`)
                // while `one` is clean — fetch all entries under `one` and filter by `two`.
                if !two.is_empty() && waf_alias_prefix(one).is_none() {
                    let mut parent_params: Vec<(&str, &str)> =
                        vec![("oneCompanyName", one), ("twoCompanyName", "")];
                    if let Some(card) = campus_card.map(str::trim).filter(|c| !c.is_empty()) {
                        parent_params.push(("campusCard", card));
                    }
                    if let Ok(parent_body) = self
                        .transport
                        .get_text_with_query(&endpoint, &parent_params)
                        .await
                    {
                        if let Ok(parent_entries) = parse_phonebook_entries_json(&parent_body) {
                            let filtered: Vec<PhonebookEntry> = parent_entries
                                .into_iter()
                                .filter(|e| e.two_company_name.as_deref() == Some(two))
                                .collect();
                            return Ok(filtered);
                        }
                    }
                }
                // Case B: `one` (or both) triggers WAF — fall back to alias search.
                if waf_alias_prefix(one).is_some()
                    || (!two.is_empty() && waf_alias_prefix(two).is_some())
                {
                    return self
                        .list_by_unit_via_alias_fallback(
                            one,
                            (!two.is_empty()).then_some(two),
                            campus_card,
                        )
                        .await;
                }
                Err(PhonebookAdapterError::ApiError {
                    code: "WAF_REJECTED".to_owned(),
                    message: "upstream rejected query parameter".to_owned(),
                })
            }
            Err(err) => Err(err),
        }
    }

    async fn list_by_unit_via_empty_alias_fallback(
        &self,
        one_company_name: &str,
        campus_card: Option<&str>,
    ) -> Result<Vec<PhonebookEntry>, PhonebookAdapterError> {
        let query = waf_alias_prefix(one_company_name).unwrap_or(one_company_name);
        let entries = self.search_by_alias(query, campus_card).await?;
        let matched: Vec<PhonebookEntry> = entries
            .iter()
            .filter(|e| {
                e.one_company_name
                    .as_deref()
                    .is_some_and(|n| n == one_company_name || n.contains(one_company_name))
                    || e.company_alias
                        .as_deref()
                        .is_some_and(|a| a.contains(one_company_name))
            })
            .cloned()
            .collect();
        if !matched.is_empty() {
            Ok(matched)
        } else {
            Ok(entries)
        }
    }

    async fn list_by_unit_via_alias_fallback(
        &self,
        one_company_name: &str,
        two_company_name: Option<&str>,
        campus_card: Option<&str>,
    ) -> Result<Vec<PhonebookEntry>, PhonebookAdapterError> {
        let prefix = waf_alias_prefix(one_company_name)
            .or_else(|| two_company_name.and_then(waf_alias_prefix))
            .unwrap_or(one_company_name);
        let entries = self.search_by_alias(prefix, campus_card).await?;
        Ok(entries
            .into_iter()
            .filter(|e| {
                e.one_company_name.as_deref() == Some(one_company_name)
                    || e.company_alias
                        .as_deref()
                        .is_some_and(|a| a.contains(one_company_name))
            })
            .filter(|e| match two_company_name {
                Some(two) => e.two_company_name.as_deref() == Some(two),
                None => true,
            })
            .collect())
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

fn extract_array<'a>(root: &'a Value) -> Result<&'a [Value], PhonebookAdapterError> {
    if let Some(arr) = root.as_array() {
        return Ok(arr.as_slice());
    }
    let Some(obj) = root.as_object() else {
        return Err(PhonebookAdapterError::Parse(
            "expected JSON array or envelope object".to_owned(),
        ));
    };

    if let Some(code_val) = obj.get("code").or_else(|| obj.get("status"))
        && let Some(code_str) = value_as_clean_string(code_val)
        && !matches!(code_str.as_str(), "0" | "200" | "1" | "success" | "ok")
    {
        let msg = pick_string(obj, &["msg", "message", "error"]).unwrap_or_default();
        return Err(PhonebookAdapterError::ApiError {
            code: code_str,
            message: msg,
        });
    }

    for key in ["data", "list", "rows", "result", "records"] {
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

    Err(PhonebookAdapterError::Parse(
        "could not locate list array in phonebook response".to_owned(),
    ))
}

fn waf_alias_prefix(unit: &str) -> Option<&str> {
    if !unit.contains('-') {
        return None;
    }
    unit.split('-')
        .next()
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty())
}

fn parse_phonebook_root(body: &str) -> Result<Value, PhonebookAdapterError> {
    let trimmed = body.trim();
    if trimmed.contains("非法字符") {
        return Err(PhonebookAdapterError::ApiError {
            code: "WAF_REJECTED".to_owned(),
            message: trimmed.to_owned(),
        });
    }
    Ok(serde_json::from_str(body)?)
}

/// Parses the JSON payload returned by `/ivrapi/WeChatOneCompanyName`.
pub fn parse_phonebook_top_units_json(
    body: &str,
) -> Result<Vec<PhonebookTopUnit>, PhonebookAdapterError> {
    let root = parse_phonebook_root(body)?;
    let items = extract_array(&root)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = pick_string(
            obj,
            &[
                "oneCompanyName",
                "one_company_name",
                "companyName",
                "company_name",
                "name",
            ],
        ) else {
            continue;
        };
        let code = pick_string(obj, &["company_type", "companyType", "type"])
            .unwrap_or_else(|| "".to_owned());
        let company_type = PhonebookCompanyType::from_code(&code);
        out.push(PhonebookTopUnit {
            name,
            company_type,
            company_type_code: code,
        });
    }
    Ok(out)
}

/// Parses the JSON payload returned by `/ivrapi/WeChatTwoCompanyName`.
pub fn parse_phonebook_sub_units_json(
    body: &str,
    parent_unit: Option<&str>,
) -> Result<Vec<PhonebookSubUnit>, PhonebookAdapterError> {
    let root = parse_phonebook_root(body)?;
    let items = extract_array(&root)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if let Some(raw_name) = value_as_clean_string(item) {
            out.push(PhonebookSubUnit {
                name: raw_name,
                parent_unit: parent_unit.map(|s| s.trim().to_owned()),
            });
            continue;
        }
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = pick_string(
            obj,
            &[
                "twoCompanyName",
                "two_company_name",
                "companyName",
                "company_name",
                "name",
            ],
        ) else {
            continue;
        };
        let parent = pick_string(obj, &["oneCompanyName", "one_company_name"])
            .or_else(|| parent_unit.map(|s| s.trim().to_owned()));
        out.push(PhonebookSubUnit {
            name,
            parent_unit: parent,
        });
    }
    Ok(out)
}

/// Parses the JSON payload returned by `/ivrapi/WeChatList`.
pub fn parse_phonebook_entries_json(
    body: &str,
) -> Result<Vec<PhonebookEntry>, PhonebookAdapterError> {
    let root = parse_phonebook_root(body)?;
    let items = extract_array(&root)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let one_company_name = pick_string(obj, &["oneCompanyName", "one_company_name"]);
        let two_company_name = pick_string(obj, &["twoCompanyName", "two_company_name"]);
        let three_company_name = pick_string(obj, &["threeCompanyName", "three_company_name"]);
        let four_company_name = pick_string(obj, &["fourCompanyName", "four_company_name"]);
        let company_alias = pick_string(obj, &["companyAlias", "company_alias", "alias"]);
        let phone1 = pick_string(obj, &["phone1", "phone_1", "tel1", "phone"]);
        let phone2 = pick_string(obj, &["phone2", "phone_2", "tel2"]);
        let location = pick_string(obj, &["location", "officeLocation", "office_location"]);
        let address = pick_string(obj, &["address", "officeAddress", "office_address"]);
        let handling_matters = pick_string(
            obj,
            &["handling_matters", "handlingMatters", "matters", "remark"],
        );
        let company_type = pick_string(obj, &["company_type", "companyType", "type"])
            .map(|c| PhonebookCompanyType::from_code(&c));

        if one_company_name.is_none()
            && two_company_name.is_none()
            && three_company_name.is_none()
            && company_alias.is_none()
            && phone1.is_none()
            && phone2.is_none()
        {
            continue;
        }

        out.push(PhonebookEntry {
            one_company_name,
            two_company_name,
            three_company_name,
            four_company_name,
            company_alias,
            phone1,
            phone2,
            location,
            address,
            handling_matters,
            company_type,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_top_units_with_company_types() {
        let fixture = r#"{
            "code": 200,
            "data": [
                {"oneCompanyName": "教务处", "company_type": "1"},
                {"oneCompanyName": "计算机科学与技术系", "company_type": "2"},
                {"oneCompanyName": "饮食服务中心", "company_type": "4"},
                {"one_company_name": "校史馆", "companyType": "9"}
            ]
        }"#;
        let units = parse_phonebook_top_units_json(fixture).expect("should parse top units");
        assert_eq!(units.len(), 4);
        assert_eq!(units[0].name, "教务处");
        assert_eq!(units[0].company_type, PhonebookCompanyType::Department);
        assert_eq!(units[0].company_type.label(), "部门");
        assert_eq!(units[1].company_type, PhonebookCompanyType::SchoolOrFaculty);
        assert_eq!(units[1].company_type.label(), "院系");
        assert_eq!(units[2].company_type, PhonebookCompanyType::LifeService);
        assert_eq!(units[2].company_type.label(), "生活服务");
        assert_eq!(
            units[3].company_type,
            PhonebookCompanyType::Other("9".to_owned())
        );
    }

    #[test]
    fn parses_sub_units_from_array_and_strings() {
        let obj_fixture = r#"[
            {"twoCompanyName": "注册中心", "oneCompanyName": "教务处"},
            {"two_company_name": "学籍管理办公室"}
        ]"#;
        let sub_units = parse_phonebook_sub_units_json(obj_fixture, Some("教务处"))
            .expect("should parse object sub-units");
        assert_eq!(sub_units.len(), 2);
        assert_eq!(sub_units[0].name, "注册中心");
        assert_eq!(sub_units[0].parent_unit.as_deref(), Some("教务处"));
        assert_eq!(sub_units[1].name, "学籍管理办公室");
        assert_eq!(sub_units[1].parent_unit.as_deref(), Some("教务处"));

        let str_fixture = r#"{"code": 0, "data": ["总值班室", "网络报修"]}"#;
        let str_sub_units = parse_phonebook_sub_units_json(str_fixture, Some("信息化技术中心"))
            .expect("should parse string sub-units");
        assert_eq!(str_sub_units.len(), 2);
        assert_eq!(str_sub_units[0].name, "总值班室");
        assert_eq!(
            str_sub_units[1].parent_unit.as_deref(),
            Some("信息化技术中心")
        );
    }

    #[test]
    fn parses_phonebook_entries_full_fields() {
        let fixture = r#"{
            "code": 200,
            "data": [
                {
                    "oneCompanyName": "教务处",
                    "twoCompanyName": "注册中心",
                    "companyAlias": "本科生注册",
                    "phone1": "62782028",
                    "phone2": "62782029",
                    "location": "李兆基科技大楼B座",
                    "address": "B105",
                    "handling_matters": "学生证补办、成绩单打印、在学证明",
                    "company_type": "1"
                },
                {
                    "one_company_name": "校医院",
                    "two_company_name": "急诊科",
                    "phone1": 62782185,
                    "phone2": "",
                    "location": "清华大学医院一层",
                    "address": "校医院南门东侧",
                    "handlingMatters": "24小时急诊",
                    "companyType": 4
                }
            ]
        }"#;
        let entries = parse_phonebook_entries_json(fixture).expect("should parse entries");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].one_company_name.as_deref(), Some("教务处"));
        assert_eq!(entries[0].two_company_name.as_deref(), Some("注册中心"));
        assert_eq!(entries[0].company_alias.as_deref(), Some("本科生注册"));
        assert_eq!(entries[0].phone1.as_deref(), Some("62782028"));
        assert_eq!(entries[0].phone2.as_deref(), Some("62782029"));
        assert_eq!(entries[0].location.as_deref(), Some("李兆基科技大楼B座"));
        assert_eq!(entries[0].address.as_deref(), Some("B105"));
        assert_eq!(
            entries[0].handling_matters.as_deref(),
            Some("学生证补办、成绩单打印、在学证明")
        );
        assert_eq!(
            entries[0].company_type,
            Some(PhonebookCompanyType::Department)
        );

        assert_eq!(entries[1].phone1.as_deref(), Some("62782185"));
        assert_eq!(entries[1].phone2, None);
        assert_eq!(
            entries[1].company_type,
            Some(PhonebookCompanyType::LifeService)
        );
    }

    #[test]
    fn rejects_upstream_error_code() {
        let fixture = r#"{"code": 500, "msg": "internal server error"}"#;
        let err = parse_phonebook_entries_json(fixture).expect_err("should fail on code 500");
        assert!(matches!(err, PhonebookAdapterError::ApiError { .. }));
    }

    #[test]
    fn phonebook_company_type_other_serializes_as_plain_string() {
        let other = PhonebookCompanyType::Other("5".to_owned());
        let serialized = serde_json::to_string(&other).expect("serialize Other");
        assert_eq!(serialized, r#""5""#);
        let roundtrip: PhonebookCompanyType =
            serde_json::from_str(&serialized).expect("deserialize plain string");
        assert_eq!(roundtrip, other);

        let legacy: PhonebookCompanyType =
            serde_json::from_str(r#"{"other":"5"}"#).expect("deserialize legacy tagged");
        assert_eq!(legacy, other);

        assert_eq!(
            serde_json::to_string(&PhonebookCompanyType::Department).unwrap(),
            r#""department""#
        );
        assert_eq!(
            serde_json::to_string(&PhonebookCompanyType::SchoolOrFaculty).unwrap(),
            r#""school_or_faculty""#
        );
        assert_eq!(
            serde_json::to_string(&PhonebookCompanyType::LifeService).unwrap(),
            r#""life_service""#
        );
    }

    #[test]
    fn detects_waf_rejection_and_parses_three_four_company_names() {
        let waf_err = parse_phonebook_entries_json("您发送请求中的参数中含有非法字符\n")
            .expect_err("should detect WAF rejection");
        assert!(matches!(
            waf_err,
            PhonebookAdapterError::ApiError { ref code, .. } if code == "WAF_REJECTED"
        ));
        assert_eq!(waf_alias_prefix("学生部-（学生处）"), Some("学生部"));
        assert_eq!(waf_alias_prefix("教务处"), None);

        let nested = r#"[{
            "one_company_name": "教务处",
            "two_company_name": "招生办公室",
            "three_company_name": "港澳台学生招生 、咨询",
            "four_company_name": "接待室",
            "phone1": "62799279",
            "company_type": "1"
        }]"#;
        let entries = parse_phonebook_entries_json(nested).expect("parse nested");
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].three_company_name.as_deref(),
            Some("港澳台学生招生 、咨询")
        );
        assert_eq!(entries[0].four_company_name.as_deref(), Some("接待室"));
    }
}
