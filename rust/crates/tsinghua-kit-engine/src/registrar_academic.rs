//! Read-only academic-grade profile and parser for the Registrar service.
//!
//! This module deliberately stops at a request plan and a typed HTML parser.
//! It does not own the ALL_ZHJW ticket exchange, cookies, authentication, or
//! HTTP transport.  A later integration can attach [`RegistrarGradesRequest`]
//! to the existing Registrar session without exposing those credentials to a
//! caller that only needs grade data.
//!
//! The profile is based on the locally audited Registrar report route:
//! `/cj.cjCjbAll.do`.  Undergraduate and graduate reports use different `m`
//! values and different table column offsets. Reference getCheerioText uses
//! raw DOM child positions (including whitespace), whereas this parser extracts
//! td/th elements. Each supported element layout is verified by its header.

#[path = "registrar_grade_grid.rs"]
mod grade_grid;

use crate::protocol::AcademicStage;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The read-only Registrar report endpoint observed in the local reference
/// audit.  The base host is intentionally owned by the existing Registrar
/// client; this module exposes only a path.
pub const GRADES_PATH: &str = "/cj.cjCjbAll.do";

const REPORT_TYPE_PARAMETER: &str = "cjdlx";
const REPORT_TYPE_VALUE: &str = "zw";

/// Undergraduate report selector used by the Registrar's `flag=diN` query
/// parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UndergraduateReportKind {
    /// The first-degree report (`flag=di1`).
    FirstDegree,
    /// The second-degree report (`flag=di2`).
    SecondDegree,
    /// The minor report (`flag=di3`).
    Minor,
}

impl UndergraduateReportKind {
    const fn wire_flag(self) -> &'static str {
        match self {
            Self::FirstDegree => "di1",
            Self::SecondDegree => "di2",
            Self::Minor => "di3",
        }
    }
}

/// Errors caused by combining a stage with an incompatible report selector.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RegistrarGradesProfileError {
    #[error("an undergraduate profile must select a report kind")]
    MissingUndergraduateReportKind,

    #[error("a graduate profile cannot select an undergraduate report kind")]
    GraduateReportKind,
}

/// Stable, transport-free profile for one Registrar grade report.
///
/// Use [`Self::undergraduate`] or [`Self::graduate`] to construct a valid
/// profile.  The fields remain private so a future integration can keep the
/// stage and query shape consistent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrarGradesProfile {
    stage: AcademicStage,
    undergraduate_report: Option<UndergraduateReportKind>,
}

impl RegistrarGradesProfile {
    /// Creates a first-degree, second-degree, or minor undergraduate profile.
    pub const fn undergraduate(report: UndergraduateReportKind) -> Self {
        Self {
            stage: AcademicStage::Undergraduate,
            undergraduate_report: Some(report),
        }
    }

    /// Creates the graduate report profile.
    pub const fn graduate() -> Self {
        Self {
            stage: AcademicStage::Graduate,
            undergraduate_report: None,
        }
    }

    /// Creates a profile from stable domain values and validates their
    /// combination.  This is useful when the values came from serialized
    /// configuration rather than one of the constructors above.
    pub const fn for_stage(
        stage: AcademicStage,
        undergraduate_report: Option<UndergraduateReportKind>,
    ) -> Result<Self, RegistrarGradesProfileError> {
        match (stage, undergraduate_report) {
            (AcademicStage::Undergraduate, Some(report)) => Ok(Self {
                stage,
                undergraduate_report: Some(report),
            }),
            (AcademicStage::Undergraduate, None) => {
                Err(RegistrarGradesProfileError::MissingUndergraduateReportKind)
            }
            (AcademicStage::Graduate, Some(_)) => {
                Err(RegistrarGradesProfileError::GraduateReportKind)
            }
            (AcademicStage::Graduate, None) => Ok(Self {
                stage,
                undergraduate_report: None,
            }),
        }
    }

    pub const fn stage(self) -> AcademicStage {
        self.stage
    }

    pub const fn undergraduate_report(self) -> Option<UndergraduateReportKind> {
        self.undergraduate_report
    }

    const fn method(self) -> &'static str {
        match self.stage {
            AcademicStage::Undergraduate => "bks_cjdcx",
            AcademicStage::Graduate => "yjs_cjdcx",
        }
    }

    /// Grade permission is distinct from the teaching-calendar menu. This
    /// selector is used only if the actual report requires its own handoff.
    pub(crate) const fn roaming_selector(self) -> &'static str {
        match self.stage {
            AcademicStage::Undergraduate => "B7EF0ADF9406335AD7905B30CD7B49B1",
            AcademicStage::Graduate => "E35232808C08C8C5F199F13BF6B7F5D0",
        }
    }

    fn validate(self) -> Result<(), RegistrarGradesProfileError> {
        match (self.stage, self.undergraduate_report) {
            (AcademicStage::Undergraduate, Some(_)) | (AcademicStage::Graduate, None) => Ok(()),
            (AcademicStage::Undergraduate, None) => {
                Err(RegistrarGradesProfileError::MissingUndergraduateReportKind)
            }
            (AcademicStage::Graduate, Some(_)) => {
                Err(RegistrarGradesProfileError::GraduateReportKind)
            }
        }
    }

    /// Builds the deterministic GET plan for this report.
    ///
    /// The plan contains only the endpoint path and non-secret query values.
    /// The caller must execute it with the existing authenticated Registrar
    /// Cookie session.
    pub fn request(self) -> Result<RegistrarGradesRequest, RegistrarGradesProfileError> {
        self.validate()?;

        let mut query = vec![
            RegistrarQueryParameter {
                name: "m".to_owned(),
                value: self.method().to_owned(),
            },
            RegistrarQueryParameter {
                name: REPORT_TYPE_PARAMETER.to_owned(),
                value: REPORT_TYPE_VALUE.to_owned(),
            },
        ];
        if let Some(report) = self.undergraduate_report {
            query.push(RegistrarQueryParameter {
                name: "flag".to_owned(),
                value: report.wire_flag().to_owned(),
            });
        }

        Ok(RegistrarGradesRequest {
            method: RegistrarRequestMethod::Get,
            path: GRADES_PATH.to_owned(),
            query,
            authentication: RegistrarGradesAuthentication::ExistingRegistrarSession,
        })
    }

    /// Parses one response using the stage-specific table layout.
    pub fn parse_html(self, body: &str) -> Result<RegistrarGradeReport, RegistrarGradesParseError> {
        self.validate()?;
        parse_grades_html(self, body)
    }
}

/// HTTP method exposed by a read-only Registrar request plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum RegistrarRequestMethod {
    Get,
}

/// Authentication boundary for the grades request.
///
/// The value is intentionally a capability marker.  It does not contain the
/// ticket, Cookie, CSRF token, or any other session material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrarGradesAuthentication {
    ExistingRegistrarSession,
}

/// One deterministic query parameter in a Registrar request plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrarQueryParameter {
    pub name: String,
    pub value: String,
}

/// A read-only request plan ready for later use by the existing Registrar
/// transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrarGradesRequest {
    pub method: RegistrarRequestMethod,
    pub path: String,
    pub query: Vec<RegistrarQueryParameter>,
    pub authentication: RegistrarGradesAuthentication,
}

/// A normalized report returned by [`RegistrarGradesProfile::parse_html`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistrarGradeReport {
    pub stage: AcademicStage,
    pub undergraduate_report: Option<UndergraduateReportKind>,
    pub courses: Vec<RegistrarCourseGrade>,
}

/// Stable course-grade DTO independent of the Registrar table layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistrarCourseGrade {
    pub course_name: String,
    pub credit: f64,
    pub grade: String,
    pub grade_point: Option<f64>,
    pub semester: String,
}

/// The field represented by a required table cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistrarGradeField {
    CourseName,
    Credit,
    Grade,
    GradePoint,
    Semester,
}

impl std::fmt::Display for RegistrarGradeField {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::CourseName => "course name",
            Self::Credit => "credit",
            Self::Grade => "grade",
            Self::GradePoint => "grade point",
            Self::Semester => "semester",
        })
    }
}

/// Strict parser failures for an HTML grade report.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RegistrarGradesParseError {
    #[error(transparent)]
    InvalidProfile(#[from] RegistrarGradesProfileError),

    #[error("the Registrar grade response is empty")]
    EmptyResponse,

    #[error("the Registrar session appears to have expired")]
    SessionExpired,

    #[error("the Registrar grade table is missing")]
    MissingGradeTable,

    #[error("the Registrar grade response returned a business failure: {message}")]
    BusinessFailure { message: String },

    #[error("the Registrar grade table has no header row")]
    MissingHeaderRow,

    #[error("the Registrar grade table header at column {column} is not {expected:?}")]
    InvalidHeader {
        column: usize,
        expected: &'static str,
    },

    #[error("grade row {row} has {actual} cells; at least {expected} are required")]
    WrongColumnCount {
        row: usize,
        actual: usize,
        expected: usize,
    },

    #[error("grade row {row} has an empty {field}")]
    EmptyField {
        row: usize,
        field: RegistrarGradeField,
    },

    #[error("grade row {row} has an invalid {field}: {value}")]
    InvalidNumber {
        row: usize,
        field: RegistrarGradeField,
        value: String,
    },

    #[error("the Registrar grade table is malformed: {context}")]
    MalformedHtml { context: &'static str },
}

#[derive(Debug, Clone, Copy)]
struct GradeColumnLayout {
    course_code: usize,
    course_name: usize,
    credit: usize,
    grade: usize,
    grade_point: usize,
    semester: usize,
    width: usize,
    reference_semester_position: bool,
}

/// Parses the known Registrar HTML table into stable course-grade records.
///
/// The parser considers tables whose opening tag has `cellspacing="1"` (or an
/// equivalent unquoted/single-quoted value). A unique semantic header binds
/// every required field after bounded rowspan/colspan expansion. Title rows,
/// extra context columns and whitespace never change those field bindings.
pub fn parse_grades_html(
    profile: RegistrarGradesProfile,
    body: &str,
) -> Result<RegistrarGradeReport, RegistrarGradesParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        profile.validate()?;
        if body.len() > 8 * 1024 * 1024 {
            return Err(RegistrarGradesParseError::MalformedHtml {
                context: "grade response size limit",
            });
        }
        if body.trim().is_empty() {
            return Err(RegistrarGradesParseError::EmptyResponse);
        }

        // Login and timeout templates are often malformed, and some contain a
        // decorative table. Classify them before table discovery so a dead
        // session cannot be reported as a missing or malformed grade table.
        if looks_like_expired_session(body) {
            return Err(RegistrarGradesParseError::SessionExpired);
        }
        if let Some(message) = grade_business_failure_reason(body) {
            return Err(RegistrarGradesParseError::BusinessFailure { message });
        }

        let tables = find_grade_tables(body)
            .map_err(|context| RegistrarGradesParseError::MalformedHtml { context })?;

        let mut selected = None;
        let mut best_failure = None;
        let mut candidate_bytes = 0usize;
        for (index, table) in tables.into_iter().enumerate() {
            candidate_bytes = candidate_bytes.saturating_add(table.len());
            if candidate_bytes > 16 * 1024 * 1024 {
                return Err(RegistrarGradesParseError::MalformedHtml {
                    context: "grade response size limit",
                });
            }
            match grade_grid::read(table, profile.stage, index) {
                Ok(parsed) => {
                    if selected.is_some() {
                        return Err(RegistrarGradesParseError::MalformedHtml {
                            context: "multiple grade reports",
                        });
                    }
                    selected = Some(parsed);
                }
                Err(failure) => {
                    if best_failure
                        .as_ref()
                        .is_none_or(|old: &grade_grid::TableFailure| {
                            failure.confidence > old.confidence
                        })
                    {
                        best_failure = Some(failure);
                    }
                }
            }
        }
        let parsed = match selected {
            Some(parsed) => parsed,
            None => {
                return Err(best_failure
                    .map(|f| f.error)
                    .unwrap_or(RegistrarGradesParseError::MissingGradeTable));
            }
        };
        // A second schema-bearing malformed report is not harmless decoration.
        if best_failure.is_some_and(|failure| failure.confidence >= 5) {
            return Err(RegistrarGradesParseError::MalformedHtml {
                context: "ambiguous grade report containers",
            });
        }
        let layout = parsed.layout;
        let mut courses = Vec::with_capacity(parsed.rows.len());
        for (row_index, row) in parsed.rows {
            let course_name = required_text(
                row_index,
                RegistrarGradeField::CourseName,
                &row[layout.course_name],
            )?;
            let credit_text =
                required_text(row_index, RegistrarGradeField::Credit, &row[layout.credit])?;
            let credit = parse_number(row_index, RegistrarGradeField::Credit, &credit_text)?;
            if credit <= 0.0 {
                return Err(RegistrarGradesParseError::InvalidNumber {
                    row: row_index,
                    field: RegistrarGradeField::Credit,
                    value: credit_text,
                });
            }

            let grade = required_text(row_index, RegistrarGradeField::Grade, &row[layout.grade])?;
            let grade = normalize_grade(&grade);

            let grade_point_text = normalize_text(&row[layout.grade_point]);
            let grade_point =
                if grade_point_text.is_empty() || missing_grade_point_marker(&grade_point_text) {
                    None
                } else {
                    let parsed = parse_number(
                        row_index,
                        RegistrarGradeField::GradePoint,
                        &grade_point_text,
                    )?;
                    if !parsed.is_finite() || parsed < 0.0 {
                        return Err(RegistrarGradesParseError::InvalidNumber {
                            row: row_index,
                            field: RegistrarGradeField::GradePoint,
                            value: grade_point_text,
                        });
                    }
                    Some(parsed)
                };

            let semester = required_text(
                row_index,
                RegistrarGradeField::Semester,
                &row[layout.semester],
            )?;

            courses.push(RegistrarCourseGrade {
                course_name,
                credit,
                grade,
                grade_point,
                semester: normalize_semester(&semester),
            });
        }

        Ok(RegistrarGradeReport {
            stage: profile.stage,
            undergraduate_report: profile.undergraduate_report,
            courses,
        })
    })
}

fn missing_grade_point_marker(value: &str) -> bool {
    matches!(
        value.to_ascii_uppercase().as_str(),
        "-" | "—" | "–" | "－" | "N/A" | "NA" | "N.A."
    )
}

fn required_text(
    row: usize,
    field: RegistrarGradeField,
    value: &str,
) -> Result<String, RegistrarGradesParseError> {
    let value = normalize_text(value);
    if value.is_empty() {
        return Err(RegistrarGradesParseError::EmptyField { row, field });
    }
    Ok(value)
}

fn parse_number(
    row: usize,
    field: RegistrarGradeField,
    value: &str,
) -> Result<f64, RegistrarGradesParseError> {
    if value.is_empty()
        || !value.chars().any(|character| character.is_ascii_digit())
        || value
            .chars()
            .any(|character| !character.is_ascii_digit() && character != '.')
        || value.matches('.').count() > 1
    {
        tracing::warn!(
            target: "tsinghua_kit::api",
            event = "registrar_grade_structure",
            service = "registrar",
            business_stage = "registrar_grade_data",
            reason = "registrar_grade_number",
            grade_field = grade_field_key(field),
            grade_value_shape = grade_value_shape(value),
            row_index = row as u64,
        );
        return Err(RegistrarGradesParseError::InvalidNumber {
            row,
            field,
            value: value.to_owned(),
        });
    }

    let parsed = value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or_else(|| RegistrarGradesParseError::InvalidNumber {
            row,
            field,
            value: value.to_owned(),
        })?;
    Ok(parsed)
}

fn grade_field_key(field: RegistrarGradeField) -> &'static str {
    match field {
        RegistrarGradeField::CourseName => "course_name",
        RegistrarGradeField::Credit => "credit",
        RegistrarGradeField::Grade => "grade",
        RegistrarGradeField::GradePoint => "grade_point",
        RegistrarGradeField::Semester => "semester",
    }
}

fn grade_value_shape(value: &str) -> &'static str {
    if value.is_empty() {
        return "empty";
    }
    if value.chars().all(|character| character.is_ascii()) {
        let letters = value
            .chars()
            .any(|character| character.is_ascii_alphabetic());
        let digits = value.chars().any(|character| character.is_ascii_digit());
        let punctuation = value
            .chars()
            .any(|character| character.is_ascii_punctuation());
        let whitespace = value
            .chars()
            .any(|character| character.is_ascii_whitespace());
        return match (letters, digits, punctuation, whitespace) {
            (true, true, true, _) => "ascii_letters_digits_punctuation",
            (true, true, false, _) => "ascii_letters_digits",
            (true, false, true, _) => "ascii_letters_punctuation",
            (true, false, false, true) => "ascii_letters_space",
            (true, false, false, false) => "ascii_letters",
            (false, true, _, _) => "ascii_numeric_other",
            (false, false, true, _) => "ascii_punctuation",
            _ => "ascii_other",
        };
    }
    if value.chars().all(|character| !character.is_ascii()) {
        return "unicode";
    }
    "mixed_unicode"
}

fn normalize_grade(value: &str) -> String {
    let value = normalize_text(value);
    if value.is_ascii() {
        value.to_ascii_uppercase()
    } else {
        value
    }
}

fn normalize_semester(value: &str) -> String {
    let value =
        normalize_text(value).replace(['－', '‐', '‑', '‒', '–', '—', '﹘', '﹣', '－'], "-");
    if value.contains('-') {
        value
            .split('-')
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("-")
    } else {
        value
    }
}

fn normalize_text(value: &str) -> String {
    let mut result = String::new();
    let mut pending_space = false;
    for character in value.chars() {
        if character.is_whitespace() || character == '\u{a0}' {
            pending_space = !result.is_empty();
            continue;
        }
        if pending_space {
            result.push(' ');
            pending_space = false;
        }
        result.push(character);
    }
    result.trim().to_owned()
}

fn looks_like_expired_session(body: &str) -> bool {
    // Share the client's explicit login evidence. WebVPN script references,
    // SSO course names and hidden JavaScript strings do not prove expiration.
    crate::registrar_client::looks_like_login_page(body)
}

fn grade_business_failure_reason(body: &str) -> Option<String> {
    let document = scraper::Html::parse_document(body);
    let lower = document
        .root_element()
        .descendants()
        .filter_map(|node| {
            let text = node.value().as_text()?;
            let hidden = node
                .ancestors()
                .filter_map(|parent| parent.value().as_element())
                .any(|element| {
                    matches!(element.name(), "script" | "style" | "template" | "noscript")
                        || element.attr("hidden").is_some()
                });
            (!hidden).then(|| text.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    [
        ("查询失败", "upstream grade query failed"),
        ("系统错误", "upstream grade system error"),
        ("系统异常", "upstream grade system exception"),
        ("无权访问", "upstream grade access denied"),
        ("没有权限", "upstream grade access denied"),
        ("service unavailable", "upstream grade service unavailable"),
        ("服务不可用", "upstream grade service unavailable"),
        ("暂时不可用", "upstream grade service unavailable"),
        ("网络失败", "upstream grade network failure"),
        ("请求失败", "upstream grade request failed"),
        ("internal server error", "upstream grade server error"),
        ("permission denied", "upstream grade access denied"),
        ("access denied", "upstream grade access denied"),
    ]
    .into_iter()
    .find_map(|(marker, message)| lower.contains(marker).then(|| message.to_owned()))
}

#[derive(Debug, Clone, Copy)]
struct TagSpan {
    start: usize,
    end: usize,
}

fn find_grade_tables(body: &str) -> Result<Vec<&str>, &'static str> {
    // Balance containers instead of pairing an outer layout table with the
    // first inner closing tag. Candidates keep their own rows; nested
    // layout tables cannot supply another table's required header fields.
    let mut tables = Vec::new();
    let mut stack: Vec<(usize, bool, bool)> = Vec::new();
    let mut cursor = 0;
    let mut seen = 0usize;
    while let Some(relative) = body[cursor..].find('<') {
        let start = cursor + relative;
        if body[start..].starts_with("<!--") {
            let end = body[start + 4..].find("-->").ok_or("unclosed comment")?;
            cursor = start + 4 + end + 3;
            continue;
        }
        let end = find_tag_end(body, start).ok_or("unclosed table")?;
        let tag = &body[start..end];
        let name = tag_name(tag).unwrap_or_default().to_ascii_lowercase();
        let closing = tag[1..].trim_start().starts_with('/');
        if !closing && matches!(name.as_str(), "script" | "style" | "template" | "noscript") {
            cursor = find_close_tag(body, &name, end)
                .ok_or("unclosed inert element")?
                .end;
            continue;
        }
        cursor = end;
        if name != "table" {
            continue;
        }
        if closing {
            let (begin, matched, _nested) = stack.pop().ok_or("unexpected table close")?;
            if matched {
                tables.push(&body[begin..start]);
            }
        } else {
            seen += 1;
            if seen > 256 || stack.len() >= 64 {
                return Err("table nesting limit");
            }
            if let Some(parent) = stack.last_mut() {
                parent.2 = true;
            }
            let matched = attribute_value(tag, "cellspacing")
                .is_some_and(|value| normalize_text(&value) == "1");
            stack.push((end, matched, false));
        }
    }
    if !stack.is_empty() {
        return Err("unclosed table");
    }
    Ok(tables)
}

fn find_open_tag(input: &str, wanted: &str, from: usize) -> Option<TagSpan> {
    let mut cursor = from;
    while cursor < input.len() {
        let relative = input[cursor..].find('<')?;
        let start = cursor + relative;
        let mut name_start = start + 1;
        while name_start < input.len() && input.as_bytes()[name_start].is_ascii_whitespace() {
            name_start += 1;
        }
        if name_start >= input.len() || matches!(input.as_bytes()[name_start], b'/' | b'!' | b'?') {
            cursor = start + 1;
            continue;
        }
        let name_end = ascii_name_end(input, name_start);
        if name_end > name_start
            && input[name_start..name_end].eq_ignore_ascii_case(wanted)
            && tag_name_boundary(input, name_end)
        {
            let end = find_tag_end(input, start)?;
            return Some(TagSpan { start, end });
        }
        cursor = start + 1;
    }
    None
}

fn find_close_tag(input: &str, wanted: &str, from: usize) -> Option<TagSpan> {
    let mut cursor = from;
    while cursor < input.len() {
        let relative = input[cursor..].find("</")?;
        let start = cursor + relative;
        let name_start = start + 2;
        let name_end = ascii_name_end(input, name_start);
        if name_end > name_start
            && input[name_start..name_end].eq_ignore_ascii_case(wanted)
            && tag_name_boundary(input, name_end)
        {
            let end = find_tag_end(input, start)?;
            return Some(TagSpan { start, end });
        }
        cursor = start + 2;
    }
    None
}

fn ascii_name_end(input: &str, start: usize) -> usize {
    let mut end = start;
    while end < input.len() {
        let character = input.as_bytes()[end];
        if character.is_ascii_alphanumeric()
            || character == b':'
            || character == b'_'
            || character == b'-'
        {
            end += 1;
        } else {
            break;
        }
    }
    end
}

fn tag_name_boundary(input: &str, position: usize) -> bool {
    position >= input.len()
        || input.as_bytes()[position].is_ascii_whitespace()
        || matches!(input.as_bytes()[position], b'>' | b'/')
}

fn find_tag_end(input: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    let mut after_equals = false;
    for (offset, character) in input.as_bytes()[start..].iter().copied().enumerate() {
        match (quote, character) {
            (Some(expected), value) if value == expected => quote = None,
            // A quote opens an attribute value only directly after `=`.  A stray
            // quote (as in the deployed `style="color:#8b0000;""`) is an
            // attribute name, not the start of a value that runs to the next
            // quote in the page.
            (None, b'\'' | b'"') if after_equals => quote = Some(character),
            (None, b'>') => return Some(start + offset + 1),
            _ => {}
        }
        if !character.is_ascii_whitespace() {
            after_equals = character == b'=';
        }
    }
    None
}

fn tag_name(tag: &str) -> Option<&str> {
    let mut start = 1;
    while start < tag.len() && tag.as_bytes()[start].is_ascii_whitespace() {
        start += 1;
    }
    if start < tag.len() && tag.as_bytes()[start] == b'/' {
        start += 1;
    }
    let end = ascii_name_end(tag, start);
    (end > start).then(|| &tag[start..end])
}

fn attribute_value(tag: &str, wanted: &str) -> Option<String> {
    let mut cursor = 1;
    while cursor < tag.len() && tag.as_bytes()[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    cursor = ascii_name_end(tag, cursor);
    while cursor < tag.len() {
        while cursor < tag.len()
            && (tag.as_bytes()[cursor].is_ascii_whitespace()
                || matches!(tag.as_bytes()[cursor], b'/' | b'>'))
        {
            cursor += 1;
        }
        if cursor >= tag.len() || tag.as_bytes()[cursor] == b'>' {
            break;
        }
        let name_start = cursor;
        let name_end = ascii_name_end(tag, name_start);
        if name_end == name_start {
            cursor += 1;
            continue;
        }
        cursor = name_end;
        while cursor < tag.len() && tag.as_bytes()[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= tag.len() || tag.as_bytes()[cursor] != b'=' {
            continue;
        }
        cursor += 1;
        while cursor < tag.len() && tag.as_bytes()[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        let value = if cursor < tag.len() && matches!(tag.as_bytes()[cursor], b'\'' | b'"') {
            let quote = tag.as_bytes()[cursor];
            cursor += 1;
            let value_start = cursor;
            while cursor < tag.len() && tag.as_bytes()[cursor] != quote {
                cursor += 1;
            }
            let value = tag[value_start..cursor].to_owned();
            if cursor < tag.len() {
                cursor += 1;
            }
            value
        } else {
            let value_start = cursor;
            while cursor < tag.len()
                && !tag.as_bytes()[cursor].is_ascii_whitespace()
                && tag.as_bytes()[cursor] != b'>'
            {
                cursor += 1;
            }
            tag[value_start..cursor].to_owned()
        };
        if tag[name_start..name_end].eq_ignore_ascii_case(wanted) {
            return Some(value);
        }
    }
    None
}
