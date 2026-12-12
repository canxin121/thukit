//! Read-only Learn course-file metadata. Raw download IDs and URLs stay in
//! Rust; the bridge receives only opaque file selectors and safe labels.

use std::{collections::HashSet, fmt};

use reqwest::{StatusCode, header::LOCATION};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::{
    learn_client::{
        LearnClient, LearnClientError, LearnPageClassification, decode_learn_html,
        is_login_failure_message,
    },
    protocol::{CourseRole, ServiceId},
    session::BoundCsrfToken,
    transport::CampusHttpTransport,
};

const STUDENT_PATH: &str = "/b/wlxt/kj/wlkc_kjxxb/student/kjxxbByWlkcidAndSizeForStudent";
const TEACHER_PATH: &str = "/b/wlxt/kj/v_kjxxb_wjwjb/teacher/queryByWlkcid";
const STUDENT_CATEGORY_PATH: &str = "/b/wlxt/kj/wlkc_kjflb/student/pageList";
const TEACHER_CATEGORY_PATH: &str = "/b/wlxt/kj/wlkc_kjflb/teacher/pageList";
const LIMIT: usize = 200;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct LearnFileRecord {
    pub id: String,
    pub raw_file_id: String,
    pub title: String,
    pub description: Option<String>,
    pub size: Option<String>,
    pub uploaded_at: Option<String>,
    pub file_type: Option<String>,
    pub category_selector: Option<String>,
}

impl fmt::Debug for LearnFileRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnFileRecord")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("category_selector", &self.category_selector)
            .finish_non_exhaustive()
    }
}

pub(crate) fn suggested_filename(title: &str, file_type: Option<&str>) -> String {
    let mut name: String = title
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
            {
                '_'
            } else {
                character
            }
        })
        .take(120)
        .collect();
    name = name.trim().trim_matches('.').trim().to_owned();
    if name.is_empty() {
        name = "课程资料".into();
    }
    if let Some(extension) = file_type.map(str::trim).filter(|value| {
        !value.is_empty()
            && value.len() <= 10
            && value
                .chars()
                .all(|character| character.is_ascii_alphanumeric())
    }) {
        let suffix = format!(".{extension}");
        if !name
            .to_ascii_lowercase()
            .ends_with(&suffix.to_ascii_lowercase())
        {
            name.push_str(&suffix);
        }
    }
    name
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LearnFileCategoryRecord {
    pub selector: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LearnFileRead {
    pub files: Vec<LearnFileRecord>,
    pub complete: bool,
}

#[derive(Debug, Error)]
pub(crate) enum LearnFileError {
    #[error("Learn course-file session expired")]
    Session,
    #[error("Learn course-file route or CSRF proof rejected")]
    Route,
    #[error("Learn course-file network request failed")]
    Network,
    #[error("Learn course-file HTTP status {0}")]
    Http(u16),
    #[error("Learn course-file response was not a verified list")]
    Response,
}

pub(crate) async fn read_course_files(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    csrf_parameter: &str,
    course_id: &str,
) -> Result<LearnFileRead, LearnFileError> {
    if csrf.service() != ServiceId::Learn
        || csrf_parameter != "_csrf"
        || course_id.is_empty()
        || course_id.len() > 256
        || course_id.chars().any(char::is_control)
    {
        return Err(LearnFileError::Route);
    }
    let path = match learn.config().role() {
        CourseRole::Student => STUDENT_PATH,
        CourseRole::Teacher => TEACHER_PATH,
    };
    let mut url = learn
        .resolve_endpoint(path)
        .map_err(|_| LearnFileError::Route)?;
    url.query_pairs_mut()
        .append_pair("wlkcid", course_id)
        .append_pair("size", "200")
        .append_pair(csrf_parameter, csrf.as_csrf_token().as_str());
    let request = transport
        .client()
        .get(url.clone())
        .build()
        .map_err(|_| LearnFileError::Route)?;
    let response = transport
        .execute_once(transport.client(), request)
        .await
        .map_err(|_| LearnFileError::Network)?;
    let status = response.status();
    let final_url = response.url().clone();
    let redirect = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = crate::telemetry::timing::read_text(response)
        .await
        .map_err(|_| LearnFileError::Network)?;
    let mapped = learn
        .map_html_response_with_redirect(status, Some(&final_url), redirect.as_deref(), &body)
        .map_err(|error| match error {
            LearnClientError::SessionExpired => LearnFileError::Session,
            _ => LearnFileError::Route,
        })?;
    if matches!(
        mapped.classification,
        LearnPageClassification::LoginExpired(_)
    ) {
        return Err(LearnFileError::Session);
    }
    if final_url != url || redirect.is_some() {
        return Err(LearnFileError::Route);
    }
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(LearnFileError::Session);
    }
    if status != StatusCode::OK {
        return Err(LearnFileError::Http(status.as_u16()));
    }
    parse_file_list(&body, course_id)
}

pub(crate) async fn read_file_categories(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    csrf_parameter: &str,
    course_id: &str,
) -> Result<Vec<LearnFileCategoryRecord>, LearnFileError> {
    if csrf.service() != ServiceId::Learn
        || csrf_parameter != "_csrf"
        || course_id.is_empty()
        || course_id.len() > 256
        || course_id.chars().any(char::is_control)
    {
        return Err(LearnFileError::Route);
    }
    let path = match learn.config().role() {
        CourseRole::Student => STUDENT_CATEGORY_PATH,
        CourseRole::Teacher => TEACHER_CATEGORY_PATH,
    };
    let mut url = learn
        .resolve_endpoint(path)
        .map_err(|_| LearnFileError::Route)?;
    url.query_pairs_mut()
        .append_pair("wlkcid", course_id)
        .append_pair(csrf_parameter, csrf.as_csrf_token().as_str());
    let request = transport
        .client()
        .get(url.clone())
        .build()
        .map_err(|_| LearnFileError::Route)?;
    let response = transport
        .execute_once(transport.client(), request)
        .await
        .map_err(|_| LearnFileError::Network)?;
    let status = response.status();
    let final_url = response.url().clone();
    let redirect = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = crate::telemetry::timing::read_text(response)
        .await
        .map_err(|_| LearnFileError::Network)?;
    let mapped = learn
        .map_html_response_with_redirect(status, Some(&final_url), redirect.as_deref(), &body)
        .map_err(|error| match error {
            LearnClientError::SessionExpired => LearnFileError::Session,
            _ => LearnFileError::Route,
        })?;
    if matches!(
        mapped.classification,
        LearnPageClassification::LoginExpired(_)
    ) || matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
    {
        return Err(LearnFileError::Session);
    }
    if final_url != url || redirect.is_some() {
        return Err(LearnFileError::Route);
    }
    if status != StatusCode::OK {
        return Err(LearnFileError::Http(status.as_u16()));
    }
    parse_file_categories(&body, course_id)
}

pub(crate) fn parse_file_categories(
    body: &str,
    course_id: &str,
) -> Result<Vec<LearnFileCategoryRecord>, LearnFileError> {
    let value: Value = serde_json::from_str(body).map_err(|_| LearnFileError::Response)?;
    let root = value.as_object().ok_or(LearnFileError::Response)?;
    if root.get("result").and_then(Value::as_str) != Some("success") {
        let message = root
            .get("msg")
            .or_else(|| root.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("");
        return Err(if is_login_failure_message(message) {
            LearnFileError::Session
        } else {
            LearnFileError::Response
        });
    }
    let object = root
        .get("object")
        .and_then(Value::as_object)
        .ok_or(LearnFileError::Response)?;
    let rows = object
        .get("rows")
        .and_then(Value::as_array)
        .ok_or(LearnFileError::Response)?;
    // A full bounded page cannot prove that the next page is absent. If the
    // deployment supplies an explicit total, it must agree with the rows.
    if rows.len() >= LIMIT {
        return Err(LearnFileError::Response);
    }
    for key in ["total", "recordsTotal", "iTotalRecords"] {
        if let Some(total) = object.get(key) {
            let total = total.as_u64().ok_or(LearnFileError::Response)?;
            if total != rows.len() as u64 {
                return Err(LearnFileError::Response);
            }
        }
    }
    let mut seen = HashSet::new();
    let mut categories = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row.as_object().ok_or(LearnFileError::Response)?;
        let raw_id = required(row, "kjflid")?;
        let title = decode_learn_html(&required(row, "bt")?);
        if title.trim().is_empty() || title.len() > 1024 || title.chars().any(char::is_control) {
            return Err(LearnFileError::Response);
        }
        let selector = category_selector(course_id, &raw_id)?;
        if !seen.insert(selector.clone()) {
            return Err(LearnFileError::Response);
        }
        categories.push(LearnFileCategoryRecord { selector, title });
    }
    Ok(categories)
}

fn category_selector(course_id: &str, raw_id: &str) -> Result<String, LearnFileError> {
    Ok(crate::learn_todos::stable_uuid(
        "learn-file-category",
        &serde_json::to_string(&(course_id, raw_id)).map_err(|_| LearnFileError::Response)?,
    )
    .to_string())
}

pub(crate) fn parse_file_list(
    body: &str,
    course_id: &str,
) -> Result<LearnFileRead, LearnFileError> {
    let value: Value = serde_json::from_str(body).map_err(|_| LearnFileError::Response)?;
    let root = value.as_object().ok_or(LearnFileError::Response)?;
    if root.get("result").and_then(Value::as_str) != Some("success") {
        let message = root
            .get("msg")
            .or_else(|| root.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("");
        return Err(if is_login_failure_message(message) {
            LearnFileError::Session
        } else {
            LearnFileError::Response
        });
    }
    let object = root.get("object").ok_or(LearnFileError::Response)?;
    let rows = if let Some(rows) = object.as_array() {
        rows
    } else {
        object
            .as_object()
            .and_then(|value| value.get("resultsList"))
            .and_then(Value::as_array)
            .ok_or(LearnFileError::Response)?
    };
    if rows.len() > LIMIT {
        return Err(LearnFileError::Response);
    }
    let mut seen = HashSet::new();
    let mut files = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row.as_object().ok_or(LearnFileError::Response)?;
        let record_id = required(row, "kjxxid")?;
        let file_id = required(row, "wjid")?;
        let title = decode_learn_html(&required(row, "bt")?);
        if title.trim().is_empty() || title.len() > 1024 || title.chars().any(char::is_control) {
            return Err(LearnFileError::Response);
        }
        let id = crate::learn_todos::stable_uuid(
            "learn-file",
            &serde_json::to_string(&(course_id, &record_id, &file_id))
                .map_err(|_| LearnFileError::Response)?,
        )
        .to_string();
        if !seen.insert(id.clone()) {
            return Err(LearnFileError::Response);
        }
        files.push(LearnFileRecord {
            id,
            raw_file_id: file_id,
            title,
            description: optional_multiline(row, "ms")?
                .map(|value| {
                    let decoded = decode_learn_html(&value);
                    if decoded.chars().any(|character| {
                        character.is_control() && !matches!(character, '\n' | '\r' | '\t')
                    }) {
                        return Err(LearnFileError::Response);
                    }
                    Ok(decoded.split_whitespace().collect::<Vec<_>>().join(" "))
                })
                .transpose()?
                .filter(|value| !value.is_empty()),
            size: optional(row, "fileSize")?,
            uploaded_at: optional(row, "scsj")?,
            file_type: optional(row, "wjlx")?,
            category_selector: optional(row, "kjflid")?
                .map(|raw_id| category_selector(course_id, &raw_id))
                .transpose()?,
        });
    }
    Ok(LearnFileRead {
        complete: files.len() < LIMIT,
        files,
    })
}

fn required(row: &Map<String, Value>, key: &str) -> Result<String, LearnFileError> {
    optional(row, key)?
        .filter(|value| !value.is_empty())
        .ok_or(LearnFileError::Response)
}

fn optional(row: &Map<String, Value>, key: &str) -> Result<Option<String>, LearnFileError> {
    optional_with_policy(row, key, false)
}

fn optional_multiline(
    row: &Map<String, Value>,
    key: &str,
) -> Result<Option<String>, LearnFileError> {
    optional_with_policy(row, key, true)
}

fn optional_with_policy(
    row: &Map<String, Value>,
    key: &str,
    allow_multiline: bool,
) -> Result<Option<String>, LearnFileError> {
    let text = match row.get(key) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(value)) => value.trim().to_owned(),
        Some(Value::Number(value)) => value.to_string(),
        _ => return Err(LearnFileError::Response),
    };
    if text.len() > 8192
        || text.chars().any(|character| {
            character.is_control() && !(allow_multiline && matches!(character, '\n' | '\r' | '\t'))
        })
    {
        return Err(LearnFileError::Response);
    }
    Ok((!text.is_empty()).then_some(text))
}
