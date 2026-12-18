//! Read-only Tsinghua University Library Electronic Resources Navigation
//! (图书馆电子资源导航) adapter.
//!
//! Targets the unauthenticated JSON POST APIs at
//! `https://ecollection.lib.tsinghua.edu.cn`:
//! - **Journals**:
//!   - `POST /journalguide/journal/listJournal`
//!   - `POST /journalguide/subjects/list`
//!   - `POST /journalguide/topbar/list`
//! - **Databases**:
//!   - `POST /databaseguide/guide/selectDatabaseByLetter`
//!   - `POST /databaseguide/guide/viewDatabaseDesc`
//!   - `POST /databaseguide/guide/databasetype/list`
//!   - `POST /databaseguide/guide/subjects/list`
//!   - `POST /databaseguide/guide/tools/list`
//!   - `POST /databaseguide/guide/counter/getCountByMmsid`

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for Tsinghua Library Electronic Resources Navigation.
pub const DEFAULT_ECOLLECTION_BASE_URL: &str = "https://ecollection.lib.tsinghua.edu.cn";

/// Journal listing / search endpoint.
pub const ECOLLECTION_JOURNAL_LIST_PATH: &str = "/journalguide/journal/listJournal";

/// Journal subject taxonomy endpoint.
pub const ECOLLECTION_JOURNAL_SUBJECTS_PATH: &str = "/journalguide/subjects/list";

/// Journal topbar navigation items endpoint.
pub const ECOLLECTION_JOURNAL_TOPBAR_PATH: &str = "/journalguide/topbar/list";

/// Database listing / search by initial letter or filters endpoint.
pub const ECOLLECTION_DB_SELECT_BY_LETTER_PATH: &str = "/databaseguide/guide/selectDatabaseByLetter";

/// Database detail description endpoint.
pub const ECOLLECTION_DB_VIEW_DESC_PATH: &str = "/databaseguide/guide/viewDatabaseDesc";

/// Database resource types endpoint.
pub const ECOLLECTION_DB_TYPES_PATH: &str = "/databaseguide/guide/databasetype/list";

/// Database subject taxonomy endpoint.
pub const ECOLLECTION_DB_SUBJECTS_PATH: &str = "/databaseguide/guide/subjects/list";

/// Database helper tools endpoint.
pub const ECOLLECTION_DB_TOOLS_PATH: &str = "/databaseguide/guide/tools/list";

/// Database usage counter endpoint.
pub const ECOLLECTION_DB_COUNTER_PATH: &str = "/databaseguide/guide/counter/getCountByMmsid";

/// Query filter for `POST /journalguide/journal/listJournal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionJournalQuery {
    pub keyword: Option<String>,
    pub subject_id: Option<String>,
    pub letter: Option<String>,
    pub page_num: u32,
    pub page_size: u32,
}

impl Default for EcollectionJournalQuery {
    fn default() -> Self {
        Self {
            keyword: None,
            subject_id: None,
            letter: None,
            page_num: 1,
            page_size: 20,
        }
    }
}

/// One electronic journal record returned by `/journalguide/journal/listJournal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionJournalItem {
    pub id: String,
    pub title: String,
    pub issn: Option<String>,
    pub eissn: Option<String>,
    pub publisher: Option<String>,
    pub subject: Option<String>,
    pub language: Option<String>,
    pub url: Option<String>,
    pub coverage: Option<String>,
    pub open_access: Option<bool>,
}

/// Paginated list of electronic journals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionJournalPage {
    pub page_num: u32,
    pub page_size: u32,
    pub total: u64,
    pub items: Vec<EcollectionJournalItem>,
}

/// Subject taxonomy item shared by journal and database guides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionSubject {
    pub id: String,
    pub name: String,
    pub name_en: Option<String>,
    pub parent_id: Option<String>,
    pub count: Option<u64>,
}

/// Topbar navigation link returned by `/journalguide/topbar/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionTopbarItem {
    pub id: String,
    pub title: String,
    pub url: Option<String>,
    pub sort_order: Option<i64>,
}

/// Query filter for `POST /databaseguide/guide/selectDatabaseByLetter`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionDatabaseQuery {
    pub letter: Option<String>,
    pub keyword: Option<String>,
    pub subject_id: Option<String>,
    pub database_type_id: Option<String>,
    pub page_num: u32,
    pub page_size: u32,
}

impl Default for EcollectionDatabaseQuery {
    fn default() -> Self {
        Self {
            letter: None,
            keyword: None,
            subject_id: None,
            database_type_id: None,
            page_num: 1,
            page_size: 20,
        }
    }
}

/// Summary of one database returned by `/databaseguide/guide/selectDatabaseByLetter`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionDatabaseSummary {
    pub mmsid: String,
    pub id: Option<String>,
    pub title: String,
    pub title_en: Option<String>,
    pub database_type: Option<String>,
    pub subject: Option<String>,
    pub language: Option<String>,
    pub access_url: Option<String>,
    pub brief: Option<String>,
    pub letter: Option<String>,
}

/// Paginated list of library electronic databases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionDatabasePage {
    pub page_num: u32,
    pub page_size: u32,
    pub total: u64,
    pub items: Vec<EcollectionDatabaseSummary>,
}

/// Detailed description returned by `/databaseguide/guide/viewDatabaseDesc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionDatabaseDetail {
    pub mmsid: String,
    pub title: String,
    pub title_en: Option<String>,
    pub description: Option<String>,
    pub access_url: Option<String>,
    pub off_campus_url: Option<String>,
    pub database_type: Option<String>,
    pub subjects: Vec<String>,
    pub coverage: Option<String>,
    pub language: Option<String>,
    pub provider: Option<String>,
    pub usage_guide: Option<String>,
}

/// Database type category returned by `/databaseguide/guide/databasetype/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionDatabaseType {
    pub id: String,
    pub name: String,
    pub name_en: Option<String>,
    pub count: Option<u64>,
}

/// Helper tool link returned by `/databaseguide/guide/tools/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionToolItem {
    pub id: String,
    pub name: String,
    pub url: Option<String>,
    pub description: Option<String>,
}

/// Usage counter returned by `/databaseguide/guide/counter/getCountByMmsid`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EcollectionDatabaseCount {
    pub mmsid: String,
    pub view_count: u64,
    pub click_count: Option<u64>,
}

/// Errors produced by [`EcollectionAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum EcollectionAdapterError {
    #[error("invalid ecollection query parameter: {0}")]
    InvalidInput(&'static str),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to decode ecollection JSON response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("ecollection API returned error status {code}: {message}")]
    ApiError { code: String, message: String },
    #[error("failed to parse ecollection response: {0}")]
    Parse(String),
}

/// Read-only adapter for Tsinghua Library Electronic Resources Navigation.
#[derive(Clone)]
pub struct EcollectionAdapter {
    transport: CampusHttpTransport,
    base_url: String,
}

impl EcollectionAdapter {
    /// Creates an adapter targeting `https://ecollection.lib.tsinghua.edu.cn`.
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self::with_base_url(transport, DEFAULT_ECOLLECTION_BASE_URL)
    }

    /// Creates an adapter targeting a custom base URL (useful for testing).
    pub fn with_base_url(transport: CampusHttpTransport, base_url: impl Into<String>) -> Self {
        Self {
            transport,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Searches or lists electronic journals (`POST /journalguide/journal/listJournal`).
    pub async fn list_journals(
        &self,
        query: &EcollectionJournalQuery,
    ) -> Result<EcollectionJournalPage, EcollectionAdapterError> {
        if query.page_num == 0 || query.page_size == 0 {
            return Err(EcollectionAdapterError::InvalidInput(
                "page_num and page_size must be at least 1",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_JOURNAL_LIST_PATH);
        let mut payload = Map::new();
        payload.insert("pageNum".to_owned(), json!(query.page_num));
        payload.insert("pageSize".to_owned(), json!(query.page_size));
        if let Some(kw) = query.keyword.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            payload.insert("keyword".to_owned(), json!(kw));
            payload.insert("title".to_owned(), json!(kw));
        }
        if let Some(sub) = query.subject_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            payload.insert("subjectId".to_owned(), json!(sub));
        }
        if let Some(letter) = query.letter.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            payload.insert("letter".to_owned(), json!(letter));
        }
        let req = self
            .transport
            .client()
            .post(&endpoint)
            .timeout(std::time::Duration::from_secs(60))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, "application/json")
            .json(&Value::Object(payload));
        let resp = self.transport.send(req).await.map_err(crate::transport::TransportError::Request)?;
        let body = resp.text().await.map_err(crate::transport::TransportError::Request)?;
        parse_journal_page_json(&body, query.page_num, query.page_size)
    }

    /// Lists journal subject categories (`POST /journalguide/subjects/list`).
    pub async fn list_journal_subjects(
        &self,
    ) -> Result<Vec<EcollectionSubject>, EcollectionAdapterError> {
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_JOURNAL_SUBJECTS_PATH);
        let body = self.transport.post_json(&endpoint, &json!({})).await?;
        parse_subjects_json(&body)
    }

    /// Lists journal guide topbar items (`POST /journalguide/topbar/list`).
    pub async fn list_journal_topbar(
        &self,
    ) -> Result<Vec<EcollectionTopbarItem>, EcollectionAdapterError> {
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_JOURNAL_TOPBAR_PATH);
        let body = self.transport.post_json(&endpoint, &json!({})).await?;
        parse_topbar_json(&body)
    }

    /// Lists or searches databases by letter/filter
    /// (`POST /databaseguide/guide/selectDatabaseByLetter`).
    pub async fn select_databases_by_letter(
        &self,
        query: &EcollectionDatabaseQuery,
    ) -> Result<EcollectionDatabasePage, EcollectionAdapterError> {
        if query.page_num == 0 || query.page_size == 0 {
            return Err(EcollectionAdapterError::InvalidInput(
                "page_num and page_size must be at least 1",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_DB_SELECT_BY_LETTER_PATH);
        let mut form: Vec<(String, String)> = vec![
            ("pageNum".to_owned(), query.page_num.to_string()),
            ("pageSize".to_owned(), query.page_size.to_string()),
        ];
        if let Some(letter) = query.letter.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            form.push(("letter".to_owned(), letter.to_owned()));
        }
        if let Some(kw) = query.keyword.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            form.push(("keyword".to_owned(), kw.to_owned()));
        }
        if let Some(sub) = query.subject_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            form.push(("subjectId".to_owned(), sub.to_owned()));
        }
        if let Some(dt) = query
            .database_type_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            form.push(("databaseTypeId".to_owned(), dt.to_owned()));
        }
        let req = self
            .transport
            .client()
            .post(&endpoint)
            .header(reqwest::header::ACCEPT, "application/json")
            .form(&form);
        let resp = self
            .transport
            .send(req)
            .await
            .map_err(crate::transport::TransportError::Request)?;
        let body = resp
            .text()
            .await
            .map_err(crate::transport::TransportError::Request)?;
        parse_database_page_json(&body, query.page_num, query.page_size)
    }

    /// Fetches detailed database description (`POST /databaseguide/guide/viewDatabaseDesc`).
    pub async fn view_database_desc(
        &self,
        mmsid: &str,
    ) -> Result<EcollectionDatabaseDetail, EcollectionAdapterError> {
        let id = mmsid.trim();
        if id.is_empty() {
            return Err(EcollectionAdapterError::InvalidInput(
                "mmsid must not be empty",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_DB_VIEW_DESC_PATH);
        let req = self
            .transport
            .client()
            .post(&endpoint)
            .header(reqwest::header::ACCEPT, "application/json")
            .form(&[("mmsid", id)]);
        let resp = self
            .transport
            .send(req)
            .await
            .map_err(crate::transport::TransportError::Request)?;
        let body = resp
            .text()
            .await
            .map_err(crate::transport::TransportError::Request)?;
        parse_database_detail_json(&body, id)
    }

    /// Lists database types (`POST /databaseguide/guide/databasetype/list`).
    pub async fn list_database_types(
        &self,
    ) -> Result<Vec<EcollectionDatabaseType>, EcollectionAdapterError> {
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_DB_TYPES_PATH);
        let body = self.transport.post_json(&endpoint, &json!({})).await?;
        parse_database_types_json(&body)
    }

    /// Lists database subject categories (`POST /databaseguide/guide/subjects/list`).
    pub async fn list_database_subjects(
        &self,
    ) -> Result<Vec<EcollectionSubject>, EcollectionAdapterError> {
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_DB_SUBJECTS_PATH);
        let body = self.transport.post_json(&endpoint, &json!({})).await?;
        parse_subjects_json(&body)
    }

    /// Lists database guide helper tools (`POST /databaseguide/guide/tools/list`).
    pub async fn list_database_tools(
        &self,
    ) -> Result<Vec<EcollectionToolItem>, EcollectionAdapterError> {
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_DB_TOOLS_PATH);
        let body = self.transport.post_json(&endpoint, &json!({})).await?;
        parse_database_tools_json(&body)
    }

    /// Fetches access/view counts for a database (`POST /databaseguide/guide/counter/getCountByMmsid`).
    pub async fn get_database_count(
        &self,
        mmsid: &str,
    ) -> Result<EcollectionDatabaseCount, EcollectionAdapterError> {
        let id = mmsid.trim();
        if id.is_empty() {
            return Err(EcollectionAdapterError::InvalidInput(
                "mmsid must not be empty",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, ECOLLECTION_DB_COUNTER_PATH);
        let req = self
            .transport
            .client()
            .post(&endpoint)
            .header(reqwest::header::ACCEPT, "application/json")
            .form(&[("mmsid", id)]);
        let resp = self
            .transport
            .send(req)
            .await
            .map_err(crate::transport::TransportError::Request)?;
        let body = resp
            .text()
            .await
            .map_err(crate::transport::TransportError::Request)?;
        parse_database_count_json(&body, id)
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

fn value_as_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn value_as_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn value_as_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|v| v != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "y" | "oa" => Some(true),
            "false" | "0" | "no" | "n" => Some(false),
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

fn pick_u64(obj: &Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(v) = obj.get(*key).and_then(value_as_u64) {
            return Some(v);
        }
    }
    None
}

fn check_envelope_error(root: &Value) -> Result<(), EcollectionAdapterError> {
    if let Some(obj) = root.as_object()
        && let Some(code_val) = obj.get("code").or_else(|| obj.get("status"))
        && let Some(code_str) = value_as_clean_string(code_val)
        && !matches!(code_str.as_str(), "0" | "200" | "1" | "success" | "ok")
    {
        let msg = pick_string(obj, &["msg", "message", "error"]).unwrap_or_default();
        return Err(EcollectionAdapterError::ApiError {
            code: code_str,
            message: msg,
        });
    }
    Ok(())
}

fn extract_paged_array<'a>(
    root: &'a Value,
) -> Result<(&'a [Value], Option<u64>), EcollectionAdapterError> {
    check_envelope_error(root)?;
    if let Some(arr) = root.as_array() {
        return Ok((arr.as_slice(), Some(arr.len() as u64)));
    }
    let Some(obj) = root.as_object() else {
        return Err(EcollectionAdapterError::Parse(
            "expected JSON array or envelope object".to_owned(),
        ));
    };
    let top_total = pick_u64(obj, &["total", "totalCount", "count", "recordsTotal"]);

    for key in ["rows", "list", "records", "data", "result"] {
        if let Some(val) = obj.get(key) {
            if let Some(arr) = val.as_array() {
                return Ok((arr.as_slice(), top_total.or(Some(arr.len() as u64))));
            }
            if let Some(nested) = val.as_object() {
                let nested_total = pick_u64(nested, &["total", "totalCount", "count"]).or(top_total);
                for inner in ["rows", "list", "records", "items", "data"] {
                    if let Some(arr) = nested.get(inner).and_then(Value::as_array) {
                        return Ok((arr.as_slice(), nested_total.or(Some(arr.len() as u64))));
                    }
                }
            }
        }
    }

    Err(EcollectionAdapterError::Parse(
        "could not locate list array in ecollection response".to_owned(),
    ))
}

/// Parses a journal page JSON response from `/journalguide/journal/listJournal`.
pub fn parse_journal_page_json(
    body: &str,
    page_num: u32,
    page_size: u32,
) -> Result<EcollectionJournalPage, EcollectionAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, total_opt) = extract_paged_array(&root)?;
    let mut items = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(title) = pick_string(
            obj,
            &["azTitleDisp", "azTitle", "title", "journalTitle", "name", "jname"],
        ) else {
            continue;
        };
        let id = pick_string(
            obj,
            &["azId", "azMmsId", "id", "journalId", "mmsid", "mmsId"],
        )
        .unwrap_or_default();
        items.push(EcollectionJournalItem {
            id,
            title,
            issn: pick_string(obj, &["azIssn", "issn", "ISSN", "pissn"]),
            eissn: pick_string(obj, &["azIssn2", "eissn", "EISSN", "eIssn"]),
            publisher: pick_string(obj, &["publisher", "press"]),
            subject: pick_string(
                obj,
                &["subjectcategray", "subjectfirstlevel", "subject", "subjectName", "subjects"],
            ),
            language: pick_string(obj, &["language", "lang"]),
            url: pick_string(obj, &["url", "accessUrl", "link", "journalUrl"]),
            coverage: pick_string(obj, &["coverage", "fullTextCoverage", "years"]),
            open_access: obj
                .get("azIsFree")
                .or_else(|| obj.get("openAccess"))
                .or_else(|| obj.get("isOa"))
                .or_else(|| obj.get("oa"))
                .and_then(value_as_bool),
        });
    }
    let total = total_opt.unwrap_or(items.len() as u64);
    Ok(EcollectionJournalPage {
        page_num,
        page_size,
        total,
        items,
    })
}

/// Parses a subjects list JSON response from `/journalguide/subjects/list` or
/// `/databaseguide/guide/subjects/list`.
pub fn parse_subjects_json(body: &str) -> Result<Vec<EcollectionSubject>, EcollectionAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_paged_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = pick_string(
            obj,
            &["name", "subjectName", "zhName", "cnName", "label", "title"],
        ) else {
            continue;
        };
        let id = pick_string(obj, &["id", "subjectId", "code"]).unwrap_or_default();
        out.push(EcollectionSubject {
            id,
            name,
            name_en: pick_string(
                obj,
                &["ename", "nameEn", "enName", "englishName", "subjectEnName"],
            ),
            parent_id: pick_string(obj, &["parentid", "parentId", "parent_id", "pid"]),
            count: pick_u64(obj, &["count", "num", "total", "journalCount", "dbCount"]),
        });
    }
    Ok(out)
}

/// Parses a topbar navigation list JSON response from `/journalguide/topbar/list`.
pub fn parse_topbar_json(body: &str) -> Result<Vec<EcollectionTopbarItem>, EcollectionAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_paged_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(title) = pick_string(obj, &["title", "name", "label", "menuName"]) else {
            continue;
        };
        let id = pick_string(obj, &["id", "topbarId", "code"]).unwrap_or_default();
        let sort_order = obj
            .get("sort")
            .or_else(|| obj.get("sortOrder"))
            .or_else(|| obj.get("orderNum"))
            .and_then(value_as_i64);
        out.push(EcollectionTopbarItem {
            id,
            title,
            url: pick_string(obj, &["url", "link", "href"]),
            sort_order,
        });
    }
    Ok(out)
}

/// Parses a database page JSON response from `/databaseguide/guide/selectDatabaseByLetter`.
pub fn parse_database_page_json(
    body: &str,
    page_num: u32,
    page_size: u32,
) -> Result<EcollectionDatabasePage, EcollectionAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, total_opt) = extract_paged_array(&root)?;
    let mut items = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(title) = pick_string(
            obj,
            &[
                "title",
                "databaseName",
                "databasename",
                "dbName",
                "name",
                "zhTitle",
                "cname",
            ],
        ) else {
            continue;
        };
        let mmsid = pick_string(obj, &["mmsid", "mmsId", "id", "dbId"]).unwrap_or_default();
        items.push(EcollectionDatabaseSummary {
            mmsid,
            id: pick_string(obj, &["id", "dbId"]),
            title,
            title_en: pick_string(obj, &["titleEn", "enTitle", "ename", "englishName"]),
            database_type: pick_string(obj, &["databaseType", "dbType", "typeName", "resourceType"]),
            subject: pick_string(obj, &["subject", "subjectName", "subjects"]),
            language: pick_string(obj, &["language", "lang"]),
            access_url: pick_string(obj, &["accessUrl", "url", "link", "dbUrl"]),
            brief: pick_string(obj, &["brief", "summary", "abstract", "shortDesc"]),
            letter: pick_string(obj, &["letter", "initial", "firstLetter"]),
        });
    }
    let total = total_opt.unwrap_or(items.len() as u64);
    Ok(EcollectionDatabasePage {
        page_num,
        page_size,
        total,
        items,
    })
}

/// Parses a database detail JSON response from `/databaseguide/guide/viewDatabaseDesc`.
pub fn parse_database_detail_json(
    body: &str,
    requested_mmsid: &str,
) -> Result<EcollectionDatabaseDetail, EcollectionAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    check_envelope_error(&root)?;
    let obj = root
        .as_object()
        .and_then(|top| {
            top.get("data")
                .or_else(|| top.get("result"))
                .and_then(Value::as_object)
                .or(Some(top))
        })
        .ok_or_else(|| {
            EcollectionAdapterError::Parse("expected JSON object for database detail".to_owned())
        })?;

    let title = pick_string(
        obj,
        &[
            "title",
            "databaseName",
            "databasename",
            "dbName",
            "name",
            "zhTitle",
            "cname",
        ],
    )
    .ok_or_else(|| {
        EcollectionAdapterError::Parse("missing database title in detail response".to_owned())
    })?;

    let mmsid = pick_string(obj, &["mmsid", "mmsId", "id"])
        .unwrap_or_else(|| requested_mmsid.trim().to_owned());

    let subjects = match obj.get("subjects").or_else(|| obj.get("subjectList")) {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| {
                value_as_clean_string(v).or_else(|| {
                    v.as_object()
                        .and_then(|m| pick_string(m, &["name", "subjectName", "label"]))
                })
            })
            .collect(),
        Some(Value::String(s)) => s
            .split([';', '；', ',', '，'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        _ => Vec::new(),
    };

    Ok(EcollectionDatabaseDetail {
        mmsid,
        title,
        title_en: pick_string(
            obj,
            &["titleEn", "enTitle", "ename", "englishName", "databasealias"],
        ),
        description: pick_string(
            obj,
            &[
                "description",
                "desc",
                "databaseDesc",
                "introduction",
                "intro",
                "content",
            ],
        ),
        access_url: pick_string(obj, &["accessUrl", "accessurl", "url", "link", "dbUrl"]).or_else(
            || {
                obj.get("databaseurl")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.iter().find_map(value_as_clean_string))
            },
        ),
        off_campus_url: pick_string(
            obj,
            &["offCampusUrl", "offcampus", "remoteUrl", "vpnUrl"],
        ),
        database_type: pick_string(obj, &["databaseType", "dbType", "typeName"]),
        subjects,
        coverage: pick_string(obj, &["coverage", "timeRange", "years"]),
        language: pick_string(obj, &["language", "lang"]),
        provider: pick_string(obj, &["provider", "publisher", "vendor"]),
        usage_guide: pick_string(
            obj,
            &[
                "usageGuide",
                "guide",
                "helpUrl",
                "specialNotice",
                "orders",
                "remark",
            ],
        ),
    })
}

/// Parses database types JSON response from `/databaseguide/guide/databasetype/list`.
pub fn parse_database_types_json(
    body: &str,
) -> Result<Vec<EcollectionDatabaseType>, EcollectionAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_paged_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) =
            pick_string(obj, &["name", "typename", "typevalue", "typeName", "zhName", "label"])
        else {
            continue;
        };
        let id = pick_string(obj, &["id", "typeId", "code"]).unwrap_or_default();
        out.push(EcollectionDatabaseType {
            id,
            name,
            name_en: pick_string(obj, &["nameEn", "etypename", "enName", "englishName"]),
            count: pick_u64(obj, &["count", "num", "total"]),
        });
    }
    Ok(out)
}

/// Parses database tools JSON response from `/databaseguide/guide/tools/list`.
pub fn parse_database_tools_json(
    body: &str,
) -> Result<Vec<EcollectionToolItem>, EcollectionAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_paged_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = pick_string(obj, &["name", "toolName", "title", "label"]) else {
            continue;
        };
        let id = pick_string(obj, &["id", "toolId", "code"]).unwrap_or_default();
        out.push(EcollectionToolItem {
            id,
            name,
            url: pick_string(obj, &["url", "link", "toolUrl", "href"]),
            description: pick_string(obj, &["description", "desc", "intro", "remark"]),
        });
    }
    Ok(out)
}

/// Parses database counter JSON response from `/databaseguide/guide/counter/getCountByMmsid`.
pub fn parse_database_count_json(
    body: &str,
    requested_mmsid: &str,
) -> Result<EcollectionDatabaseCount, EcollectionAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    check_envelope_error(&root)?;

    if let Some(count) = value_as_u64(&root) {
        return Ok(EcollectionDatabaseCount {
            mmsid: requested_mmsid.trim().to_owned(),
            view_count: count,
            click_count: None,
        });
    }

    let Some(obj) = root.as_object() else {
        return Err(EcollectionAdapterError::Parse(
            "expected number or JSON object for database count".to_owned(),
        ));
    };

    if let Some(data_val) = obj.get("data") {
        if let Some(count) = value_as_u64(data_val) {
            return Ok(EcollectionDatabaseCount {
                mmsid: requested_mmsid.trim().to_owned(),
                view_count: count,
                click_count: None,
            });
        }
        if let Some(inner) = data_val.as_object() {
            let mmsid = pick_string(inner, &["mmsid", "mmsId"])
                .unwrap_or_else(|| requested_mmsid.trim().to_owned());
            let view_count = pick_u64(inner, &["viewCount", "count", "views", "num", "total"])
                .ok_or_else(|| {
                    EcollectionAdapterError::Parse("missing view count in data object".to_owned())
                })?;
            let click_count = pick_u64(inner, &["clickCount", "clicks"]);
            return Ok(EcollectionDatabaseCount {
                mmsid,
                view_count,
                click_count,
            });
        }
    }

    let mmsid = pick_string(obj, &["mmsid", "mmsId"])
        .unwrap_or_else(|| requested_mmsid.trim().to_owned());
    let view_count = pick_u64(obj, &["viewCount", "count", "views", "num", "total"])
        .ok_or_else(|| EcollectionAdapterError::Parse("missing view count".to_owned()))?;
    let click_count = pick_u64(obj, &["clickCount", "clicks"]);

    Ok(EcollectionDatabaseCount {
        mmsid,
        view_count,
        click_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_journal_page_fixture() {
        let fixture = r#"{
            "code": 200,
            "data": {
                "total": 42,
                "list": [
                    {
                        "id": "J1001",
                        "title": "Nature",
                        "issn": "0028-0836",
                        "eissn": "1476-4687",
                        "publisher": "Springer Nature",
                        "subject": "Multidisciplinary Sciences",
                        "language": "English",
                        "url": "https://www.nature.com",
                        "coverage": "1869-present",
                        "openAccess": false
                    }
                ]
            }
        }"#;
        let page = parse_journal_page_json(fixture, 1, 20).expect("should parse journal page");
        assert_eq!(page.total, 42);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Nature");
        assert_eq!(page.items[0].issn.as_deref(), Some("0028-0836"));
        assert_eq!(page.items[0].open_access, Some(false));
    }

    #[test]
    fn parses_subjects_and_topbar_fixtures() {
        let subjects_fixture = r#"{
            "code": 200,
            "data": [
                {"id": "10", "name": "计算机科学", "nameEn": "Computer Science", "count": 328},
                {"id": "11", "name": "物理学", "nameEn": "Physics", "parentId": "1", "count": 215}
            ]
        }"#;
        let subjects = parse_subjects_json(subjects_fixture).expect("should parse subjects");
        assert_eq!(subjects.len(), 2);
        assert_eq!(subjects[0].name, "计算机科学");
        assert_eq!(subjects[0].count, Some(328));
        assert_eq!(subjects[1].parent_id.as_deref(), Some("1"));

        let topbar_fixture = r#"{
            "code": 200,
            "data": [
                {"id": "1", "title": "电子期刊导航", "url": "/journalguide", "sortOrder": 1},
                {"id": "2", "title": "数据库导航", "url": "/databaseguide", "sortOrder": 2}
            ]
        }"#;
        let topbar = parse_topbar_json(topbar_fixture).expect("should parse topbar");
        assert_eq!(topbar.len(), 2);
        assert_eq!(topbar[0].title, "电子期刊导航");
        assert_eq!(topbar[1].sort_order, Some(2));
    }

    #[test]
    fn parses_database_page_and_detail_fixtures() {
        let list_fixture = r#"{
            "code": 200,
            "total": 120,
            "rows": [
                {
                    "mmsid": "991000123456",
                    "id": "DB01",
                    "databaseName": "IEEE Xplore",
                    "enTitle": "IEEE Xplore Digital Library",
                    "databaseType": "全文数据库",
                    "subjectName": "电子工程;计算机科学",
                    "language": "英文",
                    "accessUrl": "https://ieeexplore.ieee.org",
                    "brief": "IEEE/IET 电子全文数据库",
                    "letter": "I"
                }
            ]
        }"#;
        let page = parse_database_page_json(list_fixture, 1, 20).expect("should parse db page");
        assert_eq!(page.total, 120);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].mmsid, "991000123456");
        assert_eq!(page.items[0].letter.as_deref(), Some("I"));

        let detail_fixture = r#"{
            "code": 200,
            "data": {
                "mmsid": "991000123456",
                "title": "IEEE Xplore",
                "titleEn": "IEEE Xplore Digital Library",
                "description": "收录电气电子、计算机与通信领域期刊、会议录及标准。",
                "accessUrl": "https://ieeexplore.ieee.org",
                "offCampusUrl": "https://webvpn.tsinghua.edu.cn/...",
                "databaseType": "全文数据库",
                "subjects": ["电子工程", "计算机科学"],
                "coverage": "1988-present",
                "language": "英文",
                "provider": "IEEE",
                "usageGuide": "校园网IP直接访问"
            }
        }"#;
        let detail = parse_database_detail_json(detail_fixture, "991000123456")
            .expect("should parse db detail");
        assert_eq!(detail.title, "IEEE Xplore");
        assert_eq!(detail.subjects, vec!["电子工程", "计算机科学"]);
        assert_eq!(detail.provider.as_deref(), Some("IEEE"));
    }

    #[test]
    fn parses_database_types_tools_and_counter_fixtures() {
        let types_fixture = r#"{
            "code": 200,
            "data": [
                {"id": "1", "name": "全文数据库", "nameEn": "Full Text", "count": 210},
                {"id": "2", "name": "文摘索引", "nameEn": "Abstract & Index", "count": 45}
            ]
        }"#;
        let types = parse_database_types_json(types_fixture).expect("should parse db types");
        assert_eq!(types.len(), 2);
        assert_eq!(types[0].name, "全文数据库");

        let tools_fixture = r#"{
            "code": 200,
            "data": [
                {"id": "t1", "name": "EndNote 文献管理", "url": "https://lib.tsinghua.edu.cn/endnote", "description": "校内正版下载"}
            ]
        }"#;
        let tools = parse_database_tools_json(tools_fixture).expect("should parse tools");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "EndNote 文献管理");

        let scalar_counter = r#"{"code": 200, "data": 15820}"#;
        let c1 = parse_database_count_json(scalar_counter, "991000123456")
            .expect("should parse scalar counter");
        assert_eq!(c1.view_count, 15820);
        assert_eq!(c1.click_count, None);

        let obj_counter =
            r#"{"code": 200, "data": {"mmsid": "991000123456", "viewCount": 9001, "clickCount": 4200}}"#;
        let c2 = parse_database_count_json(obj_counter, "991000123456")
            .expect("should parse object counter");
        assert_eq!(c2.view_count, 9001);
        assert_eq!(c2.click_count, Some(4200));
    }
}
