//! Student assignment data from Web Learning, mapped to the campus todo model.
//!
//! The learning site exposes assignment lists per course.  This adapter keeps
//! those request details in Rust: Flutter receives only the resulting todo
//! records and never sees course IDs, CSRF values, HTML, or endpoint paths.
//!
//! The routes and field names in this module were cross-checked against the
//! current MIT-licensed `thu-learn-lib` implementation and an independent
//! LearnX integration.  The request and response code below is an independent
//! Rust implementation; no source or assets are copied from those projects.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Utc};
use reqwest::{StatusCode, Url, header::LOCATION};
use serde_json::{Map, Value, json};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    campus_live::{
        CampusTodoFailureKind, CampusTodoProviderFailure, CampusTodoReadReport, CampusTodoSource,
    },
    domain::{NewTodo, TodoFilter, TodoItem, TodoPriority, TodoStatus},
    error::ServiceError,
    learn::{LearnError, validate_segment, validate_semester_id},
    learn_client::{
        LearnClient, LearnClientError, LearnCourseRecord, LearnPageClassification,
        is_login_failure_message,
    },
    protocol::{CourseRole, ServiceId},
    session::BoundCsrfToken,
    transport::TransportError,
    webvpn_url::endpoint_is_allowed,
};

const HOMEWORK_LIST_NEW: &str = "/b/wlxt/kczy/zy/student/zyListWj";
const HOMEWORK_LIST_SUBMITTED: &str = "/b/wlxt/kczy/zy/student/zyListYjwg";
const HOMEWORK_LIST_GRADED: &str = "/b/wlxt/kczy/zy/student/zyListYpg";
const BEIJING_OFFSET_SECONDS: i32 = 8 * 60 * 60;

/// The three student assignment lists observed in the current learning site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeworkBucket {
    Pending,
    Submitted,
    Graded,
}

impl HomeworkBucket {
    const fn path(self) -> &'static str {
        match self {
            Self::Pending => HOMEWORK_LIST_NEW,
            Self::Submitted => HOMEWORK_LIST_SUBMITTED,
            Self::Graded => HOMEWORK_LIST_GRADED,
        }
    }

    const fn status(self) -> TodoStatus {
        match self {
            Self::Pending => TodoStatus::Pending,
            // Submitted assignments (`zyListYjwg`, 已交未改) have already been
            // handed in by the student and are only awaiting teacher grading.
            // Treat them as completed todos so they do not linger in pending or
            // overdue homework lists after the deadline passes.
            Self::Submitted | Self::Graded => TodoStatus::Completed,
        }
    }
}

/// Configuration for one learning assignment source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnTodoConfig {
    pub semester: String,
    pub language: String,
    pub course_index: Option<String>,
}

impl LearnTodoConfig {
    pub fn new(semester: impl Into<String>) -> Self {
        Self {
            semester: semester.into(),
            language: "zh".to_owned(),
            course_index: None,
        }
    }

    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = language.into();
        self
    }

    pub fn with_course_index(mut self, course_index: impl Into<String>) -> Self {
        self.course_index = Some(course_index.into());
        self
    }

    fn validate(&self, role: CourseRole) -> Result<(), ServiceError> {
        if validate_semester_id(&self.semester).is_err()
            || validate_segment(&self.language, LearnError::InvalidPathSegment).is_err()
            || self.course_index.as_deref().is_some_and(|value| {
                validate_segment(value, LearnError::InvalidPathSegment).is_err()
            })
        {
            return Err(adapter_error(
                "learning todo semester or language is invalid",
            ));
        }
        if matches!(role, CourseRole::Teacher)
            && self
                .course_index
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
        {
            return Err(adapter_error(
                "teacher learning todo source requires a course index",
            ));
        }
        Ok(())
    }
}

/// An assignment record after the unstable learning JSON has been reduced to
/// fields needed by the domain model.
#[derive(Debug, Clone, PartialEq)]
pub struct LearnHomeworkRecord {
    pub student_id: Option<String>,
    pub base_id: Option<String>,
    pub title: Option<String>,
    pub due_at: Option<DateTime<Utc>>,
    pub late_due_at: Option<DateTime<Utc>>,
    pub submitted_at: Option<DateTime<Utc>>,
    pub graded_at: Option<DateTime<Utc>>,
    pub created_at: Option<DateTime<Utc>>,
    pub bucket: HomeworkBucket,
    pub grade: Option<f64>,
    pub grade_level: Option<String>,
    pub grader_name: Option<String>,
    pub grade_content: Option<String>,
    pub is_late_submission: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LearnTodoProviderError {
    kind: CampusTodoFailureKind,
}

impl LearnTodoProviderError {
    const fn new(kind: CampusTodoFailureKind) -> Self {
        Self { kind }
    }
}

impl std::fmt::Display for LearnTodoProviderError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "learning todo provider failed: {}", self.kind)
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LearnTodoParseError {
    #[error("assignment response JSON could not be decoded: {message}")]
    Decode { message: String },

    #[error("assignment response root must be an object")]
    InvalidRoot,

    #[error("assignment response result is not success: {message}")]
    ResultFailure { message: String },

    #[error("assignment response object must contain an array")]
    InvalidCollection,

    #[error("assignment record at index {index} must be an object")]
    InvalidRecord { index: usize },

    #[error("assignment record at index {index} has an invalid {field}")]
    InvalidField { index: usize, field: &'static str },

    #[error("assignment record at index {index} is missing {field}")]
    MissingField { index: usize, field: &'static str },

    #[error("assignment record at index {index} has an invalid {field}: {value:?}")]
    InvalidDate {
        index: usize,
        field: String,
        value: String,
    },

    #[error("assignment record at index {index} belongs to course {actual}, expected {expected}")]
    CourseMismatch {
        index: usize,
        expected: String,
        actual: String,
    },
}

// Real-account diagnostics must not contain an assignment, course, date, or
// response value. The fixed codes only identify which parser contract failed.
fn safe_homework_parse_reason(error: &LearnTodoParseError) -> &'static str {
    match error {
        LearnTodoParseError::Decode { .. } => "invalid_json",
        LearnTodoParseError::InvalidRoot => "invalid_root",
        LearnTodoParseError::ResultFailure { .. } => "result_failure",
        LearnTodoParseError::InvalidCollection => "invalid_collection",
        LearnTodoParseError::InvalidRecord { .. } => "invalid_record",
        LearnTodoParseError::InvalidField { .. } => "invalid_field",
        LearnTodoParseError::MissingField { .. } => "missing_field",
        LearnTodoParseError::InvalidDate { .. } => "invalid_date",
        LearnTodoParseError::CourseMismatch { .. } => "course_mismatch",
    }
}

fn safe_homework_parse_field(error: &LearnTodoParseError) -> &'static str {
    let field: &str = match error {
        LearnTodoParseError::InvalidField { field, .. }
        | LearnTodoParseError::MissingField { field, .. } => field,
        LearnTodoParseError::InvalidDate { field, .. } => field,
        _ => return "none",
    };
    match field {
        "course id" => "course_id",
        "student assignment id" => "student_id",
        "assignment id" => "base_id",
        "title" => "title",
        "deadline" => "deadline",
        "late deadline" => "late_deadline",
        "submission time" => "submission_time",
        "grade time" => "grade_time",
        "creation time" => "creation_time",
        _ => "other",
    }
}

fn safe_homework_body_shape(body: &str) -> &'static str {
    match body.trim_start().chars().next() {
        Some('{') => "json_object",
        Some('[') => "json_array",
        Some('<') => "html",
        Some(_) => "other",
        None => "empty",
    }
}

fn safe_homework_date_shape(error: &LearnTodoParseError) -> (&'static str, &'static str) {
    let LearnTodoParseError::InvalidDate { value, .. } = error else {
        return ("none", "none");
    };
    let value = value.trim();
    let width = match value.len() {
        10 => "w10",
        13 => "w13",
        16 => "w16",
        19 => "w19",
        21 => "w21",
        23 => "w23",
        24 => "w24",
        25 => "w25",
        29 => "w29",
        _ => "other",
    };
    let shape = if value.is_empty() {
        "empty"
    } else if value.starts_with("/Date(") {
        "dotnet"
    } else if value.bytes().all(|byte| byte.is_ascii_digit()) {
        "digits"
    } else if !value.is_ascii() {
        "unicode"
    } else if matches!(value.as_bytes().get(10), Some(b'T' | b't')) {
        if value.ends_with('Z') || value.ends_with('z') || value.contains('+') {
            "iso_t_zone"
        } else {
            "iso_t_local"
        }
    } else if value.contains('/') {
        "slash"
    } else if value.contains('-') && value.contains(' ') {
        if value.bytes().any(|byte| byte.is_ascii_alphabetic()) {
            "dash_space_alpha"
        } else if value.contains('+') {
            "dash_space_zone"
        } else {
            "dash_space"
        }
    } else if value.contains('-') {
        "dash_date"
    } else if value.contains('.') {
        "dot"
    } else {
        "other"
    };
    (shape, width)
}

/// Parses one student assignment-list response.
///
/// The learning service wraps rows as `{ result: "success", object: { aaData:
/// [...] } }`. The assignment endpoint is accepted only with this observed
/// `object.aaData` collection; a different wrapper is a protocol mismatch.
pub fn parse_homework_list(
    body: &str,
    bucket: HomeworkBucket,
) -> Result<Vec<LearnHomeworkRecord>, LearnTodoParseError> {
    parse_homework_list_for_course(body, bucket, None)
}

fn parse_homework_list_for_course(
    body: &str,
    bucket: HomeworkBucket,
    course_id: Option<&str>,
) -> Result<Vec<LearnHomeworkRecord>, LearnTodoParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        let value: Value =
            serde_json::from_str(body).map_err(|error| LearnTodoParseError::Decode {
                message: error.to_string(),
            })?;
        let object = value.as_object().ok_or(LearnTodoParseError::InvalidRoot)?;

        if !result_is_success(object.get("result")) {
            return Err(LearnTodoParseError::ResultFailure {
                message: scalar_text(object.get("msg").or_else(|| object.get("message")))
                    .unwrap_or_else(|| "unknown learning response".to_owned()),
            });
        }

        let rows = match object.get("object") {
            None | Some(Value::Null) => return Err(LearnTodoParseError::InvalidCollection),
            Some(Value::Object(payload)) => payload.get("aaData"),
            Some(_) => None,
        };
        let Some(Value::Array(rows)) = rows else {
            return Err(LearnTodoParseError::InvalidCollection);
        };

        rows.iter()
            .enumerate()
            .map(|(index, value)| parse_homework_record(value, index, bucket, course_id))
            .collect()
    })
}

fn parse_homework_record(
    value: &Value,
    index: usize,
    bucket: HomeworkBucket,
    expected_course_id: Option<&str>,
) -> Result<LearnHomeworkRecord, LearnTodoParseError> {
    let object = value
        .as_object()
        .ok_or(LearnTodoParseError::InvalidRecord { index })?;

    // The current endpoint is already scoped by the requested course and the
    // public client does not require every row to echo `wlkcid`. When the
    // server does echo it, accept only the real field and verify its binding;
    // generic `id`/`courseId` aliases cannot prove course membership.
    if let Some(remote_course_id) = optional_scalar(object, &["wlkcid"], index, "course id")?
        && let Some(expected_course_id) = expected_course_id
        && remote_course_id != expected_course_id
    {
        return Err(LearnTodoParseError::CourseMismatch {
            index,
            expected: expected_course_id.to_owned(),
            actual: remote_course_id,
        });
    }

    // Parse every explicitly supplied temporal field before reducing the row
    // to a todo.  A malformed remote date is a protocol error even when the
    // same row is missing another required field; otherwise a broken row can
    // be discarded or appear as an un-dated pending item.
    let due_at = parse_optional_datetime(object, &["jzsj"], index, "deadline")?;
    let late_due_at = parse_optional_datetime(object, &["bjjzsj"], index, "late deadline")?;
    let submitted_at = parse_optional_datetime(object, &["scsj"], index, "submission time")?;
    let graded_at = parse_optional_datetime(object, &["pysj"], index, "grade time")?;
    let created_at = parse_optional_datetime(object, &["fbsj"], index, "creation time")?;

    // These are the names emitted by the current student endpoints. The
    // student assignment ID, title, and deadline are needed to produce a todo.
    // `zyid` is retained when the list row includes it, but the runtime's
    // minimal list response can omit that detail identifier; a missing `zyid`
    // therefore remains `None` rather than being replaced with a generic `id`.
    let student_id = required_scalar(object, &["xszyid"], index, "student assignment id")?;
    let base_id = optional_scalar(object, &["zyid"], index, "assignment id")?;
    let title = required_text_scalar(object, &["bt"], index, "title")?;
    if due_at.is_none() {
        return Err(LearnTodoParseError::MissingField {
            index,
            field: "deadline",
        });
    }

    let (grade, grade_level) = parse_homework_grade(object);
    let grader_name = optional_lenient_text(object, &["jsm", "pgr", "pgjsm"]);
    let grade_content = optional_lenient_html_text(object, &["pynr", "py"]);
    let is_late_submission = optional_bool_flag(object, &["sfqj", "isLate"]);

    Ok(LearnHomeworkRecord {
        student_id: Some(student_id),
        base_id,
        title: Some(title),
        due_at,
        late_due_at,
        submitted_at,
        graded_at,
        created_at,
        bucket,
        grade,
        grade_level,
        grader_name,
        grade_content,
        is_late_submission,
    })
}

/// Maps Learn2018 negative numeric `cj` codes to their display level label.
pub(crate) fn map_learn_grade_level_code(code: i64) -> Option<&'static str> {
    match code {
        -100 => Some("已阅"),
        -99 => Some("A+"),
        -98 => Some("A"),
        -97 => Some("A-"),
        -96 => Some("B+"),
        -95 => Some("B"),
        -94 => Some("B-"),
        -93 => Some("C+"),
        -92 => Some("C"),
        -91 => Some("C-"),
        -90 => Some("D+"),
        -89 => Some("D"),
        -88 => Some("D-"),
        -87 => Some("F"),
        -85 => Some("优秀"),
        -84 => Some("良好"),
        -83 => Some("中等"),
        -82 => Some("及格"),
        -81 => Some("不及格"),
        -80 => Some("通过"),
        -79 => Some("未通过"),
        -60 => Some("未阅"),
        _ => None,
    }
}

fn find_field_ci<'a>(object: &'a Map<String, Value>, aliases: &[&str]) -> Option<&'a Value> {
    aliases.iter().find_map(|alias| {
        object
            .iter()
            .find_map(|(key, value)| key.eq_ignore_ascii_case(alias).then_some(value))
    })
}

fn optional_lenient_text(object: &Map<String, Value>, aliases: &[&str]) -> Option<String> {
    let value = find_field_ci(object, aliases)?;
    let raw = match value {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    if raw.is_empty() || raw.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return None;
    }
    let decoded = crate::learn_client::decode_learn_html(&raw);
    let trimmed = decoded.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn optional_lenient_html_text(object: &Map<String, Value>, aliases: &[&str]) -> Option<String> {
    let value = find_field_ci(object, aliases)?;
    let Value::String(raw) = value else {
        return None;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let fragment = scraper::Html::parse_fragment(trimmed);
    let text = fragment
        .root_element()
        .text()
        .collect::<Vec<_>>()
        .join(" ");
    let decoded = crate::learn_client::decode_learn_html(&text);
    let normalized = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() || normalized.chars().any(char::is_control) {
        None
    } else {
        Some(normalized)
    }
}

fn optional_bool_flag(object: &Map<String, Value>, aliases: &[&str]) -> bool {
    let Some(value) = find_field_ci(object, aliases) else {
        return false;
    };
    match value {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().is_some_and(|v| v != 0),
        Value::String(s) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "y" | "是"
        ),
        _ => false,
    }
}

fn parse_homework_grade(object: &Map<String, Value>) -> (Option<f64>, Option<String>) {
    let explicit_level = optional_lenient_text(object, &["djcj", "cjDj", "gradeLevel"]);
    let Some(cj) = find_field_ci(object, &["cj", "grade"]) else {
        return (None, explicit_level);
    };
    match cj {
        Value::Null => (None, explicit_level),
        Value::Number(n) => {
            if let Some(f) = n.as_f64() && f.is_finite() {
                if f >= 0.0 {
                    (Some(f), explicit_level)
                } else {
                    let mapped = map_learn_grade_level_code(f.round() as i64).map(str::to_owned);
                    (None, explicit_level.or(mapped))
                }
            } else {
                (None, explicit_level)
            }
        }
        Value::String(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return (None, explicit_level);
            }
            if let Ok(f) = trimmed.parse::<f64>() && f.is_finite() {
                if f >= 0.0 {
                    (Some(f), explicit_level)
                } else {
                    let mapped = map_learn_grade_level_code(f.round() as i64).map(str::to_owned);
                    (None, explicit_level.or(mapped))
                }
            } else {
                let decoded = crate::learn_client::decode_learn_html(trimmed);
                let label = decoded.trim();
                let level = explicit_level.or_else(|| (!label.is_empty()).then(|| label.to_owned()));
                (None, level)
            }
        }
        _ => (None, explicit_level),
    }
}

/// A Rust-owned read-only assignment source which implements the campus todo
/// boundary.  The write methods deliberately return an adapter error until a
/// separate assignment submission profile is verified.
#[derive(Clone)]
pub struct LearnTodoSource {
    learn: LearnClient,
    transport: crate::transport::CampusHttpTransport,
    config: LearnTodoConfig,
    csrf: Option<BoundCsrfToken>,
    csrf_parameter: Option<String>,
    // Validation may reuse the course response already proved by this same
    // runtime/session/semester. This data never enters a diagnostic ledger.
    proven_courses: Option<Vec<LearnCourseRecord>>,
}

impl LearnTodoSource {
    pub fn new(
        learn: LearnClient,
        transport: crate::transport::CampusHttpTransport,
        config: LearnTodoConfig,
    ) -> Result<Self, ServiceError> {
        config.validate(learn.config().profile.role)?;
        Ok(Self {
            learn,
            transport,
            config,
            csrf: None,
            csrf_parameter: None,
            proven_courses: None,
        })
    }

    pub fn with_csrf(
        &mut self,
        csrf: BoundCsrfToken,
        parameter_name: impl Into<String>,
    ) -> Result<(), ServiceError> {
        if csrf.service() != ServiceId::Learn {
            return Err(adapter_error(
                "learning todo CSRF token belongs to another service",
            ));
        }
        let parameter_name = parameter_name.into();
        if parameter_name.trim().is_empty()
            || parameter_name
                .chars()
                .any(|character| character.is_control() || matches!(character, '&' | '='))
        {
            return Err(adapter_error(
                "learning todo CSRF query parameter is invalid",
            ));
        }
        self.csrf = Some(csrf);
        self.csrf_parameter = Some(parameter_name);
        Ok(())
    }

    pub fn learn(&self) -> &LearnClient {
        &self.learn
    }

    pub(crate) fn with_proven_courses(mut self, courses: Vec<LearnCourseRecord>) -> Self {
        self.proven_courses = Some(courses);
        self
    }

    pub fn config(&self) -> &LearnTodoConfig {
        &self.config
    }

    /// Reads the three real student assignment lists for one course.  This is
    /// the course-scoped operation used by a dedicated homework screen; the
    /// todo adapter below uses the same request path while aggregating every
    /// enrolled course.  Each bucket must return a verified success envelope,
    /// so a missing bucket is an error rather than an empty-success fallback.
    pub async fn list_course_homework(
        &self,
        course_id: &str,
    ) -> Result<Vec<LearnHomeworkRecord>, ServiceError> {
        validate_homework_course_id(course_id)?;
        if !matches!(self.learn.config().profile.role, CourseRole::Student) {
            return Err(adapter_error(
                "teacher learning assignment source is not configured",
            ));
        }

        let mut records = Vec::new();
        for bucket in [
            HomeworkBucket::Pending,
            HomeworkBucket::Submitted,
            HomeworkBucket::Graded,
        ] {
            records.extend(
                self.fetch_homework_page(course_id, bucket)
                    .await
                    .map_err(provider_error_to_service)?,
            );
        }
        let (records, conflicts) = consistent_homework_records(records);
        if conflicts != 0 {
            return Err(adapter_error(
                "learning assignment lists contain conflicting records",
            ));
        }
        Ok(records)
    }

    /// A course workspace needs the exact failure category, while the older
    /// domain-facing method above keeps its ServiceError contract.
    pub(crate) async fn list_course_homework_read(
        &self,
        course_id: &str,
    ) -> Result<Vec<LearnHomeworkRecord>, CampusTodoFailureKind> {
        validate_homework_course_id(course_id).map_err(|_| CampusTodoFailureKind::RouteDrift)?;
        if !matches!(self.learn.config().profile.role, CourseRole::Student) {
            return Err(CampusTodoFailureKind::RouteDrift);
        }

        let mut records = Vec::new();
        for bucket in [
            HomeworkBucket::Pending,
            HomeworkBucket::Submitted,
            HomeworkBucket::Graded,
        ] {
            records.extend(
                self.fetch_homework_page(course_id, bucket)
                    .await
                    .map_err(|error| error.kind)?,
            );
        }
        let (records, conflicts) = consistent_homework_records(records);
        if conflicts != 0 {
            return Err(CampusTodoFailureKind::MalformedResponse);
        }
        Ok(records)
    }

    async fn fetch_course_records(&self) -> Result<Vec<LearnCourseRecord>, ServiceError> {
        let csrf = self
            .csrf
            .as_ref()
            .ok_or_else(|| adapter_error("learning todo CSRF token is not configured"))?;
        let csrf_parameter = self
            .csrf_parameter
            .as_deref()
            .ok_or_else(|| adapter_error("learning todo CSRF query parameter is not configured"))?;
        if let Some(courses) = &self.proven_courses {
            return Ok(courses.clone());
        }
        self.learn
            .fetch_course_records_with_csrf_parameter(
                &self.transport,
                csrf,
                &self.config.semester,
                Some(&self.config.language),
                self.config.course_index.as_deref(),
                csrf_parameter,
            )
            .await
            .map_err(map_learn_client_error)
    }

    async fn fetch_homework_page(
        &self,
        course_id: &str,
        bucket: HomeworkBucket,
    ) -> Result<Vec<LearnHomeworkRecord>, LearnTodoProviderError> {
        let endpoint = self
            .learn
            .resolve_endpoint(bucket.path())
            .map_err(|_| LearnTodoProviderError::new(CampusTodoFailureKind::RouteDrift))?;
        let endpoint = self
            .append_csrf_to_url(endpoint)
            .map_err(|_| LearnTodoProviderError::new(CampusTodoFailureKind::Transport))?;
        let expected_path = endpoint.path().to_owned();
        let form = PageListForm::for_course(course_id)
            .map_err(|_| LearnTodoProviderError::new(CampusTodoFailureKind::MalformedResponse))?;
        let request = self
            .transport
            .client()
            .post(endpoint)
            .header("Content-Type", LEARN_FORM_CONTENT_TYPE)
            .body(form.multipart_body())
            .build()
            .map_err(|_| LearnTodoProviderError::new(CampusTodoFailureKind::Transport))?;
        let (status, final_url, redirect_location, body) = self.execute_request(request).await?;
        self.ensure_not_expired(status, &final_url, redirect_location.as_deref(), &body)?;
        if endpoint_is_allowed(&self.learn.config().base_url, &final_url)
            && final_url.path() != expected_path
        {
            return Err(LearnTodoProviderError::new(
                CampusTodoFailureKind::RouteDrift,
            ));
        }
        let csrf_parameter = self
            .csrf_parameter
            .as_deref()
            .ok_or_else(|| LearnTodoProviderError::new(CampusTodoFailureKind::Transport))?;
        let csrf_value = self
            .csrf
            .as_ref()
            .ok_or_else(|| LearnTodoProviderError::new(CampusTodoFailureKind::Transport))?
            .as_csrf_token();
        if endpoint_is_allowed(&self.learn.config().base_url, &final_url)
            && !query_matches_exactly(&final_url, &[(csrf_parameter, csrf_value.as_str())])
        {
            return Err(LearnTodoProviderError::new(
                CampusTodoFailureKind::RouteDrift,
            ));
        }
        if !status.is_success() {
            return Err(LearnTodoProviderError::new(
                CampusTodoFailureKind::HttpStatus,
            ));
        }
        parse_homework_list_for_course(&body, bucket, Some(course_id)).map_err(|error| {
            let (date_shape, date_width) = safe_homework_date_shape(&error);
            tracing::warn!(
                target: "thukit::api",
                event = "homework_parse_rejected",
                bucket = match bucket {
                    HomeworkBucket::Pending => "pending",
                    HomeworkBucket::Submitted => "submitted",
                    HomeworkBucket::Graded => "graded",
                },
                parse_reason = safe_homework_parse_reason(&error),
                parse_field = safe_homework_parse_field(&error),
                body_shape = safe_homework_body_shape(&body),
                date_shape,
                date_width,
            );
            let kind = match &error {
                LearnTodoParseError::ResultFailure { message }
                    if is_login_failure_message(message) =>
                {
                    CampusTodoFailureKind::SessionExpired
                }
                LearnTodoParseError::ResultFailure { .. } => CampusTodoFailureKind::BusinessFailure,
                _ => CampusTodoFailureKind::MalformedResponse,
            };
            LearnTodoProviderError::new(kind)
        })
    }

    async fn execute_request(
        &self,
        request: reqwest::Request,
    ) -> Result<(StatusCode, Url, Option<String>, String), LearnTodoProviderError> {
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(|_| LearnTodoProviderError::new(CampusTodoFailureKind::Transport))?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| LearnTodoProviderError::new(CampusTodoFailureKind::RouteDrift))?;
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|_| LearnTodoProviderError::new(CampusTodoFailureKind::Transport))?;
        Ok((status, final_url, redirect_location, body))
    }

    fn append_csrf(&self, url: &mut Url) -> Result<(), ServiceError> {
        let csrf = self
            .csrf
            .as_ref()
            .ok_or_else(|| adapter_error("learning todo CSRF token is not configured"))?;
        let parameter_name = self
            .csrf_parameter
            .as_deref()
            .ok_or_else(|| adapter_error("learning todo CSRF query parameter is not configured"))?;
        url.query_pairs_mut()
            .append_pair(parameter_name, csrf.as_csrf_token().as_str());
        Ok(())
    }

    fn append_csrf_to_url(&self, mut url: Url) -> Result<Url, ServiceError> {
        self.append_csrf(&mut url)?;
        Ok(url)
    }

    fn ensure_not_expired(
        &self,
        status: StatusCode,
        final_url: &Url,
        redirect_location: Option<&str>,
        body: &str,
    ) -> Result<(), LearnTodoProviderError> {
        let mapped = self
            .learn
            .map_html_response_with_redirect(status, Some(final_url), redirect_location, body)
            .map_err(|error| LearnTodoProviderError::new(classify_learn_client_error(&error)))?;
        if matches!(
            mapped.classification,
            LearnPageClassification::LoginExpired(_)
        ) {
            return Err(LearnTodoProviderError::new(
                CampusTodoFailureKind::SessionExpired,
            ));
        }
        Ok(())
    }

    async fn list_todos_report_inner(
        &self,
        filter: TodoFilter,
    ) -> Result<CampusTodoReadReport, ServiceError> {
        if !matches!(self.learn.config().profile.role, CourseRole::Student) {
            return Err(adapter_error(
                "teacher learning assignment source is not configured",
            ));
        }

        let courses = self.fetch_course_records().await?;
        let mut todos = Vec::new();
        let mut failures = Vec::new();
        for course in courses {
            let Some(remote_course_id) = course.id().filter(|value| !value.trim().is_empty())
            else {
                return Err(adapter_error(
                    "learning course response contains a course without wlkcid",
                ));
            };
            let domain_course_id = course_domain_id(&course);
            if filter.course_id.is_some_and(|id| id != domain_course_id) {
                continue;
            }

            let mut course_records = Vec::new();
            for bucket in [
                HomeworkBucket::Pending,
                HomeworkBucket::Submitted,
                HomeworkBucket::Graded,
            ] {
                match self.fetch_homework_page(remote_course_id, bucket).await {
                    Ok(records) => course_records.extend(records),
                    Err(error) if error.kind == CampusTodoFailureKind::SessionExpired => {
                        // A Learn session is shared by all three providers;
                        // continuing after its expiry would only create more
                        // misleading provider failures and send unnecessary
                        // requests with a stale CSRF token.
                        return Err(ServiceError::SessionExpired {
                            service: ServiceId::Learn,
                        });
                    }
                    Err(error) => failures.push(CampusTodoProviderFailure {
                        course_id: domain_course_id,
                        provider: homework_provider_name(bucket).to_owned(),
                        kind: error.kind,
                    }),
                }
            }
            let (course_records, conflicts) = consistent_homework_records(course_records);
            if conflicts != 0 {
                failures.push(CampusTodoProviderFailure {
                    course_id: domain_course_id,
                    provider: "learn_homework_consistency".to_owned(),
                    kind: CampusTodoFailureKind::MalformedResponse,
                });
            }
            for record in course_records {
                match map_homework_record(record, domain_course_id, course.title()) {
                    Some(todo) => todos.push(todo),
                    None => failures.push(CampusTodoProviderFailure {
                        course_id: domain_course_id,
                        provider: "learn_homework_mapping".to_owned(),
                        kind: CampusTodoFailureKind::MalformedResponse,
                    }),
                }
            }
        }

        // IDs exposed to the domain are expected to identify one task. If
        // independently scoped course responses reuse an ID inconsistently,
        // do not silently drop one course's task at the final deduplication.
        let mut first_by_id = HashMap::new();
        let mut conflicting_ids = HashSet::new();
        for (index, todo) in todos.iter().enumerate() {
            if let Some(first) = first_by_id.get(&todo.id).copied() {
                if todos[first] != *todo {
                    conflicting_ids.insert(todo.id);
                }
            } else {
                first_by_id.insert(todo.id, index);
            }
        }
        let mut affected_courses = HashSet::new();
        for todo in &todos {
            if conflicting_ids.contains(&todo.id)
                && let Some(course_id) = todo.course_id
                && affected_courses.insert(course_id)
            {
                failures.push(CampusTodoProviderFailure {
                    course_id,
                    provider: "learn_homework_identity".to_owned(),
                    kind: CampusTodoFailureKind::MalformedResponse,
                });
            }
        }
        let mut seen = HashSet::new();
        todos.retain(|todo| !conflicting_ids.contains(&todo.id) && seen.insert(todo.id));
        todos.retain(|todo| filter.include_completed || !todo.status.is_closed());
        todos.retain(|todo| {
            filter
                .due_before
                .is_none_or(|due_before| todo.due_at.is_some_and(|due_at| due_at < due_before))
        });
        sort_todos(&mut todos, Utc::now());
        Ok(CampusTodoReadReport {
            items: todos,
            failures,
        })
    }
}

#[async_trait]
impl CampusTodoSource for LearnTodoSource {
    async fn list_todos(&self, filter: TodoFilter) -> Result<Vec<TodoItem>, ServiceError> {
        let report = self.list_todos_report_inner(filter).await?;
        if !report.failures.is_empty() {
            return Err(provider_failures_to_service(&report.failures));
        }
        Ok(report.items)
    }

    async fn list_todos_report(
        &self,
        filter: TodoFilter,
    ) -> Result<CampusTodoReadReport, ServiceError> {
        self.list_todos_report_inner(filter).await
    }

    async fn list_todos_for_courses(
        &self,
        courses: Vec<LearnCourseRecord>,
        filter: TodoFilter,
    ) -> Result<CampusTodoReadReport, ServiceError> {
        // Clone keeps the same transport and bound CSRF; only this request's
        // in-memory course input changes. It is neither global nor persisted.
        self.clone()
            .with_proven_courses(courses)
            .list_todos_report_inner(filter)
            .await
    }

    async fn create_todo(&self, _input: NewTodo) -> Result<TodoItem, ServiceError> {
        Err(adapter_error(
            "learning assignments do not support local todo creation",
        ))
    }

    async fn set_todo_status(
        &self,
        _id: Uuid,
        _status: TodoStatus,
    ) -> Result<TodoItem, ServiceError> {
        Err(adapter_error(
            "learning assignment status is managed by the learning platform",
        ))
    }
}

// This is a deterministic testable boundary made only from RFC 2046
// boundary characters. The actual `aoData` value is a multipart field; it is
// deliberately not encoded into the boundary or confused with a query
// parameter.
const LEARN_FORM_BOUNDARY: &str = "----THYouLearnFormBoundary7ma4YWxkTrZu0gW";
const LEARN_FORM_CONTENT_TYPE: &str =
    "multipart/form-data; boundary=----THYouLearnFormBoundary7ma4YWxkTrZu0gW";

#[derive(Debug, Clone, PartialEq, Eq)]
struct PageListForm {
    ao_data: String,
}

impl PageListForm {
    fn for_course(course_id: &str) -> Result<Self, serde_json::Error> {
        Ok(Self {
            ao_data: serde_json::to_string(&[json!({
                "name": "wlkcid",
                "value": course_id,
            })])?,
        })
    }

    fn multipart_body(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(self.ao_data.len() + 160);
        body.extend_from_slice(b"--");
        body.extend_from_slice(LEARN_FORM_BOUNDARY.as_bytes());
        body.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"aoData\"\r\n\r\n");
        body.extend_from_slice(self.ao_data.as_bytes());
        body.extend_from_slice(b"\r\n--");
        body.extend_from_slice(LEARN_FORM_BOUNDARY.as_bytes());
        body.extend_from_slice(b"--\r\n");
        body
    }
}

/// Collapse exact copies, but never choose one of two conflicting states.
/// A task may move between lists while serial requests are in flight. Keep
/// the unrelated records usable and surface inconsistency explicitly.
fn consistent_homework_records(
    records: Vec<LearnHomeworkRecord>,
) -> (Vec<LearnHomeworkRecord>, usize) {
    let mut positions = HashMap::new();
    let mut unique: Vec<LearnHomeworkRecord> = Vec::new();
    let mut conflicts = HashSet::new();
    for record in records {
        let Some(id) = record
            .student_id
            .as_ref()
            .filter(|id| !id.is_empty())
            .cloned()
        else {
            conflicts.insert(String::new());
            continue;
        };
        match positions.get(&id).copied() {
            Some(index) if unique[index] != record => {
                conflicts.insert(id);
            }
            Some(_) => {}
            None => {
                positions.insert(id, unique.len());
                unique.push(record);
            }
        }
    }
    unique.retain(|record| {
        record
            .student_id
            .as_ref()
            .is_some_and(|id| !conflicts.contains(id))
    });
    (unique, conflicts.len())
}

fn map_homework_record(
    record: LearnHomeworkRecord,
    course_id: Uuid,
    course_title: Option<&str>,
) -> Option<TodoItem> {
    let identity = record
        .student_id
        .as_deref()
        .or(record.base_id.as_deref())?
        .trim();
    if identity.is_empty() {
        return None;
    }
    let title = record.title.as_deref()?.trim();
    if title.is_empty() {
        return None;
    }

    // A domain timestamp is required here.  Using the local clock would make
    // an upstream record look newer than it is and would fabricate data when
    // the response is incomplete.
    let created_at = record
        .created_at
        .or(record.submitted_at)
        .or(record.graded_at)
        // Pending rows in the real Learn lists can omit publication,
        // submission, and grading timestamps. The due dates are still
        // upstream timestamps and keep those rows visible without using the
        // local clock to fabricate a creation time.
        .or(record.due_at)
        .or(record.late_due_at)?;
    let updated_at = record
        .graded_at
        .or(record.submitted_at)
        .or(record.created_at)
        .unwrap_or(created_at);
    let status = record.bucket.status();
    let due_at = record.due_at.or(record.late_due_at);

    Some(TodoItem {
        id: stable_uuid("learn-homework", identity),
        title: title.to_owned(),
        description: course_title.map(|title| format!("课程：{}", title.trim())),
        status,
        priority: priority_for(due_at, status),
        due_at,
        course_id: Some(course_id),
        created_at,
        updated_at,
    })
}

fn priority_for(due_at: Option<DateTime<Utc>>, status: TodoStatus) -> TodoPriority {
    priority_for_at(due_at, status, Utc::now())
}

fn priority_for_at(
    due_at: Option<DateTime<Utc>>,
    status: TodoStatus,
    now: DateTime<Utc>,
) -> TodoPriority {
    if status.is_closed() {
        return TodoPriority::Normal;
    }
    let Some(due_at) = due_at else {
        return TodoPriority::Normal;
    };
    let remaining = due_at.signed_duration_since(now);
    if remaining < chrono::Duration::zero() {
        TodoPriority::Low
    } else if remaining <= chrono::Duration::hours(24) {
        TodoPriority::Urgent
    } else if remaining <= chrono::Duration::days(3) {
        TodoPriority::High
    } else {
        TodoPriority::Normal
    }
}

fn course_domain_id(course: &LearnCourseRecord) -> Uuid {
    let identity = course
        .code()
        .or(course.id())
        .or(course.title())
        .unwrap_or("unknown-course");
    stable_uuid("learn-course", identity)
}

pub(crate) fn stable_uuid(namespace: &str, value: &str) -> Uuid {
    let mut high = 0xcbf29ce484222325_u64;
    let mut low = 0x84222325cb29ce4_u64;
    for byte in namespace.bytes().chain(*b":").chain(value.bytes()) {
        high ^= u64::from(byte);
        high = high.wrapping_mul(0x100000001b3);
        low ^= u64::from(byte).rotate_left(1);
        low = low.wrapping_mul(0x100000001b3);
    }
    Uuid::from_u128((u128::from(high) << 64) | u128::from(low))
}

fn sort_todos(todos: &mut [TodoItem], now: DateTime<Utc>) {
    crate::services::sort_todos(todos, now);
}

fn parse_optional_datetime(
    object: &Map<String, Value>,
    aliases: &[&str],
    index: usize,
    field: &str,
) -> Result<Option<DateTime<Utc>>, LearnTodoParseError> {
    let Some(value) = aliases.iter().find_map(|alias| {
        object
            .iter()
            .find_map(|(key, value)| key.eq_ignore_ascii_case(alias).then_some(value))
    }) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(raw) = scalar_text(Some(value)) else {
        return Err(LearnTodoParseError::InvalidDate {
            index,
            field: field.to_owned(),
            value: value.to_string(),
        });
    };
    if raw.trim().is_empty() {
        return Ok(None);
    }
    parse_learning_datetime(&raw)
        .map(Some)
        .ok_or_else(|| LearnTodoParseError::InvalidDate {
            index,
            field: field.to_owned(),
            value: raw,
        })
}

fn parse_learning_datetime(value: &str) -> Option<DateTime<Utc>> {
    if let Ok(value) = DateTime::parse_from_rfc3339(value) {
        return Some(value.with_timezone(&Utc));
    }
    // The current student list may send a Unix millisecond number, matching
    // the reference client's `new Date(h.jzsj)`. Require exactly thirteen
    // ASCII digits so a seconds value or malformed timestamp is not guessed.
    if value.len() == 13 && value.bytes().all(|byte| byte.is_ascii_digit()) {
        return DateTime::<Utc>::from_timestamp_millis(value.parse::<i64>().ok()?);
    }
    let local_offset = FixedOffset::east_opt(BEIJING_OFFSET_SECONDS)?;
    for format in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S%.f",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
    ] {
        if let Ok(value) = NaiveDateTime::parse_from_str(value, format) {
            return local_offset
                .from_local_datetime(&value)
                .single()
                .map(|value| value.with_timezone(&Utc));
        }
    }
    if let Ok(value) = NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        return value
            .and_hms_opt(0, 0, 0)
            .and_then(|value| local_offset.from_local_datetime(&value).single())
            .map(|value| value.with_timezone(&Utc));
    }
    None
}

fn result_is_success(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|value| value == "success")
}

fn required_scalar(
    object: &Map<String, Value>,
    aliases: &[&str],
    index: usize,
    field: &'static str,
) -> Result<String, LearnTodoParseError> {
    let Some(value) = aliases.iter().find_map(|alias| {
        object
            .iter()
            .find_map(|(key, value)| key.eq_ignore_ascii_case(alias).then_some(value))
    }) else {
        return Err(LearnTodoParseError::MissingField { index, field });
    };
    scalar_text(Some(value))
        .filter(|value| !value.trim().is_empty())
        .ok_or(LearnTodoParseError::InvalidField { index, field })
}

fn optional_scalar(
    object: &Map<String, Value>,
    aliases: &[&str],
    index: usize,
    field: &'static str,
) -> Result<Option<String>, LearnTodoParseError> {
    let Some(value) = aliases.iter().find_map(|alias| {
        object
            .iter()
            .find_map(|(key, value)| key.eq_ignore_ascii_case(alias).then_some(value))
    }) else {
        return Ok(None);
    };
    scalar_text(Some(value))
        .filter(|value| !value.trim().is_empty())
        .map(Some)
        .ok_or(LearnTodoParseError::InvalidField { index, field })
}

fn required_text_scalar(
    object: &Map<String, Value>,
    aliases: &[&str],
    index: usize,
    field: &'static str,
) -> Result<String, LearnTodoParseError> {
    let Some(value) = aliases.iter().find_map(|alias| {
        object
            .iter()
            .find_map(|(key, value)| key.eq_ignore_ascii_case(alias).then_some(value))
    }) else {
        return Err(LearnTodoParseError::MissingField { index, field });
    };
    match value {
        Value::String(value) if !value.trim().is_empty() => {
            Ok(crate::learn_client::decode_learn_html(value.trim()))
        }
        _ => Err(LearnTodoParseError::InvalidField { index, field }),
    }
}

fn scalar_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(value) => Some(value.trim().to_owned()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn map_learn_client_error(error: LearnClientError) -> ServiceError {
    if matches!(&error, LearnClientError::SessionExpired)
        || matches!(
            &error,
            LearnClientError::Transport(TransportError::DecodeBody { message })
                if message.contains("login page")
        )
    {
        return ServiceError::SessionExpired {
            service: ServiceId::Learn,
        };
    }
    adapter_error(format!("learning todo client failed: {error}"))
}

fn adapter_error(message: impl Into<String>) -> ServiceError {
    ServiceError::Adapter {
        message: message.into(),
    }
}

fn validate_homework_course_id(course_id: &str) -> Result<(), ServiceError> {
    if course_id.trim().is_empty() || course_id.chars().any(char::is_control) {
        return Err(adapter_error("learning assignment course id is invalid"));
    }
    Ok(())
}

fn query_matches_exactly(url: &Url, expected: &[(&str, &str)]) -> bool {
    let actual = url.query_pairs().collect::<Vec<_>>();
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|((name, value), (expected_name, expected_value))| {
                name == *expected_name && value == *expected_value
            })
}

fn classify_learn_client_error(error: &LearnClientError) -> CampusTodoFailureKind {
    match error {
        LearnClientError::SessionExpired => CampusTodoFailureKind::SessionExpired,
        LearnClientError::UnexpectedOrigin
        | LearnClientError::UnexpectedPath
        | LearnClientError::UnexpectedQuery => CampusTodoFailureKind::RouteDrift,
        LearnClientError::Transport(TransportError::HttpStatus { .. }) => {
            CampusTodoFailureKind::HttpStatus
        }
        LearnClientError::Transport(TransportError::Request(_))
        | LearnClientError::Transport(TransportError::Decode(_)) => {
            CampusTodoFailureKind::Transport
        }
        LearnClientError::CourseJson(error) => match error {
            crate::learn_client::CourseJsonError::BusinessFailure { .. } => {
                CampusTodoFailureKind::BusinessFailure
            }
            _ => CampusTodoFailureKind::MalformedResponse,
        },
        _ => CampusTodoFailureKind::MalformedResponse,
    }
}

fn homework_provider_name(bucket: HomeworkBucket) -> &'static str {
    match bucket {
        HomeworkBucket::Pending => "learn_homework_pending",
        HomeworkBucket::Submitted => "learn_homework_submitted",
        HomeworkBucket::Graded => "learn_homework_graded",
    }
}

fn provider_error_to_service(error: LearnTodoProviderError) -> ServiceError {
    match error.kind {
        CampusTodoFailureKind::SessionExpired => ServiceError::SessionExpired {
            service: ServiceId::Learn,
        },
        kind => adapter_error(format!("learning todo provider failed: {kind}")),
    }
}

fn provider_failures_to_service(failures: &[CampusTodoProviderFailure]) -> ServiceError {
    let kinds = failures
        .iter()
        .map(|failure| failure.kind.to_string())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(",");
    adapter_error(format!(
        "learning todo providers failed: {} ({kinds})",
        failures.len()
    ))
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, TimeZone, Utc};
    use uuid::Uuid;

    use super::{
        HomeworkBucket, LearnHomeworkRecord, map_homework_record, priority_for_at, sort_todos,
    };
    use crate::domain::{TodoItem, TodoPriority, TodoStatus};

    #[test]
    fn priority_for_downgrades_expired_homework_to_low() {
        let now = Utc.with_ymd_and_hms(2026, 4, 12, 12, 0, 0).unwrap();

        assert_eq!(
            priority_for_at(Some(now - Duration::days(60)), TodoStatus::Pending, now),
            TodoPriority::Low
        );
        assert_eq!(
            priority_for_at(Some(now - Duration::seconds(1)), TodoStatus::Pending, now),
            TodoPriority::Low
        );
        assert_eq!(
            priority_for_at(Some(now), TodoStatus::Pending, now),
            TodoPriority::Urgent
        );
        assert_eq!(
            priority_for_at(Some(now + Duration::hours(24)), TodoStatus::Pending, now),
            TodoPriority::Urgent
        );
        assert_eq!(
            priority_for_at(Some(now + Duration::hours(48)), TodoStatus::Pending, now),
            TodoPriority::High
        );
        assert_eq!(
            priority_for_at(Some(now + Duration::days(3)), TodoStatus::Pending, now),
            TodoPriority::High
        );
        assert_eq!(
            priority_for_at(Some(now + Duration::days(7)), TodoStatus::Pending, now),
            TodoPriority::Normal
        );
        assert_eq!(
            priority_for_at(None, TodoStatus::Pending, now),
            TodoPriority::Normal
        );
        assert_eq!(
            priority_for_at(Some(now - Duration::days(5)), TodoStatus::Completed, now),
            TodoPriority::Normal
        );
    }

    #[test]
    fn expired_homework_from_months_ago_sorts_after_upcoming_deadlines() {
        let now = Utc::now();
        let course_id = Uuid::new_v4();

        let make_record = |id: &str, title: &str, due_at: chrono::DateTime<Utc>| {
            LearnHomeworkRecord {
                student_id: Some(id.to_owned()),
                base_id: None,
                title: Some(title.to_owned()),
                due_at: Some(due_at),
                late_due_at: None,
                submitted_at: None,
                graded_at: None,
                created_at: Some(due_at - Duration::days(7)),
                bucket: HomeworkBucket::Pending,
                grade: None,
                grade_level: None,
                grader_name: None,
                grade_content: None,
                is_late_submission: false,
            }
        };

        let expired_old = map_homework_record(
            make_record("hw-old", "Expired 2 months ago", now - Duration::days(60)),
            course_id,
            Some("Algorithms"),
        )
        .expect("expired record should map");
        let expired_recent = map_homework_record(
            make_record("hw-recent", "Expired 2 days ago", now - Duration::days(2)),
            course_id,
            Some("Algorithms"),
        )
        .expect("recent expired record should map");
        let due_next_week = map_homework_record(
            make_record("hw-week", "Due next week", now + Duration::days(7)),
            course_id,
            Some("Algorithms"),
        )
        .expect("next-week record should map");
        let due_in_24h = map_homework_record(
            make_record("hw-24h", "Due in 12 hours", now + Duration::hours(12)),
            course_id,
            Some("Algorithms"),
        )
        .expect("24h record should map");

        assert_ne!(expired_old.priority, TodoPriority::Urgent);
        assert_eq!(expired_old.priority, TodoPriority::Low);
        assert_eq!(expired_recent.priority, TodoPriority::Low);
        assert_eq!(due_in_24h.priority, TodoPriority::Urgent);
        assert_eq!(due_next_week.priority, TodoPriority::Normal);

        let mut todos: Vec<TodoItem> =
            vec![expired_old, due_next_week, expired_recent, due_in_24h];
        sort_todos(&mut todos, now);

        let titles = todos
            .iter()
            .map(|todo| todo.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            titles,
            vec![
                "Due in 12 hours",
                "Due next week",
                "Expired 2 days ago",
                "Expired 2 months ago",
            ]
        );
    }

    #[test]
    fn submitted_ungraded_homework_maps_to_completed_todo() {
        let now = Utc::now();
        let course_id = Uuid::new_v4();

        let past_due_submitted = map_homework_record(
            LearnHomeworkRecord {
                student_id: Some("hw-sub-past".to_owned()),
                base_id: None,
                title: Some("第六次书面作业".to_owned()),
                due_at: Some(now - Duration::days(2)),
                late_due_at: None,
                submitted_at: Some(now - Duration::days(3)),
                graded_at: None,
                created_at: Some(now - Duration::days(10)),
                bucket: HomeworkBucket::Submitted,
                grade: None,
                grade_level: None,
                grader_name: None,
                grade_content: None,
                is_late_submission: false,
            },
            course_id,
            Some("工程硕士数学"),
        )
        .expect("submitted past-due record should map");

        assert_eq!(past_due_submitted.status, TodoStatus::Completed);
        assert!(past_due_submitted.status.is_closed());
        assert_eq!(past_due_submitted.priority, TodoPriority::Normal);

        let future_due_submitted = map_homework_record(
            LearnHomeworkRecord {
                student_id: Some("hw-sub-future".to_owned()),
                base_id: None,
                title: Some("提前提交的作业".to_owned()),
                due_at: Some(now + Duration::days(2)),
                late_due_at: None,
                submitted_at: Some(now - Duration::hours(1)),
                graded_at: None,
                created_at: Some(now - Duration::days(5)),
                bucket: HomeworkBucket::Submitted,
                grade: None,
                grade_level: None,
                grader_name: None,
                grade_content: None,
                is_late_submission: false,
            },
            course_id,
            Some("工程硕士数学"),
        )
        .expect("submitted future-due record should map");

        assert_eq!(future_due_submitted.status, TodoStatus::Completed);
        assert!(future_due_submitted.status.is_closed());
        assert_eq!(future_due_submitted.priority, TodoPriority::Normal);

        let graded = map_homework_record(
            LearnHomeworkRecord {
                student_id: Some("hw-graded".to_owned()),
                base_id: None,
                title: Some("已批改作业".to_owned()),
                due_at: Some(now - Duration::days(14)),
                late_due_at: None,
                submitted_at: Some(now - Duration::days(15)),
                graded_at: Some(now - Duration::days(10)),
                created_at: Some(now - Duration::days(21)),
                bucket: HomeworkBucket::Graded,
                grade: Some(95.0),
                grade_level: None,
                grader_name: Some("张老师".to_owned()),
                grade_content: Some("完成得很好".to_owned()),
                is_late_submission: false,
            },
            course_id,
            Some("工程硕士数学"),
        )
        .expect("graded record should map");

        assert_eq!(graded.status, TodoStatus::Completed);
        assert!(graded.status.is_closed());

        let pending = map_homework_record(
            LearnHomeworkRecord {
                student_id: Some("hw-pending".to_owned()),
                base_id: None,
                title: Some("未交作业".to_owned()),
                due_at: Some(now - Duration::days(1)),
                late_due_at: None,
                submitted_at: None,
                graded_at: None,
                created_at: Some(now - Duration::days(7)),
                bucket: HomeworkBucket::Pending,
                grade: None,
                grade_level: None,
                grader_name: None,
                grade_content: None,
                is_late_submission: false,
            },
            course_id,
            Some("工程硕士数学"),
        )
        .expect("pending record should map");

        assert_eq!(pending.status, TodoStatus::Pending);
        assert!(!pending.status.is_closed());
    }

    #[test]
    fn parse_homework_record_extracts_numeric_and_level_grades_and_comments() {
        use super::parse_homework_record;
        use serde_json::json;
        let numeric_row = json!({
            "wlkcid": "course-1",
            "xszyid": "xs-1",
            "zyid": "zy-1",
            "bt": "Lab 1",
            "jzsj": 1_760_000_000_000_i64,
            "scsj": 1_759_900_000_000_i64,
            "pysj": 1_760_100_000_000_i64,
            "cj": 96.5,
            "jsm": "王老师",
            "pynr": "<p>思路清晰，推导严谨。</p>",
            "sfqj": "0"
        });
        let parsed = super::parse_homework_record(&numeric_row, 0, HomeworkBucket::Graded, Some("course-1"))
            .expect("numeric graded row should parse");
        assert_eq!(parsed.grade, Some(96.5));
        assert_eq!(parsed.grade_level, None);
        assert_eq!(parsed.grader_name.as_deref(), Some("王老师"));
        assert_eq!(parsed.grade_content.as_deref(), Some("思路清晰，推导严谨。"));
        assert!(!parsed.is_late_submission);

        let level_row = json!({
            "wlkcid": "course-1",
            "xszyid": "xs-2",
            "zyid": "zy-2",
            "bt": "Lab 2",
            "jzsj": 1_760_000_000_000_i64,
            "cj": -99,
            "jsm": "李助教",
            "py": "优秀",
            "sfqj": "1"
        });
        let parsed_level =
            super::parse_homework_record(&level_row, 1, HomeworkBucket::Graded, Some("course-1"))
                .expect("negative-code level graded row should parse");
        assert_eq!(parsed_level.grade, None);
        assert_eq!(parsed_level.grade_level.as_deref(), Some("A+"));
        assert_eq!(parsed_level.grader_name.as_deref(), Some("李助教"));
        assert_eq!(parsed_level.grade_content.as_deref(), Some("优秀"));
        assert!(parsed_level.is_late_submission);

        let checked_row = json!({
            "wlkcid": "course-1",
            "xszyid": "xs-3",
            "bt": "Lab 3",
            "jzsj": 1_760_000_000_000_i64,
            "cj": -100
        });
        let parsed_checked =
            super::parse_homework_record(&checked_row, 2, HomeworkBucket::Graded, Some("course-1"))
                .expect("checked row should parse");
        assert_eq!(parsed_checked.grade, None);
        assert_eq!(parsed_checked.grade_level.as_deref(), Some("已阅"));
    }
}
