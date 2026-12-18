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
const REPORT_TYPE_CHINESE_VALUE: &str = "zw";
const REPORT_TYPE_ENGLISH_VALUE: &str = "yw";
const URL_PARAMETER: &str = "url";

/// Official Tsinghua Registrar grade report source.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrarGradesSource {
    /// All taken courses (`m=bks_yxkccj` / `m=yjs_yxkccj`).
    AllCourses,
    /// Official Chinese transcript (`m=bks_cjdcx` / `m=yjs_cjdcx`, `cjdlx=zw`).
    #[default]
    ChineseTranscript,
    /// Official English transcript (`m=bks_cjdcx` / `m=yjs_cjdcx`, `cjdlx=yw`).
    EnglishTranscript,
}

impl RegistrarGradesSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AllCourses => "all_courses",
            Self::ChineseTranscript => "chinese_transcript",
            Self::EnglishTranscript => "english_transcript",
        }
    }
}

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
    #[serde(default)]
    source: RegistrarGradesSource,
}

impl RegistrarGradesProfile {
    /// Creates a first-degree, second-degree, or minor undergraduate profile.
    pub const fn undergraduate(report: UndergraduateReportKind) -> Self {
        Self {
            stage: AcademicStage::Undergraduate,
            undergraduate_report: Some(report),
            source: RegistrarGradesSource::ChineseTranscript,
        }
    }

    /// Creates the graduate report profile.
    pub const fn graduate() -> Self {
        Self {
            stage: AcademicStage::Graduate,
            undergraduate_report: None,
            source: RegistrarGradesSource::ChineseTranscript,
        }
    }

    /// Overrides which official grade report source this profile requests and parses.
    pub const fn with_source(mut self, source: RegistrarGradesSource) -> Self {
        self.source = source;
        self
    }

    /// Returns the official grade report source selected on this profile.
    pub const fn source(self) -> RegistrarGradesSource {
        self.source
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
                source: RegistrarGradesSource::ChineseTranscript,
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
                source: RegistrarGradesSource::ChineseTranscript,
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
        match (self.stage, self.source) {
            (
                AcademicStage::Undergraduate,
                RegistrarGradesSource::ChineseTranscript | RegistrarGradesSource::EnglishTranscript,
            ) => "bks_cjdcx",
            (
                AcademicStage::Graduate,
                RegistrarGradesSource::ChineseTranscript | RegistrarGradesSource::EnglishTranscript,
            ) => "yjs_cjdcx",
            (AcademicStage::Undergraduate, RegistrarGradesSource::AllCourses) => "bks_yxkccj",
            (AcademicStage::Graduate, RegistrarGradesSource::AllCourses) => "yjs_yxkccj",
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

        let mut query = match self.source {
            RegistrarGradesSource::ChineseTranscript => vec![
                RegistrarQueryParameter {
                    name: "m".to_owned(),
                    value: self.method().to_owned(),
                },
                RegistrarQueryParameter {
                    name: REPORT_TYPE_PARAMETER.to_owned(),
                    value: REPORT_TYPE_CHINESE_VALUE.to_owned(),
                },
            ],
            RegistrarGradesSource::EnglishTranscript => vec![
                RegistrarQueryParameter {
                    name: "m".to_owned(),
                    value: self.method().to_owned(),
                },
                RegistrarQueryParameter {
                    name: REPORT_TYPE_PARAMETER.to_owned(),
                    value: REPORT_TYPE_ENGLISH_VALUE.to_owned(),
                },
                RegistrarQueryParameter {
                    name: URL_PARAMETER.to_owned(),
                    value: GRADES_PATH.to_owned(),
                },
            ],
            RegistrarGradesSource::AllCourses => vec![
                RegistrarQueryParameter {
                    name: "m".to_owned(),
                    value: self.method().to_owned(),
                },
                RegistrarQueryParameter {
                    name: URL_PARAMETER.to_owned(),
                    value: GRADES_PATH.to_owned(),
                },
            ],
        };
        if self.source != RegistrarGradesSource::AllCourses {
            if let Some(report) = self.undergraduate_report {
                query.push(RegistrarQueryParameter {
                    name: "flag".to_owned(),
                    value: report.wire_flag().to_owned(),
                });
            }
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

        let tables = find_grade_tables(body, profile.source)
            .map_err(|context| RegistrarGradesParseError::MalformedHtml { context })?;

        let mut selected_tables = Vec::new();
        let mut best_failure = None;
        let mut candidate_bytes = 0usize;
        for (index, table) in tables.into_iter().enumerate() {
            candidate_bytes = candidate_bytes.saturating_add(table.len());
            if candidate_bytes > 16 * 1024 * 1024 {
                return Err(RegistrarGradesParseError::MalformedHtml {
                    context: "grade response size limit",
                });
            }
            match grade_grid::read(table, profile.stage, profile.source, index) {
                Ok(parsed) => {
                    if profile.source != RegistrarGradesSource::AllCourses
                        && !selected_tables.is_empty()
                    {
                        return Err(RegistrarGradesParseError::MalformedHtml {
                            context: "multiple grade reports",
                        });
                    }
                    selected_tables.push(parsed);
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
        if selected_tables.is_empty() {
            return Err(best_failure
                .map(|f| f.error)
                .unwrap_or(RegistrarGradesParseError::MissingGradeTable));
        }
        // A second schema-bearing malformed report is not harmless decoration.
        if profile.source != RegistrarGradesSource::AllCourses
            && best_failure.is_some_and(|failure| failure.confidence >= 5)
        {
            return Err(RegistrarGradesParseError::MalformedHtml {
                context: "ambiguous grade report containers",
            });
        }
        let total_rows = selected_tables.iter().map(|t| t.rows.len()).sum();
        let mut courses = Vec::with_capacity(total_rows);
        let mut seen_all_courses = std::collections::HashSet::new();
        for parsed in selected_tables {
            let layout = parsed.layout;
            for (row_index, row) in parsed.rows {
                let course_code = normalize_text(&row[layout.course_code]);
                let course_name = required_text(
                    row_index,
                    RegistrarGradeField::CourseName,
                    &row[layout.course_name],
                )?;
                let credit_text =
                    required_text(row_index, RegistrarGradeField::Credit, &row[layout.credit])?;
                let credit = parse_number(row_index, RegistrarGradeField::Credit, &credit_text)?;
                let invalid_credit = if profile.source == RegistrarGradesSource::AllCourses {
                    credit < 0.0
                } else {
                    credit <= 0.0
                };
                if invalid_credit {
                    return Err(RegistrarGradesParseError::InvalidNumber {
                        row: row_index,
                        field: RegistrarGradeField::Credit,
                        value: credit_text,
                    });
                }

                let grade =
                    required_text(row_index, RegistrarGradeField::Grade, &row[layout.grade])?;
                let grade = normalize_grade(&grade);

                let grade_point_text = normalize_text(&row[layout.grade_point]);
                let grade_point = if grade_point_text.is_empty()
                    || missing_grade_point_marker(&grade_point_text)
                {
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
                let semester = normalize_semester(&semester);

                if profile.source == RegistrarGradesSource::AllCourses {
                    let dedupe_key = (
                        course_code,
                        course_name.clone(),
                        credit.to_bits(),
                        grade.clone(),
                        grade_point.map(f64::to_bits),
                        semester.clone(),
                    );
                    if !seen_all_courses.insert(dedupe_key) {
                        continue;
                    }
                }

                courses.push(RegistrarCourseGrade {
                    course_name,
                    credit,
                    grade,
                    grade_point,
                    semester,
                });
            }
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
        "-" | "--" | "—" | "–" | "－" | "N/A" | "NA" | "N.A." | "无"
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
            target: "thukit::api",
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
        ("此功能不对", "upstream grade access denied"),
        ("此功能暂未开放", "upstream grade access denied"),
        ("不对您开放", "upstream grade access denied"),
        ("不对你开放", "upstream grade access denied"),
        ("cgnbdnkf", "upstream grade access denied"),
        ("accessdenied", "upstream grade access denied"),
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

fn find_grade_tables(body: &str, source: RegistrarGradesSource) -> Result<Vec<&str>, &'static str> {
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
            let matched = match source {
                RegistrarGradesSource::ChineseTranscript => attribute_value(tag, "cellspacing")
                    .is_some_and(|value| normalize_text(&value) == "1"),
                RegistrarGradesSource::AllCourses | RegistrarGradesSource::EnglishTranscript => {
                    true
                }
            };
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


#[cfg(test)]
mod tests {
    use super::*;

    fn query_pairs(request: &RegistrarGradesRequest) -> Vec<(&str, &str)> {
        request
            .query
            .iter()
            .map(|param| (param.name.as_str(), param.value.as_str()))
            .collect()
    }

    #[test]
    fn grades_source_as_str_and_request_plans() {
        assert_eq!(RegistrarGradesSource::AllCourses.as_str(), "all_courses");
        assert_eq!(
            RegistrarGradesSource::ChineseTranscript.as_str(),
            "chinese_transcript"
        );
        assert_eq!(
            RegistrarGradesSource::EnglishTranscript.as_str(),
            "english_transcript"
        );

        let grad_zh = RegistrarGradesProfile::graduate();
        assert_eq!(grad_zh.source(), RegistrarGradesSource::ChineseTranscript);
        let grad_zh_req = grad_zh.request().unwrap();
        assert_eq!(grad_zh_req.path, "/cj.cjCjbAll.do");
        assert_eq!(
            query_pairs(&grad_zh_req),
            vec![("m", "yjs_cjdcx"), ("cjdlx", "zw")]
        );

        let ug_zh = RegistrarGradesProfile::undergraduate(UndergraduateReportKind::FirstDegree);
        let ug_zh_req = ug_zh.request().unwrap();
        assert_eq!(
            query_pairs(&ug_zh_req),
            vec![("m", "bks_cjdcx"), ("cjdlx", "zw"), ("flag", "di1")]
        );

        let grad_en = RegistrarGradesProfile::graduate()
            .with_source(RegistrarGradesSource::EnglishTranscript);
        let grad_en_req = grad_en.request().unwrap();
        assert_eq!(
            query_pairs(&grad_en_req),
            vec![
                ("m", "yjs_cjdcx"),
                ("cjdlx", "yw"),
                ("url", "/cj.cjCjbAll.do")
            ]
        );

        let ug_en = RegistrarGradesProfile::undergraduate(UndergraduateReportKind::SecondDegree)
            .with_source(RegistrarGradesSource::EnglishTranscript);
        let ug_en_req = ug_en.request().unwrap();
        assert_eq!(
            query_pairs(&ug_en_req),
            vec![
                ("m", "bks_cjdcx"),
                ("cjdlx", "yw"),
                ("url", "/cj.cjCjbAll.do"),
                ("flag", "di2")
            ]
        );

        let grad_all =
            RegistrarGradesProfile::graduate().with_source(RegistrarGradesSource::AllCourses);
        let grad_all_req = grad_all.request().unwrap();
        assert_eq!(
            query_pairs(&grad_all_req),
            vec![("m", "yjs_yxkccj"), ("url", "/cj.cjCjbAll.do")]
        );

        let ug_all = RegistrarGradesProfile::undergraduate(UndergraduateReportKind::FirstDegree)
            .with_source(RegistrarGradesSource::AllCourses);
        let ug_all_req = ug_all.request().unwrap();
        assert_eq!(
            query_pairs(&ug_all_req),
            vec![("m", "bks_yxkccj"), ("url", "/cj.cjCjbAll.do")]
        );
    }

    #[test]
    fn parses_chinese_transcript_html() {
        let html = r#"
        <html><body>
        <table cellspacing="1">
          <tr>
            <th>课程号</th>
            <th>课程名称</th>
            <th>学分</th>
            <th>是否学位课</th>
            <th>成绩</th>
            <th>绩点</th>
            <th>学年学期</th>
            <th>备注</th>
          </tr>
          <tr>
            <td>80240013</td>
            <td>高级算法设计</td>
            <td>3.0</td>
            <td>是</td>
            <td>A</td>
            <td>4.0</td>
            <td>2025-2026-1</td>
            <td></td>
          </tr>
          <tr>
            <td>60610012</td>
            <td>学术规范</td>
            <td>1</td>
            <td>否</td>
            <td>P</td>
            <td>N/A</td>
            <td>2025-2026-1</td>
            <td></td>
          </tr>
        </table>
        </body></html>
        "#;

        let report = RegistrarGradesProfile::graduate().parse_html(html).unwrap();
        assert_eq!(report.stage, AcademicStage::Graduate);
        assert_eq!(report.courses.len(), 2);
        assert_eq!(report.courses[0].course_name, "高级算法设计");
        assert_eq!(report.courses[0].credit, 3.0);
        assert_eq!(report.courses[0].grade, "A");
        assert_eq!(report.courses[0].grade_point, Some(4.0));
        assert_eq!(report.courses[0].semester, "2025-2026-1");
        assert_eq!(report.courses[1].grade, "P");
        assert_eq!(report.courses[1].grade_point, None);
    }

    #[test]
    fn parses_english_transcript_html() {
        let html = r#"
        <html><body>
        <table class="table table-bordered">
          <thead>
            <tr>
              <th>Course Number</th>
              <th>Course Title</th>
              <th>Credit</th>
              <th>Degree Course</th>
              <th>Grade</th>
              <th>Grade Point Average</th>
              <th>Year-Semester</th>
              <th>Remark</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>80240013</td>
              <td>Advanced Algorithm Design</td>
              <td>3.0</td>
              <td>Y</td>
              <td>A-</td>
              <td>3.7</td>
              <td>2025-2026-1</td>
              <td></td>
            </tr>
            <tr>
              <td>60610012</td>
              <td>Academic Ethics</td>
              <td>1.0</td>
              <td>N</td>
              <td>P</td>
              <td>N/A</td>
              <td>2025-2026-1</td>
              <td></td>
            </tr>
          </tbody>
        </table>
        </body></html>
        "#;

        let report = RegistrarGradesProfile::graduate()
            .with_source(RegistrarGradesSource::EnglishTranscript)
            .parse_html(html)
            .unwrap();
        assert_eq!(report.stage, AcademicStage::Graduate);
        assert_eq!(report.courses.len(), 2);
        assert_eq!(report.courses[0].course_name, "Advanced Algorithm Design");
        assert_eq!(report.courses[0].credit, 3.0);
        assert_eq!(report.courses[0].grade, "A-");
        assert_eq!(report.courses[0].grade_point, Some(3.7));
        assert_eq!(report.courses[0].semester, "2025-2026-1");
        assert_eq!(report.courses[1].course_name, "Academic Ethics");
        assert_eq!(report.courses[1].grade, "P");
        assert_eq!(report.courses[1].grade_point, None);
    }

    #[test]
    fn parses_all_courses_multiple_tables_ignoring_english_exams_and_empty_tables() {
        let html = r#"
        <html><body>
        <h4>已修课程成绩表</h4>
        <table class="table table-striped">
          <thead>
            <tr>
              <th>课程号</th>
              <th>课序号</th>
              <th>课程名</th>
              <th>学分</th>
              <th>学时</th>
              <th>成绩</th>
              <th>绩点</th>
              <th>替代课程</th>
              <th>是否学位课</th>
              <th>学年学期</th>
              <th>考试时间</th>
              <th>考核方式</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>80240013</td>
              <td>0</td>
              <td>高级算法设计</td>
              <td>3</td>
              <td>48</td>
              <td>A</td>
              <td>4.0</td>
              <td></td>
              <td>是</td>
              <td>2025-2026-1</td>
              <td>2026-01-10</td>
              <td>考试</td>
            </tr>
            <tr>
              <td>60610012</td>
              <td>1</td>
              <td>学术研讨</td>
              <td>1</td>
              <td>16</td>
              <td>P</td>
              <td>N/A</td>
              <td></td>
              <td>否</td>
              <td>2025-2026-1</td>
              <td></td>
              <td>考查</td>
            </tr>
          </tbody>
        </table>

        <h4>曾经不及格或未通过课程成绩表</h4>
        <table class="table table-striped">
          <thead>
            <tr>
              <th>课程号</th>
              <th>课序号</th>
              <th>课程名</th>
              <th>学分</th>
              <th>学时</th>
              <th>成绩</th>
              <th>绩点</th>
              <th>替代课程</th>
              <th>是否学位课</th>
              <th>学年学期</th>
              <th>考试时间</th>
              <th>考核方式</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>80240099</td>
              <td>0</td>
              <td>分布式系统</td>
              <td>2</td>
              <td>32</td>
              <td>F</td>
              <td></td>
              <td></td>
              <td>是</td>
              <td>2024-2025-2</td>
              <td>2025-06-20</td>
              <td>考试</td>
            </tr>
          </tbody>
        </table>

        <h4>尚不及格课程成绩表</h4>
        <table class="table table-striped">
          <thead>
            <tr>
              <th>课程号</th>
              <th>课序号</th>
              <th>课程名</th>
              <th>学分</th>
              <th>学时</th>
              <th>成绩</th>
              <th>绩点</th>
              <th>替代课程</th>
              <th>是否学位课</th>
              <th>学年学期</th>
              <th>考试时间</th>
              <th>考核方式</th>
            </tr>
          </thead>
          <tbody>
            <tr><td colspan="12">暂无记录</td></tr>
          </tbody>
        </table>

        <h4>外语水平考试成绩</h4>
        <table class="table table-striped">
          <thead>
            <tr>
              <th>考试名称</th>
              <th>考试时间</th>
              <th>总分</th>
              <th>听力</th>
              <th>阅读</th>
              <th>写作</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>CET-6</td>
              <td>2024-06</td>
              <td>612</td>
              <td>210</td>
              <td>220</td>
              <td>182</td>
            </tr>
          </tbody>
        </table>
        </body></html>
        "#;

        let report = RegistrarGradesProfile::graduate()
            .with_source(RegistrarGradesSource::AllCourses)
            .parse_html(html)
            .unwrap();
        assert_eq!(report.stage, AcademicStage::Graduate);
        assert_eq!(report.courses.len(), 3);
        assert_eq!(report.courses[0].course_name, "高级算法设计");
        assert_eq!(report.courses[0].grade_point, Some(4.0));
        assert_eq!(report.courses[1].course_name, "学术研讨");
        assert_eq!(report.courses[1].grade_point, None);
        assert_eq!(report.courses[2].course_name, "分布式系统");
        assert_eq!(report.courses[2].grade, "F");
        assert_eq!(report.courses[2].grade_point, None);
    }

    #[test]
    fn parses_live_graduate_chinese_and_english_transcripts_and_access_denied() {
        let zw_html = r#"<html><body>
        <table cellspacing="1">
          <tr>
            <th>课程号</th><th>课程名</th><th>学分</th><th>是否学位课</th>
            <th>成绩</th><th>绩点</th><th>学年-学期</th><th>备注</th>
          </tr>
          <tr>
            <td>64200012</td><td>硕士生英语</td><td>2</td><td>是</td>
            <td>EX</td><td>N/A</td><td>2026-夏</td><td></td>
          </tr>
        </table>
        </body></html>"#;
        let zw = RegistrarGradesProfile::graduate()
            .with_source(RegistrarGradesSource::ChineseTranscript)
            .parse_html(zw_html)
            .expect("live yjs_cjdcx zw should parse");
        assert_eq!(zw.courses.len(), 1);
        assert_eq!(zw.courses[0].course_name, "硕士生英语");
        assert_eq!(zw.courses[0].grade, "EX");
        assert_eq!(zw.courses[0].grade_point, None);
        assert_eq!(zw.courses[0].semester, "2026-夏");

        let yw_html = r#"<html><body>
        <table cellspacing="1">
          <tr>
            <th>Course Number</th><th>Course Title</th><th>Credit</th><th>Degree Course</th>
            <th>Grade</th><th>Grade Point Average</th><th>Year-Semester</th><th>Remark</th>
          </tr>
          <tr>
            <td>64200012</td><td>Academic English for Master Students</td><td>2</td><td>Y</td>
            <td>EX</td><td>N/A</td><td>2026-Summer</td><td></td>
          </tr>
        </table>
        </body></html>"#;
        let yw = RegistrarGradesProfile::graduate()
            .with_source(RegistrarGradesSource::EnglishTranscript)
            .parse_html(yw_html)
            .expect("live yjs_cjdcx yw should parse");
        assert_eq!(yw.courses.len(), 1);
        assert_eq!(yw.courses[0].course_name, "Academic English for Master Students");
        assert_eq!(yw.courses[0].semester, "2026-Summer");

        let denied_html = r#"<html><head><title>???jsp.error???</title></head><body>???jsp.accessDenied.cgnbdnkf???</body></html>"#;
        let err = RegistrarGradesProfile::undergraduate(UndergraduateReportKind::FirstDegree)
            .with_source(RegistrarGradesSource::ChineseTranscript)
            .parse_html(denied_html)
            .expect_err("cgnbdnkf should return BusinessFailure");
        assert_eq!(
            err,
            RegistrarGradesParseError::BusinessFailure {
                message: "upstream grade access denied".to_owned()
            }
        );
    }
}
