//! Read-only Tsinghua course selection & course catalog adapter.
//!
//! Supports both undergraduate (`zhjwxk.cic.tsinghua.edu.cn`) and graduate
//! (`yjsy.cic.tsinghua.edu.cn` / `zhjw.cic.tsinghua.edu.cn`) course selection
//! endpoints over either direct campus URLs or WebVPN mapping roots.
//!
//! Endpoints covered:
//! - Undergraduate:
//!   - Selected courses: `/xkBks.vxkBksXkbBs.do?m=xkqkSearch`
//!   - Course catalog search: `/xkBks.vxkBksJxjhBs.do?m=kkxxSearch`
//!   - Wish / priority list: `/xkBks.vxkBksXkbBs.do?m=zySearch`
//! - Graduate:
//!   - Selected courses: `/xkYjs.vxkYjsXkbBs.do?m=xkqkSearch`
//!   - Course catalog search: `/xkYjs.vxkYjsJxjhBs.do?m=kkxxSearch`
//!
//! Legacy Tsinghua course selection JSP pages frequently serve GBK/GB18030
//! bodies (sometimes without an explicit `charset=` header), so HTTP decoding
//! honors an explicit `Content-Type` charset when present and falls back to
//! `gbk` via `reqwest`'s charset decoder.

use std::{fmt, time::Duration};

use reqwest::{
    StatusCode, Url,
    header::{CONTENT_TYPE, LOCATION},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::campus_html::{self, PageClass, RawElement, ScanError};
use crate::transport::{CampusHttpTransport, TransportError};
use crate::webvpn_url::{endpoint_is_allowed, resolve_endpoint};

/// Default direct origin for undergraduate course selection.
pub const DEFAULT_UNDERGRADUATE_XK_BASE_URL: &str = "https://zhjwxk.cic.tsinghua.edu.cn";

/// Default direct origin for graduate course selection.
pub const DEFAULT_GRADUATE_XK_BASE_URL: &str = "https://zhjw.cic.tsinghua.edu.cn";

/// Alternate shared registrar host serving graduate course selection.
pub const ALTERNATE_GRADUATE_XK_BASE_URL: &str = "https://zhjw.cic.tsinghua.edu.cn";

/// Undergraduate selected-courses path and query.
pub const BKS_SELECTED_COURSES_PATH: &str = "/xkBks.vxkBksXkbBs.do";
pub const BKS_SELECTED_COURSES_METHOD: &str = "xkqkSearch";

/// Undergraduate course catalog search path and query.
pub const BKS_CATALOG_SEARCH_PATH: &str = "/xkBks.vxkBksJxjhBs.do";
pub const BKS_CATALOG_SEARCH_METHOD: &str = "kkxxSearch";

/// Undergraduate wish / priority list path and query.
pub const BKS_WISH_LIST_PATH: &str = "/xkBks.vxkBksXkbBs.do";
pub const BKS_WISH_LIST_METHOD: &str = "zySearch";

/// Graduate selected-courses path and query.
///
/// The graduate list view (`列表显示`) is served directly by
/// `/xkYjs.vxkYjsXkbBs.do?p_xnxq=<term>` without an `m=` parameter (`m=xkqkSearch`
/// is the university-wide remaining-seats query, not the student's selected courses).
pub const YJS_SELECTED_COURSES_PATH: &str = "/xkYjs.vxkYjsXkbBs.do";
pub const YJS_SELECTED_COURSES_METHOD: &str = "";

/// Graduate course catalog search path and query.
pub const YJS_CATALOG_SEARCH_PATH: &str = "/xkYjs.vxkYjsJxjhBs.do";
pub const YJS_CATALOG_SEARCH_METHOD: &str = "kkxxSearch";

const MAX_HTML_BYTES: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 4_096;

/// Academic stage determining which course-selection controller paths are used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CourseSelectionStage {
    Undergraduate,
    Graduate,
}

impl CourseSelectionStage {
    pub const fn selected_courses_path(self) -> &'static str {
        match self {
            Self::Undergraduate => BKS_SELECTED_COURSES_PATH,
            Self::Graduate => YJS_SELECTED_COURSES_PATH,
        }
    }

    pub const fn selected_courses_method(self) -> &'static str {
        match self {
            Self::Undergraduate => BKS_SELECTED_COURSES_METHOD,
            Self::Graduate => YJS_SELECTED_COURSES_METHOD,
        }
    }

    pub const fn catalog_search_path(self) -> &'static str {
        match self {
            Self::Undergraduate => BKS_CATALOG_SEARCH_PATH,
            Self::Graduate => YJS_CATALOG_SEARCH_PATH,
        }
    }

    pub const fn catalog_search_method(self) -> &'static str {
        match self {
            Self::Undergraduate => BKS_CATALOG_SEARCH_METHOD,
            Self::Graduate => YJS_CATALOG_SEARCH_METHOD,
        }
    }
}

/// Normalized enrollment / lottery status for a selected or wish-listed course.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CourseSelectionStatus {
    Selected,
    PendingLottery,
    Waitlisted,
    Dropped,
    Unknown(String),
}

impl CourseSelectionStatus {
    /// Parses common Chinese status labels returned by `zhjwxk` / `yjsy`.
    pub fn from_label(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::Selected;
        }
        if trimmed.contains("已选")
            || trimmed.contains("选上")
            || trimmed.contains("中签")
            || trimmed.contains("已通过")
            || trimmed.contains("确认")
        {
            Self::Selected
        } else if trimmed.contains("待抽签")
            || trimmed.contains("志愿")
            || trimmed.contains("预选")
            || trimmed.contains("审核中")
            || trimmed.contains("待处理")
        {
            Self::PendingLottery
        } else if trimmed.contains("候补") || trimmed.contains("排队") {
            Self::Waitlisted
        } else if trimmed.contains("退选")
            || trimmed.contains("未中")
            || trimmed.contains("落选")
            || trimmed.contains("已退")
        {
            Self::Dropped
        } else {
            Self::Unknown(trimmed.to_owned())
        }
    }
}

/// A course present in the student's selected-courses table or wish/priority list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectedCourseRecord {
    pub stage: CourseSelectionStage,
    pub course_code: String,
    pub course_sequence: String,
    pub course_name: String,
    pub credits: Option<f32>,
    pub instructor: Option<String>,
    pub schedule_text: Option<String>,
    pub location: Option<String>,
    pub department: Option<String>,
    pub course_category: Option<String>,
    pub priority_tier: Option<String>,
    pub status: CourseSelectionStatus,
    pub remark: Option<String>,
}

/// A course offering returned by the course catalog search (`kkxxSearch`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CourseCatalogEntry {
    pub stage: CourseSelectionStage,
    pub course_code: String,
    pub course_sequence: String,
    pub course_name: String,
    pub credits: Option<f32>,
    pub department: Option<String>,
    pub instructor: Option<String>,
    pub capacity: Option<u32>,
    pub enrolled_count: Option<u32>,
    pub remaining_seats: Option<i32>,
    pub schedule_text: Option<String>,
    pub course_category: Option<String>,
    pub remark: Option<String>,
}

/// Filter parameters for searching the Tsinghua course catalog (`kkxxSearch`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CourseCatalogQuery {
    /// Academic term code (`p_xnxq`), e.g. `"2025-2026-2"`.
    pub term: String,
    /// Course code filter (`p_kch`).
    pub course_code: Option<String>,
    /// Course sequence filter (`p_kxh`).
    pub course_sequence: Option<String>,
    /// Course name keyword (`p_kcm`).
    pub course_name: Option<String>,
    /// Opening department code or name (`p_kkdwnm`).
    pub department: Option<String>,
    /// Instructor name keyword (`p_xm`).
    pub instructor: Option<String>,
    /// 1-based pagination index (`page`).
    pub page: Option<u32>,
}

impl CourseCatalogQuery {
    pub fn new(term: impl Into<String>) -> Self {
        Self {
            term: term.into(),
            ..Self::default()
        }
    }

    pub fn with_course_code(mut self, code: impl Into<String>) -> Self {
        self.course_code = Some(code.into());
        self
    }

    pub fn with_course_name(mut self, name: impl Into<String>) -> Self {
        self.course_name = Some(name.into());
        self
    }

    pub fn with_department(mut self, department: impl Into<String>) -> Self {
        self.department = Some(department.into());
        self
    }

    pub fn with_instructor(mut self, instructor: impl Into<String>) -> Self {
        self.instructor = Some(instructor.into());
        self
    }

    pub fn with_page(mut self, page: u32) -> Self {
        self.page = Some(page.max(1));
        self
    }

    /// Converts this query into form parameters for `POST ...?m=kkxxSearch`.
    pub fn to_form_params(&self, stage: CourseSelectionStage) -> Result<Vec<(String, String)>, CourseSelectionError> {
        let term = self.term.trim();
        if term.is_empty() || term.chars().any(char::is_control) {
            return Err(CourseSelectionError::InvalidQuery("term must not be empty"));
        }
        let mut params = vec![
            ("m".to_owned(), stage.catalog_search_method().to_owned()),
            ("p_xnxq".to_owned(), term.to_owned()),
            ("page".to_owned(), self.page.unwrap_or(1).to_string()),
        ];
        if let Some(ref code) = self.course_code {
            let trimmed = code.trim();
            if !trimmed.is_empty() {
                params.push(("p_kch".to_owned(), trimmed.to_owned()));
            }
        }
        if let Some(ref seq) = self.course_sequence {
            let trimmed = seq.trim();
            if !trimmed.is_empty() {
                params.push(("p_kxh".to_owned(), trimmed.to_owned()));
            }
        }
        if let Some(ref name) = self.course_name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                params.push(("p_kcm".to_owned(), trimmed.to_owned()));
            }
        }
        if let Some(ref dept) = self.department {
            let trimmed = dept.trim();
            if !trimmed.is_empty() {
                params.push(("p_kkdwnm".to_owned(), trimmed.to_owned()));
            }
        }
        if let Some(ref instructor) = self.instructor {
            let trimmed = instructor.trim();
            if !trimmed.is_empty() {
                params.push(("p_xm".to_owned(), trimmed.to_owned()));
            }
        }
        Ok(params)
    }
}

/// HTML parsing failures for course selection & catalog pages.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CourseSelectionParseError {
    #[error("course selection response body is empty")]
    EmptyBody,

    #[error("course selection response is a login page")]
    LoginPage,

    #[error("course selection session has expired")]
    ExpiredPage,

    #[error("course selection HTML is malformed: {0}")]
    MalformedHtml(String),

    #[error("course selection HTML does not contain a recognized course table")]
    MissingTable,

    #[error("course selection table exceeded maximum row bound")]
    TooManyRows,
}

impl From<ScanError> for CourseSelectionParseError {
    fn from(error: ScanError) -> Self {
        Self::MalformedHtml(error.to_string())
    }
}

/// Transport, routing, and parsing errors for [`CourseSelectionAdapter`].
#[derive(Debug, Error)]
pub enum CourseSelectionError {
    #[error("invalid course selection base URL")]
    InvalidBaseUrl,

    #[error("invalid course selection query: {0}")]
    InvalidQuery(&'static str),

    #[error("wish list endpoint is only available for undergraduate course selection")]
    UnsupportedGraduateWishList,

    #[error("course selection transport failed")]
    Transport(#[source] TransportError),

    #[error("course selection request returned HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("course selection response came from an unexpected origin or WebVPN mapping")]
    UnexpectedOrigin,

    #[error("course selection session has expired or requires login")]
    SessionExpired,

    #[error("course selection response exceeded size limit")]
    ResponseTooLarge,

    #[error("course selection response could not be parsed: {0}")]
    Parse(#[from] CourseSelectionParseError),
}

/// Configuration for [`CourseSelectionAdapter`].
#[derive(Clone)]
pub struct CourseSelectionAdapterConfig {
    base_url: Url,
    stage: CourseSelectionStage,
    user_agent: String,
    timeout: Duration,
}

impl CourseSelectionAdapterConfig {
    pub fn new(
        base_url: &str,
        stage: CourseSelectionStage,
    ) -> Result<Self, CourseSelectionError> {
        let parsed = Url::parse(base_url).map_err(|_| CourseSelectionError::InvalidBaseUrl)?;
        let base_url = normalize_base_url(parsed)?;
        Ok(Self {
            base_url,
            stage,
            user_agent: "THUKit/course-selection".to_owned(),
            timeout: Duration::from_secs(30),
        })
    }

    pub fn undergraduate_default() -> Result<Self, CourseSelectionError> {
        Self::new(DEFAULT_UNDERGRADUATE_XK_BASE_URL, CourseSelectionStage::Undergraduate)
    }

    pub fn graduate_default() -> Result<Self, CourseSelectionError> {
        Self::new(DEFAULT_GRADUATE_XK_BASE_URL, CourseSelectionStage::Graduate)
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn stage(&self) -> CourseSelectionStage {
        self.stage
    }
}

impl fmt::Debug for CourseSelectionAdapterConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CourseSelectionAdapterConfig")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("stage", &self.stage)
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Read-only adapter for Tsinghua undergraduate and graduate course selection pages.
pub struct CourseSelectionAdapter {
    base_url: Url,
    stage: CourseSelectionStage,
    transport: CampusHttpTransport,
}

impl CourseSelectionAdapter {
    /// Creates an adapter with a fresh [`CampusHttpTransport`].
    pub fn new(config: CourseSelectionAdapterConfig) -> Result<Self, CourseSelectionError> {
        let transport = CampusHttpTransport::with_timeout(&config.user_agent, config.timeout)
            .map_err(CourseSelectionError::Transport)?;
        Ok(Self {
            base_url: config.base_url,
            stage: config.stage,
            transport,
        })
    }

    /// Creates an adapter reusing an authenticated [`CampusHttpTransport`].
    pub fn with_transport(
        base_url: Url,
        stage: CourseSelectionStage,
        transport: CampusHttpTransport,
    ) -> Result<Self, CourseSelectionError> {
        let base_url = normalize_base_url(base_url)?;
        Ok(Self {
            base_url,
            stage,
            transport,
        })
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn stage(&self) -> CourseSelectionStage {
        self.stage
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Fetches the student's selected courses (`xkqkSearch`) for `term` (e.g. `"2025-2026-2"`).
    pub async fn read_selected_courses(
        &self,
        term: &str,
    ) -> Result<Vec<SelectedCourseRecord>, CourseSelectionError> {
        let term = term.trim();
        if term.is_empty() || term.chars().any(char::is_control) {
            return Err(CourseSelectionError::InvalidQuery("term must not be empty"));
        }
        let mut endpoint = self.resolve(self.stage.selected_courses_path())?;
        {
            let mut pairs = endpoint.query_pairs_mut();
            let method = self.stage.selected_courses_method();
            if !method.is_empty() {
                pairs.append_pair("m", method);
            }
            pairs.append_pair("p_xnxq", term);
        }

        let html = self.get_html(endpoint).await?;
        match parse_selected_courses_html(&html, self.stage) {
            Ok(records) => Ok(records),
            Err(CourseSelectionParseError::MissingTable)
                if self.stage == CourseSelectionStage::Graduate =>
            {
                // Graduate Struts deployments may require an explicit `m=` action
                // (`kbSearch` or `xkqkSearch`) when the bare endpoint returns a
                // frameset or landing wrapper without a course table.
                for fallback_method in ["kbSearch", "xkqkSearch"] {
                    let mut fallback_url = self.resolve(self.stage.selected_courses_path())?;
                    fallback_url
                        .query_pairs_mut()
                        .append_pair("m", fallback_method)
                        .append_pair("p_xnxq", term);
                    if let Ok(fallback_html) = self.get_html(fallback_url).await {
                        if let Ok(records) =
                            parse_selected_courses_html(&fallback_html, self.stage)
                        {
                            return Ok(records);
                        }
                    }
                }
                Err(Self::map_parse_error(CourseSelectionParseError::MissingTable))
            }
            Err(err) => Err(Self::map_parse_error(err)),
        }
    }

    /// Fetches the undergraduate wish / priority list (`zySearch`) for `term`.
    pub async fn read_wish_list(
        &self,
        term: &str,
    ) -> Result<Vec<SelectedCourseRecord>, CourseSelectionError> {
        if self.stage != CourseSelectionStage::Undergraduate {
            return Err(CourseSelectionError::UnsupportedGraduateWishList);
        }
        let term = term.trim();
        if term.is_empty() || term.chars().any(char::is_control) {
            return Err(CourseSelectionError::InvalidQuery("term must not be empty"));
        }
        let mut endpoint = self.resolve(BKS_WISH_LIST_PATH)?;
        endpoint
            .query_pairs_mut()
            .append_pair("m", BKS_WISH_LIST_METHOD)
            .append_pair("p_xnxq", term);

        let html = self.get_html(endpoint).await?;
        parse_wish_list_html(&html).map_err(Self::map_parse_error)
    }

    /// Searches the course catalog (`kkxxSearch`) using [`CourseCatalogQuery`].
    pub async fn search_course_catalog(
        &self,
        query: &CourseCatalogQuery,
    ) -> Result<Vec<CourseCatalogEntry>, CourseSelectionError> {
        let form = query.to_form_params(self.stage)?;
        let endpoint = self.resolve(self.stage.catalog_search_path())?;
        let html = self.post_form_html(endpoint, &form).await?;
        parse_course_catalog_html(&html, self.stage).map_err(Self::map_parse_error)
    }

    fn resolve(&self, path: &str) -> Result<Url, CourseSelectionError> {
        resolve_endpoint(&self.base_url, path).map_err(|_| CourseSelectionError::InvalidBaseUrl)
    }

    async fn get_html(&self, endpoint: Url) -> Result<String, CourseSelectionError> {
        let request = self.transport.client().get(endpoint);
        let response = self
            .transport
            .send(request)
            .await
            .map_err(|err| CourseSelectionError::Transport(TransportError::Request(err)))?;
        self.decode_response(response).await
    }

    async fn post_form_html(
        &self,
        endpoint: Url,
        form: &[(String, String)],
    ) -> Result<String, CourseSelectionError> {
        let request = self.transport.client().post(endpoint).form(form);
        let response = self
            .transport
            .send(request)
            .await
            .map_err(|err| CourseSelectionError::Transport(TransportError::Request(err)))?;
        self.decode_response(response).await
    }

    async fn decode_response(
        &self,
        response: reqwest::Response,
    ) -> Result<String, CourseSelectionError> {
        let status = response.status();
        let final_url = response.url().clone();
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);

        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_login_url(&final_url)
            || location.as_deref().is_some_and(|loc| {
                final_url
                    .join(loc)
                    .ok()
                    .is_some_and(|target| looks_like_login_url(&target))
            })
        {
            return Err(CourseSelectionError::SessionExpired);
        }

        if !endpoint_is_allowed(&self.base_url, &final_url) {
            return Err(CourseSelectionError::UnexpectedOrigin);
        }

        let fallback_charset = default_charset_for_header(content_type.as_deref());
        let body = response
            .text_with_charset(fallback_charset)
            .await
            .map_err(|err| CourseSelectionError::Transport(TransportError::Decode(err)))?;

        if body.len() > MAX_HTML_BYTES {
            return Err(CourseSelectionError::ResponseTooLarge);
        }

        let page_class = campus_html::classify_page(&body);
        if matches!(page_class, PageClass::Login | PageClass::Expired) {
            return Err(CourseSelectionError::SessionExpired);
        }
        if !status.is_success() {
            if is_unpublished_term_notice(&body) {
                return Ok(body);
            }
            return Err(CourseSelectionError::HttpStatus { status });
        }
        Ok(body)
    }

    fn map_parse_error(error: CourseSelectionParseError) -> CourseSelectionError {
        match error {
            CourseSelectionParseError::LoginPage | CourseSelectionParseError::ExpiredPage => {
                CourseSelectionError::SessionExpired
            }
            other => CourseSelectionError::Parse(other),
        }
    }
}

impl fmt::Debug for CourseSelectionAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CourseSelectionAdapter")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("stage", &self.stage)
            .finish()
    }
}

/// Parses an undergraduate or graduate selected-courses HTML table (`xkqkSearch`).
fn is_unpublished_term_notice(body: &str) -> bool {
    body.contains("最新数据还未发布")
        || body.contains("数据还未发布")
        || body.contains("还未发布")
        || body.contains("尚未开放")
        || body.contains("未开放选课")
}

pub fn parse_selected_courses_html(
    body: &str,
    stage: CourseSelectionStage,
) -> Result<Vec<SelectedCourseRecord>, CourseSelectionParseError> {
    parse_selected_or_wish_html(body, stage, CourseSelectionStatus::Selected)
}

/// Parses an undergraduate wish / priority list HTML table (`zySearch`).
pub fn parse_wish_list_html(
    body: &str,
) -> Result<Vec<SelectedCourseRecord>, CourseSelectionParseError> {
    parse_selected_or_wish_html(
        body,
        CourseSelectionStage::Undergraduate,
        CourseSelectionStatus::PendingLottery,
    )
}

fn parse_selected_or_wish_html(
    body: &str,
    stage: CourseSelectionStage,
    default_status: CourseSelectionStatus,
) -> Result<Vec<SelectedCourseRecord>, CourseSelectionParseError> {
    check_html_envelope(body)?;
    if is_unpublished_term_notice(body) {
        return Ok(Vec::new());
    }
    let (headers, rows) = find_course_table(body)?;

    let col_code = find_column(&headers, &["课程号", "课号", "课程编号", "课程代码"]);
    let col_seq = find_column(&headers, &["课序号", "序号"]);
    let col_name = find_column(&headers, &["课程名", "课程名称", "课名", "课程"]);
    let col_credits = find_column(&headers, &["学分"]);
    let col_teacher = find_column(&headers, &["主讲教师", "任课教师", "教师"]);
    let col_schedule = find_column(&headers, &["上课时间", "时间地点", "上课时间及地点"]);
    let col_location = find_column(&headers, &["上课地点", "教室", "地点"]);
    let col_dept = find_column(&headers, &["开课系", "开课单位", "开课院系"]);
    let col_category = find_column(&headers, &["课程属性", "课程性质", "课程类别", "选课属性"]);
    let col_priority = find_column(&headers, &["选课志愿", "志愿", "优先级", "志愿级别", "是否优先"]);
    let col_status = find_column(&headers, &["选课状态", "状态", "抽签结果", "处理结果"]);
    let col_remark = find_column(&headers, &["选课文字说明", "选课说明", "备注", "说明"]);

    let mut records = Vec::new();
    for cells in rows {
        if records.len() >= MAX_ROWS {
            return Err(CourseSelectionParseError::TooManyRows);
        }
        let code = cell_text(&cells, col_code).unwrap_or_default();
        let name = cell_text(&cells, col_name).unwrap_or_default();
        if code.is_empty() && name.is_empty() {
            continue;
        }
        let status = match cell_text(&cells, col_status) {
            Some(label) if !label.is_empty() => CourseSelectionStatus::from_label(&label),
            _ => default_status.clone(),
        };

        records.push(SelectedCourseRecord {
            stage,
            course_code: code,
            course_sequence: cell_text(&cells, col_seq).unwrap_or_default(),
            course_name: name,
            credits: cell_text(&cells, col_credits).and_then(|s| parse_f32_prefix(&s)),
            instructor: non_empty(cell_text(&cells, col_teacher)),
            schedule_text: non_empty(cell_text(&cells, col_schedule)),
            location: non_empty(cell_text(&cells, col_location)),
            department: non_empty(cell_text(&cells, col_dept)),
            course_category: non_empty(cell_text(&cells, col_category)),
            priority_tier: non_empty(cell_text(&cells, col_priority)),
            status,
            remark: non_empty(cell_text(&cells, col_remark)),
        });
    }

    Ok(records)
}

/// Parses an undergraduate or graduate course catalog search table (`kkxxSearch`).
pub fn parse_course_catalog_html(
    body: &str,
    stage: CourseSelectionStage,
) -> Result<Vec<CourseCatalogEntry>, CourseSelectionParseError> {
    check_html_envelope(body)?;
    if is_unpublished_term_notice(body) {
        return Ok(Vec::new());
    }
    let (headers, rows) = find_course_table(body)?;

    let col_code = find_column(&headers, &["课程号", "课号", "课程编号", "课程代码"]);
    let col_seq = find_column(&headers, &["课序号", "序号"]);
    let col_name = find_column(&headers, &["课程名", "课程名称", "课名", "课程"]);
    let col_credits = find_column(&headers, &["学分"]);
    let col_dept = find_column(&headers, &["开课系", "开课单位", "开课院系"]);
    let col_teacher = find_column(&headers, &["主讲教师", "任课教师", "教师"]);
    let col_capacity = find_column(&headers, &["课容量", "本科生课容量", "研究生课容量", "容量"]);
    let col_enrolled = find_column(&headers, &["已选人数", "选课人数", "已选"]);
    let col_remaining = find_column(&headers, &["课余量", "本科生课余量", "研究生课余量", "余量"]);
    let col_schedule = find_column(&headers, &["上课时间", "时间地点", "上课时间及地点"]);
    let col_category = find_column(&headers, &["课程属性", "课程性质", "课程类别", "课程特色"]);
    let col_remark = find_column(&headers, &["选课文字说明", "选课说明", "备注", "说明"]);

    let mut entries = Vec::new();
    for cells in rows {
        if entries.len() >= MAX_ROWS {
            return Err(CourseSelectionParseError::TooManyRows);
        }
        let code = cell_text(&cells, col_code).unwrap_or_default();
        let name = cell_text(&cells, col_name).unwrap_or_default();
        if code.is_empty() && name.is_empty() {
            continue;
        }
        let capacity = cell_text(&cells, col_capacity).and_then(|s| parse_u32_first(&s));
        let enrolled_count = cell_text(&cells, col_enrolled).and_then(|s| parse_u32_first(&s));
        let remaining_seats = cell_text(&cells, col_remaining)
            .and_then(|s| parse_i32_first(&s))
            .or_else(|| match (capacity, enrolled_count) {
                (Some(cap), Some(enr)) => Some(cap as i32 - enr as i32),
                _ => None,
            });

        entries.push(CourseCatalogEntry {
            stage,
            course_code: code,
            course_sequence: cell_text(&cells, col_seq).unwrap_or_default(),
            course_name: name,
            credits: cell_text(&cells, col_credits).and_then(|s| parse_f32_prefix(&s)),
            department: non_empty(cell_text(&cells, col_dept)),
            instructor: non_empty(cell_text(&cells, col_teacher)),
            capacity,
            enrolled_count,
            remaining_seats,
            schedule_text: non_empty(cell_text(&cells, col_schedule)),
            course_category: non_empty(cell_text(&cells, col_category)),
            remark: non_empty(cell_text(&cells, col_remark)),
        });
    }

    Ok(entries)
}

fn check_html_envelope(body: &str) -> Result<(), CourseSelectionParseError> {
    if body.trim().is_empty() {
        return Err(CourseSelectionParseError::EmptyBody);
    }
    match campus_html::classify_page(body) {
        PageClass::Login => return Err(CourseSelectionParseError::LoginPage),
        PageClass::Expired => return Err(CourseSelectionParseError::ExpiredPage),
        PageClass::Unknown => {}
    }
    Ok(())
}

fn collect_tables_recursive(
    fragment: &str,
    out: &mut Vec<RawElement>,
    depth: usize,
) -> Result<(), CourseSelectionParseError> {
    if depth > 16 {
        return Ok(());
    }
    for table in campus_html::scan(fragment, "table")? {
        let inner = table.inner().to_owned();
        out.push(table);
        if inner.contains("<table") || inner.contains("<TABLE") {
            collect_tables_recursive(&inner, out, depth + 1)?;
        }
    }
    Ok(())
}

fn direct_table_rows(table: &RawElement) -> Result<Vec<RawElement>, ScanError> {
    // Legacy Tsinghua Struts tables frequently mix `<thead>` with direct `<tr>`
    // children (omitting `<tbody>`). Because `direct_children(table.inner(), "tr")`
    // also traverses inside `<thead>`/`<tbody>`, only fall back to scanning
    // direct `<tr>` when `<tbody>` is absent, and strip already-collected
    // `<thead>`/`<tfoot>` sections first so rows are never duplicated.
    let mut rows = Vec::new();
    let theads = campus_html::direct_children(table.inner(), "thead")?;
    let tbodies = campus_html::direct_children(table.inner(), "tbody")?;
    let tfoots = campus_html::direct_children(table.inner(), "tfoot")?;
    for part in &theads {
        rows.extend(campus_html::direct_children(part.inner(), "tr")?);
    }
    if !tbodies.is_empty() {
        for part in &tbodies {
            rows.extend(campus_html::direct_children(part.inner(), "tr")?);
        }
    } else if theads.is_empty() && tfoots.is_empty() {
        rows.extend(campus_html::direct_children(table.inner(), "tr")?);
    } else {
        let mut remainder = table.inner().to_owned();
        for part in theads.iter().chain(tfoots.iter()) {
            remainder = remainder.replacen(part.inner(), "", 1);
        }
        rows.extend(campus_html::direct_children(&remainder, "tr")?);
    }
    for part in &tfoots {
        rows.extend(campus_html::direct_children(part.inner(), "tr")?);
    }
    Ok(rows)
}

fn is_course_header_row(cells: &[RawElement]) -> Option<Vec<String>> {
    if cells.len() < 3 {
        return None;
    }
    if cells
        .iter()
        .any(|c| c.inner().contains("<table") || c.inner().contains("<TABLE"))
    {
        return None;
    }
    let labels: Vec<String> = cells
        .iter()
        .map(|c| c.text().split_whitespace().collect::<String>())
        .collect();
    let code_idx = labels.iter().position(|l| {
        l.chars().count() <= 32
            && (l.contains("课程号")
                || l.contains("课号")
                || l.contains("课程编号")
                || l.contains("课程代码"))
    })?;
    let name_idx = labels.iter().position(|l| {
        l.chars().count() <= 32
            && (l.contains("课程名")
                || l.contains("课程名称")
                || l == "课名"
                || l == "课程")
    })?;
    if code_idx == name_idx {
        return None;
    }
    Some(labels)
}

fn is_empty_course_selection_page(body: &str) -> bool {
    const EMPTY_MARKERS: &[&str] = &[
        "没有符合条件的记录",
        "没有符合条件的课程",
        "暂无选课记录",
        "暂无选课信息",
        "暂无数据",
        "暂无记录",
        "共0条",
        "共 0 条",
        "0条记录",
        "未查询到",
        "未找到",
        "没有找到",
        "没有记录",
        "非选课时间",
        "不在选课时间",
        "选课未开放",
        "未开放选课",
        "没有已选课程",
        "尚未选课",
        "未选课",
        "暂无课程",
        "没有选课",
        "0门课程",
        "共0门",
        "共 0 门",
        "本学期无选课",
        "当前学期无选课",
        "查无数据",
        "无记录",
        "暂无已选课程",
    ];
    EMPTY_MARKERS.iter().any(|marker| body.contains(marker))
}

/// Locates the HTML `<table>` containing a course header row (`课程号`/`课号`
/// and `课程名`/`课程名称`)—including tables nested inside legacy Struts layout
/// tables and split-header (`table_t` + `table_h`) layouts—and returns
/// `(normalized_headers, data_rows)`.
fn find_course_table(
    body: &str,
) -> Result<(Vec<String>, Vec<Vec<RawElement>>), CourseSelectionParseError> {
    let mut tables = Vec::new();
    collect_tables_recursive(body, &mut tables, 0)?;

    for (t_idx, table) in tables.iter().enumerate() {
        let rows = direct_table_rows(table)?;
        let mut header_index = None;
        let mut headers = Vec::new();

        for (idx, row) in rows.iter().enumerate() {
            let cells = extract_row_cells(row)?;
            if let Some(labels) = is_course_header_row(&cells) {
                header_index = Some(idx);
                headers = labels;
                break;
            }
        }

        if let Some(h_idx) = header_index {
            let mut data_rows = Vec::new();
            for row in rows.iter().skip(h_idx + 1) {
                let cells = extract_row_cells(row)?;
                if cells.len() >= 3
                    && !cells
                        .iter()
                        .any(|c| c.inner().contains("<table") || c.inner().contains("<TABLE"))
                {
                    data_rows.push(cells);
                }
            }
            // Handle split fixed-header tables (e.g., `<table id="table_t">` header
            // followed immediately by `<table id="table_h">` body rows).
            if data_rows.is_empty() {
                if let Some(next_table) = tables.get(t_idx + 1) {
                    let next_rows = direct_table_rows(next_table)?;
                    let next_is_header = next_rows
                        .first()
                        .and_then(|r| extract_row_cells(r).ok())
                        .and_then(|c| is_course_header_row(&c))
                        .is_some();
                    if !next_is_header {
                        for row in next_rows {
                            let cells = extract_row_cells(&row)?;
                            if cells.len() >= 3
                                && !cells.iter().any(|c| {
                                    c.inner().contains("<table") || c.inner().contains("<TABLE")
                                })
                            {
                                data_rows.push(cells);
                            }
                        }
                    }
                }
            }
            return Ok((headers, data_rows));
        }
    }
    if is_empty_course_selection_page(body) {
        return Ok((Vec::new(), Vec::new()));
    }
    Err(CourseSelectionParseError::MissingTable)
}

fn extract_row_cells(row: &RawElement) -> Result<Vec<RawElement>, ScanError> {
    let ths = campus_html::direct_children(row.inner(), "th")?;
    let tds = campus_html::direct_children(row.inner(), "td")?;
    if !ths.is_empty() && tds.is_empty() {
        return Ok(ths);
    }
    if ths.is_empty() {
        return Ok(tds);
    }
    if ths.len() >= tds.len() {
        Ok(ths)
    } else {
        Ok(tds)
    }
}

fn find_column(headers: &[String], candidates: &[&str]) -> Option<usize> {
    for candidate in candidates {
        if let Some(idx) = headers.iter().position(|h| h == candidate) {
            return Some(idx);
        }
    }
    for candidate in candidates {
        if let Some(idx) = headers.iter().position(|h| h.contains(candidate)) {
            return Some(idx);
        }
    }
    None
}

fn cell_text(cells: &[RawElement], index: Option<usize>) -> Option<String> {
    index.and_then(|i| cells.get(i)).map(RawElement::text)
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed == "-" || trimmed == "--" {
            None
        } else {
            Some(trimmed.to_owned())
        }
    })
}

fn parse_f32_prefix(raw: &str) -> Option<f32> {
    let token: String = raw
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if token.is_empty() {
        None
    } else {
        token.parse::<f32>().ok()
    }
}

fn parse_u32_first(raw: &str) -> Option<u32> {
    let start = raw.find(|c: char| c.is_ascii_digit())?;
    let digits: String = raw[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u32>().ok()
}

fn parse_i32_first(raw: &str) -> Option<i32> {
    let trimmed = raw.trim();
    let start = trimmed.find(|c: char| c.is_ascii_digit() || c == '-')?;
    let mut chars = trimmed[start..].chars().peekable();
    let mut token = String::new();
    if chars.peek() == Some(&'-') {
        token.push(chars.next().unwrap());
    }
    for ch in chars.take_while(|c| c.is_ascii_digit()) {
        token.push(ch);
    }
    token.parse::<i32>().ok()
}

/// Normalizes a direct or WebVPN course-selection base URL, preserving
/// `/http/<token>/` or `/https/<token>/` WebVPN mapping prefixes.
pub fn normalize_base_url(mut base_url: Url) -> Result<Url, CourseSelectionError> {
    if !matches!(base_url.scheme(), "http" | "https")
        || base_url.host_str().is_none()
        || !base_url.username().is_empty()
        || base_url.password().is_some()
        || base_url.query().is_some()
        || base_url.fragment().is_some()
        || base_url.path().contains("..")
    {
        return Err(CourseSelectionError::InvalidBaseUrl);
    }
    let path = base_url.path().trim_end_matches('/');
    let normalized = webvpn_mapping_root(path).unwrap_or_else(|| {
        if path.is_empty() {
            "/".to_owned()
        } else {
            format!("{path}/")
        }
    });
    base_url.set_path(&normalized);
    Ok(base_url)
}

fn webvpn_mapping_root(path: &str) -> Option<String> {
    let mut segments = path.split('/').filter(|s| !s.is_empty());
    let scheme = segments.next()?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let token = segments.next()?;
    Some(format!("/{scheme}/{token}/"))
}

fn default_charset_for_header(content_type: Option<&str>) -> &'static str {
    let Some(ct) = content_type else {
        return "gbk";
    };
    let lower = ct.to_ascii_lowercase();
    if lower.contains("utf-8") || lower.contains("utf8") {
        "utf-8"
    } else {
        "gbk"
    }
}

fn looks_like_login_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    host == "id.tsinghua.edu.cn"
        || path.contains("/login")
        || path.contains("j_acegi_login")
        || path.contains("xklogin")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BKS_SELECTED_FIXTURE: &str = r#"
    <html><head><meta charset="gbk"><title>已选课程</title></head>
    <body>
      <table class="table">
        <tr>
          <th>课程号</th><th>课序号</th><th>课程名</th><th>学分</th>
          <th>主讲教师</th><th>上课时间</th><th>上课地点</th><th>课程属性</th><th>选课状态</th>
        </tr>
        <tr>
          <td>30240243</td><td>0</td><td>编译原理</td><td>4.0</td>
          <td>张老师</td><td>星期一第2节(全周);星期三第2节(全周)</td><td>六教6A213</td><td>必修</td><td>已选</td>
        </tr>
        <tr>
          <td>00701032</td><td>2</td><td>乒乓球(男)</td><td>1.0</td>
          <td>李教练</td><td>星期四第3节(1-16周)</td><td>西体育馆</td><td>体育</td><td>中签</td>
        </tr>
      </table>
    </body></html>
    "#;

    const BKS_WISH_FIXTURE: &str = r#"
    <html><body>
      <table>
        <tr>
          <th>课程号</th><th>课序号</th><th>课程名</th><th>学分</th>
          <th>志愿</th><th>主讲教师</th><th>选课状态</th><th>选课说明</th>
        </tr>
        <tr>
          <td>40240513</td><td>0</td><td>人工智能导论</td><td>3.0</td>
          <td>第一志愿</td><td>王老师</td><td>待抽签</td><td>限选80人</td>
        </tr>
      </table>
    </body></html>
    "#;

    const BKS_CATALOG_FIXTURE: &str = r#"
    <html><body>
      <table id="catalog">
        <tr>
          <th>开课系</th><th>课程号</th><th>课序号</th><th>课程名</th>
          <th>学分</th><th>主讲教师</th><th>本科生课容量</th><th>本科生课余量</th>
          <th>上课时间</th><th>课程特色</th><th>选课文字说明</th>
        </tr>
        <tr>
          <td>计算机系</td><td>30240184</td><td>0</td><td>数据结构</td>
          <td>4.0</td><td>邓老师</td><td>150</td><td>12</td>
          <td>星期二第2节(全周)</td><td>核心课</td><td>面向对象编程基础</td>
        </tr>
        <tr>
          <td>软件学院</td><td>34100325</td><td>1</td><td>软件工程</td>
          <td>3.0</td><td>刘老师</td><td>120</td><td>0</td>
          <td>星期四第4节(全周)</td><td>专业必修</td><td>-</td>
        </tr>
      </table>
    </body></html>
    "#;

    const YJS_SELECTED_FIXTURE: &str = r#"
    <html><body>
      <table>
        <tr>
          <th>开课单位</th><th>课程号</th><th>课序号</th><th>课程名称</th>
          <th>学分</th><th>任课教师</th><th>上课时间及地点</th><th>课程类别</th><th>选课状态</th>
        </tr>
        <tr>
          <td>计算机系</td><td>80240483</td><td>0</td><td>高等计算机网络</td>
          <td>3.0</td><td>徐老师</td><td>星期三第6节(全周) 六教6B301</td><td>学位课</td><td>已通过</td>
        </tr>
      </table>
    </body></html>
    "#;

    const YJS_CATALOG_FIXTURE: &str = r#"
    <html><body>
      <table>
        <tr>
          <th>开课院系</th><th>课程号</th><th>课序号</th><th>课程名称</th>
          <th>学分</th><th>任课教师</th><th>课容量</th><th>已选人数</th><th>上课时间</th>
        </tr>
        <tr>
          <td>交叉信息院</td><td>84120023</td><td>0</td><td>量子计算导论</td>
          <td>3.0</td><td>段老师</td><td>60</td><td>48</td><td>星期五第3节(1-16周)</td>
        </tr>
      </table>
    </body></html>
    "#;

    #[test]
    fn parses_undergraduate_selected_courses_and_wish_list() {
        let selected =
            parse_selected_courses_html(BKS_SELECTED_FIXTURE, CourseSelectionStage::Undergraduate)
                .expect("should parse undergraduate selected courses");
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].course_code, "30240243");
        assert_eq!(selected[0].course_name, "编译原理");
        assert_eq!(selected[0].credits, Some(4.0));
        assert_eq!(selected[0].location.as_deref(), Some("六教6A213"));
        assert_eq!(selected[0].status, CourseSelectionStatus::Selected);
        assert_eq!(selected[1].status, CourseSelectionStatus::Selected);

        let wishes = parse_wish_list_html(BKS_WISH_FIXTURE).expect("should parse wish list");
        assert_eq!(wishes.len(), 1);
        assert_eq!(wishes[0].course_code, "40240513");
        assert_eq!(wishes[0].priority_tier.as_deref(), Some("第一志愿"));
        assert_eq!(wishes[0].status, CourseSelectionStatus::PendingLottery);
        assert_eq!(wishes[0].remark.as_deref(), Some("限选80人"));
    }

    #[test]
    fn parses_undergraduate_and_graduate_course_catalogs() {
        let bks =
            parse_course_catalog_html(BKS_CATALOG_FIXTURE, CourseSelectionStage::Undergraduate)
                .expect("should parse bks catalog");
        assert_eq!(bks.len(), 2);
        assert_eq!(bks[0].department.as_deref(), Some("计算机系"));
        assert_eq!(bks[0].course_code, "30240184");
        assert_eq!(bks[0].capacity, Some(150));
        assert_eq!(bks[0].remaining_seats, Some(12));
        assert_eq!(bks[1].remark, None);

        let yjs = parse_course_catalog_html(YJS_CATALOG_FIXTURE, CourseSelectionStage::Graduate)
            .expect("should parse yjs catalog");
        assert_eq!(yjs.len(), 1);
        assert_eq!(yjs[0].stage, CourseSelectionStage::Graduate);
        assert_eq!(yjs[0].course_name, "量子计算导论");
        assert_eq!(yjs[0].capacity, Some(60));
        assert_eq!(yjs[0].enrolled_count, Some(48));
        assert_eq!(yjs[0].remaining_seats, Some(12));
    }

    #[test]
    fn parses_graduate_selected_courses() {
        let selected =
            parse_selected_courses_html(YJS_SELECTED_FIXTURE, CourseSelectionStage::Graduate)
                .expect("should parse graduate selected courses");
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].stage, CourseSelectionStage::Graduate);
        assert_eq!(selected[0].course_code, "80240483");
        assert_eq!(selected[0].department.as_deref(), Some("计算机系"));
        assert_eq!(selected[0].status, CourseSelectionStatus::Selected);
    }

    #[test]
    fn detects_expired_and_webvpn_login_pages() {
        let expired = "<html><body>用户登陆超时或访问内容不存在</body></html>";
        assert_eq!(
            parse_selected_courses_html(expired, CourseSelectionStage::Undergraduate),
            Err(CourseSelectionParseError::ExpiredPage)
        );

        let login = "<html><title>清华大学WebVPN</title><body>请登录</body></html>";
        assert_eq!(
            parse_course_catalog_html(login, CourseSelectionStage::Graduate),
            Err(CourseSelectionParseError::LoginPage)
        );
    }

    #[test]
    fn normalizes_direct_and_webvpn_urls_and_builds_catalog_query() {
        let direct = normalize_base_url(Url::parse(DEFAULT_UNDERGRADUATE_XK_BASE_URL).unwrap())
            .unwrap();
        assert_eq!(direct.as_str(), "https://zhjwxk.cic.tsinghua.edu.cn/");

        let webvpn = normalize_base_url(
            Url::parse("https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421/xkBks.vxkBksXkbBs.do")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            webvpn.as_str(),
            "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421/"
        );

        let query = CourseCatalogQuery::new("2025-2026-2")
            .with_course_name("数据结构")
            .with_instructor("邓")
            .with_page(2);
        let form = query
            .to_form_params(CourseSelectionStage::Undergraduate)
            .unwrap();
        assert!(form.contains(&("m".to_owned(), "kkxxSearch".to_owned())));
        assert!(form.contains(&("p_xnxq".to_owned(), "2025-2026-2".to_owned())));
        assert!(form.contains(&("p_kcm".to_owned(), "数据结构".to_owned())));
        assert!(form.contains(&("page".to_owned(), "2".to_owned())));
    }

    #[test]
    fn parse_selected_courses_handles_nested_layout_table_and_split_header_table() {
        // Nested layout table wrapping the actual selected-courses table
        let nested_html = r#"
        <html><body>
        <table class="outer_layout">
            <tr><td>
                <table class="inner_data">
                    <thead>
                        <tr><th>课程号</th><th>课序号</th><th>课程名</th><th>学分</th><th>主讲教师</th><th>选课状态</th></tr>
                    </thead>
                    <tbody>
                        <tr><td>30240243</td><td>0</td><td>操作系统</td><td>3.0</td><td>陈渝</td><td>已选上</td></tr>
                    </tbody>
                </table>
            </td></tr>
        </table>
        </body></html>
        "#;
        let records = parse_selected_courses_html(nested_html, CourseSelectionStage::Undergraduate)
            .expect("nested layout table should parse");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].course_code, "30240243");
        assert_eq!(records[0].course_name, "操作系统");
        assert_eq!(records[0].status, CourseSelectionStatus::Selected);

        // Split fixed-header table_t + body table_h
        let split_html = r#"
        <html><body>
        <table id="table_t">
            <tr><th>课程号</th><th>课序号</th><th>课程名</th><th>学分</th><th>选课状态</th></tr>
        </table>
        <div class="scroll">
            <table id="table_h">
                <tr><td>80240343</td><td>1</td><td>高级计算机网络</td><td>3.0</td><td>待抽签</td></tr>
            </table>
        </div>
        </body></html>
        "#;
        let split_records = parse_selected_courses_html(split_html, CourseSelectionStage::Graduate)
            .expect("split header/body tables should parse");
        assert_eq!(split_records.len(), 1);
        assert_eq!(split_records[0].course_code, "80240343");
        assert_eq!(split_records[0].status, CourseSelectionStatus::PendingLottery);
    }

    #[test]
    fn parse_course_catalog_handles_empty_result_and_closed_window_without_missing_table() {
        let empty_html = r#"<html><body><div class="msg">没有符合条件的记录</div></body></html>"#;
        let entries = parse_course_catalog_html(empty_html, CourseSelectionStage::Undergraduate)
            .expect("empty result page should return empty vec");
        assert!(entries.is_empty());

        let closed_html = r#"<html><body><p>当前非选课时间，暂未开放选课查询</p></body></html>"#;
        let selected = parse_selected_courses_html(closed_html, CourseSelectionStage::Undergraduate)
            .expect("closed window page should return empty vec");
        assert!(selected.is_empty());
    }

    #[test]
    fn parses_live_graduate_selected_courses_list_and_omits_method_param() {
        assert_eq!(YJS_SELECTED_COURSES_METHOD, "");

        let live_yjs_html = r#"<html><body>
        <table border="0" cellpadding="0" cellspacing="1">
          <tr class="trr1">
            <td><span class="trunk">学号</span></td>
            <td><span class="trunk">姓名</span></td>
            <td><span class="trunk">课程名</span></td>
            <td><span class="trunk">课程号</span></td>
            <td><span class="trunk">课序号</span></td>
            <td><span class="trunk">课程性质</span></td>
            <td><span class="trunk">选课状态</span></td>
            <td><span class="trunk">任课教师</span></td>
            <td><span class="trunk">上课时间</span></td>
            <td><span class="trunk">学分</span></td>
            <td><span class="trunk">是否优先</span></td>
            <td><span class="trunk">重修重考标志</span></td>
            <td><span class="trunk">选课文字说明</span></td>
          </tr>
          <tr class="trr2">
            <td>2026213469</td>
            <td>张旭东</td>
            <td>软件需求工程</td>
            <td>84100102</td>
            <td>0</td>
            <td>学位课</td>
            <td></td>
            <td>刘璘</td>
            <td>3-6(全周)</td>
            <td>2</td>
            <td>是</td>
            <td></td>
            <td>优先:软件学院学生选课</td>
          </tr>
        </table>
        </body></html>"#;

        let records = parse_selected_courses_html(live_yjs_html, CourseSelectionStage::Graduate)
            .expect("live graduate selected courses list should parse");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].course_code, "84100102");
        assert_eq!(records[0].course_sequence, "0");
        assert_eq!(records[0].course_name, "软件需求工程");
        assert_eq!(records[0].instructor.as_deref(), Some("刘璘"));
        assert_eq!(records[0].credits, Some(2.0));
        assert_eq!(records[0].priority_tier.as_deref(), Some("是"));
        assert_eq!(records[0].remark.as_deref(), Some("优先:软件学院学生选课"));

        let empty_next_term = r#"<html><body>
        <table border="0" cellpadding="0" cellspacing="1">
          <tr class="trr1">
            <td><span class="trunk">学号</span></td>
            <td><span class="trunk">姓名</span></td>
            <td><span class="trunk">课程名</span></td>
            <td><span class="trunk">课程号</span></td>
            <td><span class="trunk">课序号</span></td>
            <td><span class="trunk">课程性质</span></td>
            <td><span class="trunk">选课志愿</span></td>
            <td><span class="trunk">任课教师</span></td>
            <td><span class="trunk">上课时间</span></td>
            <td><span class="trunk">学分</span></td>
            <td><span class="trunk">是否优先</span></td>
            <td><span class="trunk">重修重考标志</span></td>
            <td><span class="trunk">选课文字说明</span></td>
          </tr>
        </table>
        </body></html>"#;
        let empty_records =
            parse_selected_courses_html(empty_next_term, CourseSelectionStage::Graduate)
                .expect("empty next-term graduate table should parse as empty");
        assert!(empty_records.is_empty());
    }

    #[test]
    fn parses_graduate_table_with_thead_and_direct_tr_rows_without_tbody() {
        let html = r#"
            <html><body>
            <table class="table">
                <thead>
                    <tr>
                        <th>课程编号</th><th>课序号</th><th>课程名称</th><th>学分</th><th>主讲教师</th><th>选课状态</th>
                    </tr>
                </thead>
                <tr>
                    <td>80240483</td><td>0</td><td>高等计算机网络</td><td>3.0</td><td>李教授</td><td>已选</td>
                </tr>
            </table>
            </body></html>
        "#;
        let selected =
            parse_selected_courses_html(html, CourseSelectionStage::Graduate)
                .expect("should parse thead + direct tr rows");
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].course_code, "80240483");
        assert_eq!(selected[0].course_name, "高等计算机网络");
        assert_eq!(selected[0].credits, Some(3.0));
    }

    #[test]
    fn treats_graduate_empty_selection_notice_as_empty_list() {
        let html = "<html><body><div>您本学期尚未选课（共0门课程）</div></body></html>";
        let selected =
            parse_selected_courses_html(html, CourseSelectionStage::Graduate)
                .expect("empty selection notice should return empty Vec");
        assert!(selected.is_empty());
    }
}
