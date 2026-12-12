//! Read-only course announcements from Web Learning.
//!
//! Learn course announcements are a different service surface from INFO news.
//! The current public Learn client uses one POST endpoint for the active list
//! and one for expired announcements, with the course id encoded in the
//! `aoData` form field.  This module keeps that route/body contract and the
//! response proof in Rust.  It never falls back to INFO data or treats a
//! missing collection as an empty result.

use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Utc};
use reqwest::{
    StatusCode, Url,
    header::{CONTENT_TYPE, LOCATION},
};
use scraper::{ElementRef, Html, Node, Selector};
use serde::Serialize;
use serde_json::{Map, Value};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    captcha_image,
    learn_client::{
        LearnClient, LearnClientError, LearnPageClassification, decode_learn_html,
        is_login_failure_message,
    },
    learn_file_download::{LearnFileDownloadError, checked_destination},
    learn_files::suggested_filename,
    protocol::{CourseRole, ServiceId},
    session::BoundCsrfToken,
    telemetry::timing::{
        BoundedBodyError, BoundedStreamError, read_bounded_bytes, stream_bounded_to_writer,
    },
    transport::{CampusHttpTransport, TransportError},
    webvpn_url::{
        decoded_webvpn_navigation_path, endpoint_is_allowed, resolve_endpoint,
        resolve_endpoint_or_absolute, same_origin,
    },
};

const BEIJING_OFFSET_SECONDS: i32 = 8 * 60 * 60;
const MAX_ID_CHARS: usize = 256;
const MAX_ATTACHMENT_NAME_CHARS: usize = 512;
const MAX_ATTACHMENT_SIZE_CHARS: usize = 64;
const MAX_DETAIL_HTML_BYTES: usize = 4 * 1024 * 1024;
const MAX_PARSED_BLOCKS: usize = 500;
const MAX_PARSED_SPANS_PER_BLOCK: usize = 256;
const MAX_PARSED_TOTAL_SPANS: usize = 4096;
const MAX_PARSED_IMAGES: usize = 32;
const MAX_PARSED_DEPTH: usize = 64;
const MAX_INLINE_IMAGE_BYTES: usize = 12 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 8192;
const MAX_IMAGE_PIXELS: u64 = 32 * 1024 * 1024;
const MAX_ATTACHMENT_DOWNLOAD_BYTES: usize = 512 * 1024 * 1024;
const MAX_LINK_URL_BYTES: usize = 4096;
const MAX_ALT_CHARS: usize = 512;
const MAX_SPAN_TEXT_BYTES: usize = 128 * 1024;

/// Active student course announcements.
pub const STUDENT_ACTIVE_PATH: &str = "/b/wlxt/kcgg/wlkc_ggb/student/pageListXsbyWgq";
/// Expired student course announcements.
pub const STUDENT_EXPIRED_PATH: &str = "/b/wlxt/kcgg/wlkc_ggb/student/pageListXsbyYgq";
/// Active teacher/TA course announcements.
pub const TEACHER_ACTIVE_PATH: &str = "/b/wlxt/kcgg/wlkc_ggb/teacher/pageListbyWgq";
/// Expired teacher/TA course announcements.
pub const TEACHER_EXPIRED_PATH: &str = "/b/wlxt/kcgg/wlkc_ggb/teacher/pageListbyYgq";
/// Student course announcement detail route (also marks the announcement read on server).
pub const STUDENT_DETAIL_PATH: &str = "/f/wlxt/kcgg/wlkc_ggb/student/beforeViewXs";
/// Teacher/TA course announcement detail route.
pub const TEACHER_DETAIL_PATH: &str = "/f/wlxt/kcgg/wlkc_ggb/teacher/beforeViewJs";

/// The two list responses that the public Learn client combines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnAnnouncementBucket {
    Active,
    Expired,
}

impl LearnAnnouncementBucket {
    fn path(self, role: CourseRole) -> &'static str {
        match (role, self) {
            (CourseRole::Student, Self::Active) => STUDENT_ACTIVE_PATH,
            (CourseRole::Student, Self::Expired) => STUDENT_EXPIRED_PATH,
            (CourseRole::Teacher, Self::Active) => TEACHER_ACTIVE_PATH,
            (CourseRole::Teacher, Self::Expired) => TEACHER_EXPIRED_PATH,
        }
    }

    fn is_expired(self) -> bool {
        matches!(self, Self::Expired)
    }
}

/// Configuration for one role-specific Learn announcement source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnAnnouncementConfig {
    pub role: CourseRole,
    pub csrf_parameter: String,
}

impl LearnAnnouncementConfig {
    pub fn new(role: CourseRole) -> Self {
        Self {
            role,
            csrf_parameter: "_csrf".to_owned(),
        }
    }

    pub fn with_csrf_parameter(
        mut self,
        parameter: impl Into<String>,
    ) -> Result<Self, LearnAnnouncementError> {
        let parameter = parameter.into();
        validate_parameter_name(&parameter)?;
        self.csrf_parameter = parameter;
        Ok(self)
    }
}

/// A request plan exposes the non-secret wire shape for fixture tests and
/// callers that need to inspect a request before execution.  The CSRF value
/// itself is deliberately not stored in the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnAnnouncementRequestPlan {
    pub method: LearnAnnouncementRequestMethod,
    pub endpoint: Url,
    pub path: String,
    pub bucket: LearnAnnouncementBucket,
    pub role: CourseRole,
    pub course_id: String,
    pub csrf_parameter: String,
    pub form: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnAnnouncementRequestMethod {
    Post,
}

/// A normalized course announcement.  `content` is decoded from the
/// service's base64 field when present; the source does not log it and its
/// Debug implementation reports only whether content was present.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct LearnAnnouncement {
    pub course_id: String,
    pub announcement_id: String,
    pub title: String,
    pub publisher: Option<String>,
    pub content: Option<String>,
    pub published_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub read: Option<bool>,
    pub important: Option<bool>,
    pub favorited: Option<bool>,
    pub comment: Option<String>,
    pub attachment_name: Option<String>,
    pub expired: bool,
}

impl fmt::Debug for LearnAnnouncement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnAnnouncement")
            .field("course_id", &self.course_id)
            .field("announcement_id", &self.announcement_id)
            .field("title", &self.title)
            .field("publisher", &self.publisher)
            .field("content_present", &self.content.is_some())
            .field("published_at", &self.published_at)
            .field("expires_at", &self.expires_at)
            .field("read", &self.read)
            .field("important", &self.important)
            .field("favorited", &self.favorited)
            .field("comment_present", &self.comment.is_some())
            .field("attachment_name", &self.attachment_name)
            .field("expired", &self.expired)
            .finish()
    }
}

/// Structured, bounded representation of an announcement HTML body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedAnnouncementBody {
    pub blocks: Vec<AnnouncementBlock>,
    pub images: Vec<AnnouncementImageSource>,
}

/// One block element extracted from an announcement HTML body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnouncementBlock {
    Paragraph {
        spans: Vec<AnnouncementInlineSpan>,
    },
    ListItem {
        spans: Vec<AnnouncementInlineSpan>,
    },
    Image {
        image_index: usize,
        alt: Option<String>,
    },
}

/// One inline span inside a paragraph or list item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnouncementInlineSpan {
    Text { text: String },
    Link { label: String, url: String },
}

/// Source material for one inline announcement image. Raw URLs stay inside Rust
/// and are exposed to Flutter only through short-lived opaque UUID selectors.
#[derive(Clone, PartialEq, Eq)]
pub enum AnnouncementImageSource {
    InlineBytes { mime_type: String, bytes: Vec<u8> },
    AuthenticatedUrl { url: Url },
}

impl fmt::Debug for AnnouncementImageSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InlineBytes { mime_type, bytes } => formatter
                .debug_struct("AnnouncementImageSource::InlineBytes")
                .field("mime_type", mime_type)
                .field("bytes_len", &bytes.len())
                .finish(),
            Self::AuthenticatedUrl { url } => formatter
                .debug_struct("AnnouncementImageSource::AuthenticatedUrl")
                .field("origin", &url.origin().ascii_serialization())
                .field("path_len", &url.path().len())
                .finish(),
        }
    }
}

/// Verified attachment metadata extracted from a Learn announcement detail page.
/// `download_url` stays inside Rust and never crosses the FRB boundary.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnAnnouncementAttachment {
    pub download_url: Url,
    pub name: String,
    pub suggested_filename: String,
    pub size: Option<String>,
}

impl fmt::Debug for LearnAnnouncementAttachment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnAnnouncementAttachment")
            .field("origin", &self.download_url.origin().ascii_serialization())
            .field("name", &self.name)
            .field("suggested_filename", &self.suggested_filename)
            .field("size", &self.size)
            .finish()
    }
}

/// Verified announcement detail returned by `beforeViewXs` / `beforeViewJs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnAnnouncementDetail {
    pub course_id: String,
    pub announcement_id: String,
    pub body_html: Option<String>,
    pub parsed_body: ParsedAnnouncementBody,
    pub attachment: Option<LearnAnnouncementAttachment>,
    pub marked_read: bool,
}

/// Verified raster bytes for one inline announcement image.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnAnnouncementImage {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for LearnAnnouncementImage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnAnnouncementImage")
            .field("mime_type", &self.mime_type)
            .field("bytes_len", &self.bytes.len())
            .finish()
    }
}

#[derive(Debug, Error)]
pub enum LearnAnnouncementError {
    #[error("learn announcement course id is empty")]
    EmptyCourseId,

    #[error("learn announcement course id contains a control character")]
    InvalidCourseId,

    #[error("learn announcement id is empty")]
    EmptyAnnouncementId,

    #[error("learn announcement id is invalid")]
    InvalidAnnouncementId,

    #[error("learn announcement CSRF token is not configured")]
    MissingCsrf,

    #[error("learn announcement CSRF token belongs to another service")]
    ForeignCsrf,

    #[error("learn announcement CSRF parameter is invalid")]
    InvalidCsrfParameter,

    #[error("learn announcement route is invalid: {0}")]
    InvalidRoute(String),

    #[error("learn announcement role {configured:?} does not match Learn client role {learn:?}")]
    RoleMismatch {
        learn: CourseRole,
        configured: CourseRole,
    },

    #[error(transparent)]
    LearnClient(#[from] LearnClientError),

    #[error(transparent)]
    Transport(#[from] TransportError),

    #[error("learn announcement session has expired")]
    SessionExpired,

    #[error("learn announcement request returned HTTP {status}")]
    HttpStatus { status: StatusCode },

    #[error("learn announcement lists contain conflicting records")]
    ConflictingRecords,

    #[error("learn announcement response exceeded the bounded limit")]
    ResponseTooLarge,

    #[error("learn announcement detail response was empty or invalid")]
    InvalidDetail,

    #[error("learn announcement image exceeded the 12 MiB limit")]
    ImageTooLarge,

    #[error("learn announcement image response was not a valid bounded raster")]
    InvalidImage,

    #[error("learn announcement attachment exceeded the 512 MiB limit")]
    AttachmentTooLarge,

    #[error("learn announcement attachment returned an unverified body")]
    InvalidAttachmentContent,

    #[error("learn announcement attachment destination already exists")]
    DestinationExists,

    #[error("learn announcement attachment destination could not be written")]
    Storage,

    #[error(transparent)]
    Parse(#[from] LearnAnnouncementParseError),
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LearnAnnouncementParseError {
    #[error("announcement response JSON could not be decoded: {message}")]
    Decode { message: String },

    #[error("announcement response root must be an object")]
    InvalidRoot,

    #[error("announcement response result is not success: {message}")]
    BusinessFailure { message: String },

    #[error("announcement response object must contain aaData or resultsList")]
    MissingCollection,

    #[error("announcement response collection must be an array")]
    InvalidCollection,

    #[error("announcement record at index {index} must be an object")]
    InvalidRecord { index: usize },

    #[error("announcement record at index {index} is missing {field}")]
    MissingField { index: usize, field: &'static str },

    #[error("announcement record at index {index} has an invalid {field}")]
    InvalidField { index: usize, field: &'static str },

    #[error("announcement record at index {index} belongs to course {actual}, expected {expected}")]
    CourseMismatch {
        index: usize,
        expected: String,
        actual: String,
    },

    #[error("announcement record at index {index} has an invalid {field} timestamp")]
    InvalidTimestamp { index: usize, field: &'static str },
}

/// A Cookie-aware, read-only Learn announcement adapter.
pub struct LearnAnnouncementSource {
    learn: LearnClient,
    transport: CampusHttpTransport,
    config: LearnAnnouncementConfig,
    csrf: Option<BoundCsrfToken>,
}

impl Clone for LearnAnnouncementSource {
    fn clone(&self) -> Self {
        Self {
            learn: self.learn.clone(),
            transport: self.transport.clone(),
            config: self.config.clone(),
            csrf: self.csrf.clone(),
        }
    }
}

impl LearnAnnouncementSource {
    pub fn new(learn: LearnClient, transport: CampusHttpTransport) -> Self {
        let config = LearnAnnouncementConfig::new(learn.config().role());
        Self {
            learn,
            transport,
            config,
            csrf: None,
        }
    }

    pub fn with_config(
        learn: LearnClient,
        transport: CampusHttpTransport,
        config: LearnAnnouncementConfig,
    ) -> Result<Self, LearnAnnouncementError> {
        validate_parameter_name(&config.csrf_parameter)?;
        let learn_role = learn.config().role();
        if config.role != learn_role {
            return Err(LearnAnnouncementError::RoleMismatch {
                learn: learn_role,
                configured: config.role,
            });
        }
        Ok(Self {
            learn,
            transport,
            config,
            csrf: None,
        })
    }

    pub fn learn(&self) -> &LearnClient {
        &self.learn
    }

    pub fn config(&self) -> &LearnAnnouncementConfig {
        &self.config
    }

    pub fn with_csrf(&mut self, csrf: BoundCsrfToken) -> Result<(), LearnAnnouncementError> {
        if csrf.service() != ServiceId::Learn {
            return Err(LearnAnnouncementError::ForeignCsrf);
        }
        self.csrf = Some(csrf);
        Ok(())
    }

    pub fn request_plan(
        &self,
        course_id: &str,
        bucket: LearnAnnouncementBucket,
    ) -> Result<LearnAnnouncementRequestPlan, LearnAnnouncementError> {
        validate_course_id(course_id)?;
        let path = bucket.path(self.config.role);
        let endpoint = self
            .learn
            .resolve_endpoint(path)
            .map_err(|error| LearnAnnouncementError::InvalidRoute(error.to_string()))?;
        let ao_data = serde_json::to_string(&[serde_json::json!({
            "name": "wlkcid",
            "value": course_id,
        })])
        .expect("the announcement form contains only serializable literals");
        Ok(LearnAnnouncementRequestPlan {
            method: LearnAnnouncementRequestMethod::Post,
            endpoint,
            path: path.to_owned(),
            bucket,
            role: self.config.role,
            course_id: course_id.to_owned(),
            csrf_parameter: self.config.csrf_parameter.clone(),
            form: vec![("aoData".to_owned(), ao_data)],
        })
    }

    /// Reads active and expired announcements for one course. Both requests
    /// must return a verified Learn success envelope; a failure in either
    /// bucket fails the operation instead of returning partial or fabricated
    /// data.
    pub async fn list_course(
        &self,
        course_id: &str,
    ) -> Result<Vec<LearnAnnouncement>, LearnAnnouncementError> {
        validate_course_id(course_id)?;
        let mut announcements = self
            .fetch_bucket(course_id, LearnAnnouncementBucket::Active)
            .await?;
        announcements.extend(
            self.fetch_bucket(course_id, LearnAnnouncementBucket::Expired)
                .await?,
        );

        let mut seen = BTreeMap::new();
        let mut unique: Vec<LearnAnnouncement> = Vec::new();
        for item in announcements {
            if let Some(index) = seen.get(&item.announcement_id).copied() {
                if unique[index] != item {
                    return Err(LearnAnnouncementError::ConflictingRecords);
                }
            } else {
                seen.insert(item.announcement_id.clone(), unique.len());
                unique.push(item);
            }
        }
        let mut announcements = unique;
        announcements.sort_by(|left, right| {
            right
                .published_at
                .cmp(&left.published_at)
                .then_with(|| left.announcement_id.cmp(&right.announcement_id))
        });
        Ok(announcements)
    }

    /// Fetches one announcement's detail page (`beforeViewXs` / `beforeViewJs`),
    /// which marks it read on the server, extracts any attachment download link
    /// and metadata, and parses the body HTML into structured blocks & inline
    /// image references.
    pub async fn fetch_detail(
        &self,
        course_id: &str,
        announcement_id: &str,
        fallback_body_html: Option<&str>,
        fallback_attachment_name: Option<&str>,
    ) -> Result<LearnAnnouncementDetail, LearnAnnouncementError> {
        let csrf = self
            .csrf
            .as_ref()
            .ok_or(LearnAnnouncementError::MissingCsrf)?;
        fetch_announcement_detail(
            &self.learn,
            &self.transport,
            csrf,
            course_id,
            announcement_id,
            fallback_body_html,
            fallback_attachment_name,
        )
        .await
    }

    async fn fetch_bucket(
        &self,
        course_id: &str,
        bucket: LearnAnnouncementBucket,
    ) -> Result<Vec<LearnAnnouncement>, LearnAnnouncementError> {
        let csrf = self
            .csrf
            .as_ref()
            .ok_or(LearnAnnouncementError::MissingCsrf)?;
        let plan = self.request_plan(course_id, bucket)?;
        let mut endpoint = plan.endpoint.clone();
        endpoint
            .query_pairs_mut()
            .append_pair(&plan.csrf_parameter, csrf.as_csrf_token().as_str());
        let form = AnnouncementPageListForm {
            ao_data: plan.form[0].1.clone(),
        };
        let request = self
            .transport
            .client()
            .post(endpoint)
            .header("Content-Type", LEARN_FORM_CONTENT_TYPE)
            .body(form.multipart_body())
            .build()
            .map_err(|error| LearnAnnouncementError::Transport(TransportError::Request(error)))?;
        let response =
            self.transport.execute(request).await.map_err(|error| {
                LearnAnnouncementError::Transport(TransportError::Request(error))
            })?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| LearnAnnouncementError::LearnClient(LearnClientError::UnexpectedOrigin))?;
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| LearnAnnouncementError::Transport(TransportError::Decode(error)))?;

        let mapped = self.learn.map_html_response_with_redirect(
            status,
            Some(&final_url),
            redirect_location.as_deref(),
            &body,
        )?;
        if matches!(
            mapped.classification,
            LearnPageClassification::LoginExpired(_)
        ) {
            return Err(LearnAnnouncementError::SessionExpired);
        }
        if endpoint_is_allowed(&self.learn.config().base_url, &final_url)
            && final_url.path() != plan.endpoint.path()
        {
            return Err(LearnAnnouncementError::InvalidRoute(
                "announcement response ended outside the requested endpoint".to_owned(),
            ));
        }
        if endpoint_is_allowed(&self.learn.config().base_url, &final_url)
            && !query_matches_exactly(
                &final_url,
                &[(plan.csrf_parameter.as_str(), csrf.as_csrf_token().as_str())],
            )
        {
            return Err(LearnAnnouncementError::InvalidRoute(
                "announcement response did not retain the bound CSRF query".to_owned(),
            ));
        }
        if status != StatusCode::OK {
            return Err(LearnAnnouncementError::HttpStatus { status });
        }

        parse_announcement_list(&body, course_id, bucket).map_err(|error| match error {
            // Some AJAX responses expose only `result: error` plus a login
            // message. Keep that state recoverable even if the page
            // classifier did not see the marker (for example, a deployment
            // used a non-default message field).
            LearnAnnouncementParseError::BusinessFailure { ref message }
                if is_login_failure_message(message) =>
            {
                LearnAnnouncementError::SessionExpired
            }
            error => LearnAnnouncementError::Parse(error),
        })
    }
}

// Keep the field value in the multipart part itself. A plain token boundary
// is accepted by the deployed multipart parser and makes the wire contract
// unambiguous for request inspection and retries.
const LEARN_FORM_BOUNDARY: &str = "----THYouLearnFormBoundary7ma4YWxkTrZu0gW";
const LEARN_FORM_CONTENT_TYPE: &str =
    "multipart/form-data; boundary=----THYouLearnFormBoundary7ma4YWxkTrZu0gW";

#[derive(Debug, Clone, PartialEq, Eq)]
struct AnnouncementPageListForm {
    ao_data: String,
}

impl AnnouncementPageListForm {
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

/// Parses one redacted Learn announcement-list response. A successful empty
/// list is valid only when the server explicitly returns the expected wrapper
/// and an explicit `aaData` array.
pub fn parse_announcement_list(
    body: &str,
    course_id: &str,
    bucket: LearnAnnouncementBucket,
) -> Result<Vec<LearnAnnouncement>, LearnAnnouncementParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        validate_course_id(course_id).map_err(|error| match error {
            LearnAnnouncementError::EmptyCourseId | LearnAnnouncementError::InvalidCourseId => {
                LearnAnnouncementParseError::InvalidField {
                    index: 0,
                    field: "course id",
                }
            }
            _ => unreachable!("course-id validation has no other error variants"),
        })?;
        let value: Value =
            serde_json::from_str(body).map_err(|error| LearnAnnouncementParseError::Decode {
                message: error.to_string(),
            })?;
        let root = value
            .as_object()
            .ok_or(LearnAnnouncementParseError::InvalidRoot)?;
        if !root
            .get("result")
            .and_then(Value::as_str)
            .is_some_and(|value| value == "success")
        {
            return Err(LearnAnnouncementParseError::BusinessFailure {
                message: scalar_text(root.get("msg").or_else(|| root.get("message")))
                    .unwrap_or_else(|| "unknown learning response".to_owned()),
            });
        }

        let payload = root
            .get("object")
            .and_then(Value::as_object)
            .ok_or(LearnAnnouncementParseError::MissingCollection)?;
        // The student and teacher deployments have both used these two names for
        // the same DataTables collection. `aaData: null` has the same meaning as
        // an absent aaData in the public client, so only then do we fall back to
        // resultsList. A non-null wrong type is a protocol error, never `[]`.
        let rows = match payload.get("aaData") {
            Some(Value::Array(rows)) => rows,
            Some(Value::Null) | None => match payload.get("resultsList") {
                Some(Value::Array(rows)) => rows,
                Some(Value::Null) | None => {
                    return Err(LearnAnnouncementParseError::MissingCollection);
                }
                Some(_) => return Err(LearnAnnouncementParseError::InvalidCollection),
            },
            Some(_) => return Err(LearnAnnouncementParseError::InvalidCollection),
        };

        rows.iter()
            .enumerate()
            .map(|(index, value)| parse_announcement_record(value, index, course_id, bucket))
            .collect()
    })
}

fn parse_announcement_record(
    value: &Value,
    index: usize,
    course_id: &str,
    bucket: LearnAnnouncementBucket,
) -> Result<LearnAnnouncement, LearnAnnouncementParseError> {
    let object = value
        .as_object()
        .ok_or(LearnAnnouncementParseError::InvalidRecord { index })?;
    if let Some(actual_course_id) = response_course_id(object, index)?
        && actual_course_id != course_id
    {
        return Err(LearnAnnouncementParseError::CourseMismatch {
            index,
            expected: course_id.to_owned(),
            actual: actual_course_id,
        });
    }
    // These names come from the current Learn notification list response.
    // Generic `id`/`title` fields are deliberately excluded: accepting them
    // would turn an unrelated JSON object into an announcement.
    let announcement_id = required_scalar(object, &["ggid"], index, "announcement id")?;
    let title = required_text_scalar(object, &["bt"], index, "title")?;
    let published_raw =
        required_text_scalar(object, &["fbsj", "fbsjStr"], index, "published time")?;
    let published_at = parse_learning_datetime(&published_raw).ok_or(
        LearnAnnouncementParseError::InvalidTimestamp {
            index,
            field: "published time",
        },
    )?;
    let expires_at = parse_optional_timestamp(object, &["jzsj"], index, "expiration time")?;
    let content = parse_optional_content(object, index)?;
    let read = parse_optional_yes_no_flag(object, "sfyd", index, "read")?;
    let important = parse_optional_numeric_flag(object, "sfqd", index, "important")?;
    let favorited = parse_optional_yes_no_flag(object, "sfsc", index, "favorited")?;
    let attachment_name = parse_optional_attachment_name(object, index)?;

    Ok(LearnAnnouncement {
        course_id: course_id.to_owned(),
        announcement_id,
        title,
        publisher: first_scalar(object, &["fbrxm"]),
        content,
        published_at,
        expires_at,
        read,
        important,
        favorited,
        comment: first_text_scalar(object, &["bznr"]),
        attachment_name,
        expired: bucket.is_expired(),
    })
}

fn response_course_id(
    object: &Map<String, Value>,
    index: usize,
) -> Result<Option<String>, LearnAnnouncementParseError> {
    let Some(value) = object
        .iter()
        .find_map(|(key, value)| key.eq_ignore_ascii_case("wlkcid").then_some(value))
    else {
        // The list request already carries the course binding. The current
        // public client does not require this field to be echoed by every row.
        return Ok(None);
    };
    scalar_text(Some(value))
        .filter(|value| !value.trim().is_empty())
        .map(Some)
        .ok_or(LearnAnnouncementParseError::InvalidField {
            index,
            field: "course id",
        })
}

fn required_scalar(
    object: &Map<String, Value>,
    aliases: &[&str],
    index: usize,
    field: &'static str,
) -> Result<String, LearnAnnouncementParseError> {
    let Some(value) = aliases.iter().find_map(|alias| {
        object
            .iter()
            .find_map(|(key, value)| key.eq_ignore_ascii_case(alias).then_some(value))
    }) else {
        return Err(LearnAnnouncementParseError::MissingField { index, field });
    };
    scalar_text(Some(value))
        .filter(|value| !value.trim().is_empty())
        .ok_or(LearnAnnouncementParseError::InvalidField { index, field })
}

fn first_scalar(object: &Map<String, Value>, aliases: &[&str]) -> Option<String> {
    aliases.iter().find_map(|alias| {
        object.iter().find_map(|(key, value)| {
            if !key.eq_ignore_ascii_case(alias) {
                return None;
            }
            scalar_text(Some(value)).filter(|value| !value.trim().is_empty())
        })
    })
}

fn scalar_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(value) => Some(value.trim().to_owned()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn required_text_scalar(
    object: &Map<String, Value>,
    aliases: &[&str],
    index: usize,
    field: &'static str,
) -> Result<String, LearnAnnouncementParseError> {
    first_text_scalar(object, aliases)
        .ok_or(LearnAnnouncementParseError::MissingField { index, field })
}

fn first_text_scalar(object: &Map<String, Value>, aliases: &[&str]) -> Option<String> {
    aliases.iter().find_map(|alias| {
        object.iter().find_map(|(key, value)| {
            if !key.eq_ignore_ascii_case(alias) {
                return None;
            }
            match value {
                Value::String(value) if !value.trim().is_empty() => {
                    Some(crate::learn_client::decode_learn_html(value.trim()))
                }
                _ => None,
            }
        })
    })
}

fn parse_optional_timestamp(
    object: &Map<String, Value>,
    aliases: &[&str],
    index: usize,
    field: &'static str,
) -> Result<Option<DateTime<Utc>>, LearnAnnouncementParseError> {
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
    let Some(value) = scalar_text(Some(value)).filter(|value| !value.is_empty()) else {
        return Err(LearnAnnouncementParseError::InvalidTimestamp { index, field });
    };
    parse_learning_datetime(&value)
        .map(Some)
        .ok_or(LearnAnnouncementParseError::InvalidTimestamp { index, field })
}

fn parse_optional_content(
    object: &Map<String, Value>,
    index: usize,
) -> Result<Option<String>, LearnAnnouncementParseError> {
    if let Some(value) = object
        .iter()
        .find_map(|(key, value)| key.eq_ignore_ascii_case("ggnr").then_some(value))
        && !value.is_null()
    {
        let Some(raw) = value.as_str() else {
            return Err(LearnAnnouncementParseError::InvalidField {
                index,
                field: "content",
            });
        };
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let decoded = BASE64.decode(trimmed).map_err(|_| {
                LearnAnnouncementParseError::InvalidField {
                    index,
                    field: "content",
                }
            })?;
            let decoded = String::from_utf8(decoded).map_err(|_| {
                LearnAnnouncementParseError::InvalidField {
                    index,
                    field: "content",
                }
            })?;
            let decoded = decode_learn_html(&decoded);
            if !decoded.trim().is_empty() {
                return Ok(Some(decoded));
            }
        }
    }

    if let Some(value) = object
        .iter()
        .find_map(|(key, value)| key.eq_ignore_ascii_case("ggnrStr").then_some(value))
        && !value.is_null()
    {
        let Some(raw) = value.as_str() else {
            return Err(LearnAnnouncementParseError::InvalidField {
                index,
                field: "content",
            });
        };
        if !raw.trim().is_empty() {
            let decoded = decode_learn_html(raw);
            if !decoded.trim().is_empty() {
                return Ok(Some(decoded));
            }
        }
    }

    Ok(None)
}

fn parse_optional_attachment_name(
    object: &Map<String, Value>,
    index: usize,
) -> Result<Option<String>, LearnAnnouncementParseError> {
    for alias in ["fjmc", "fjbt"] {
        let Some(value) = object
            .iter()
            .find_map(|(key, value)| key.eq_ignore_ascii_case(alias).then_some(value))
        else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        let Some(raw) = value.as_str() else {
            return Err(LearnAnnouncementParseError::InvalidField {
                index,
                field: "attachment name",
            });
        };
        let decoded = decode_learn_html(raw.trim());
        let trimmed = decoded.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().count() > MAX_ATTACHMENT_NAME_CHARS
            || trimmed.chars().any(char::is_control)
        {
            return Err(LearnAnnouncementParseError::InvalidField {
                index,
                field: "attachment name",
            });
        }
        return Ok(Some(trimmed.to_owned()));
    }
    Ok(None)
}

fn parse_optional_yes_no_flag(
    object: &Map<String, Value>,
    field_name: &str,
    index: usize,
    field: &'static str,
) -> Result<Option<bool>, LearnAnnouncementParseError> {
    let Some(value) = object.get(field_name) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let parsed = match value {
        Value::String(value) => match value.trim() {
            "是" => Some(true),
            "否" => Some(false),
            _ => None,
        },
        _ => None,
    };
    parsed
        .ok_or(LearnAnnouncementParseError::InvalidField { index, field })
        .map(Some)
}

fn parse_optional_numeric_flag(
    object: &Map<String, Value>,
    field_name: &str,
    index: usize,
    field: &'static str,
) -> Result<Option<bool>, LearnAnnouncementParseError> {
    let Some(value) = object.get(field_name) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let parsed = match value {
        Value::Number(value) => match value.as_i64() {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        },
        Value::String(value) => match value.trim() {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        },
        _ => None,
    };
    parsed
        .ok_or(LearnAnnouncementParseError::InvalidField { index, field })
        .map(Some)
}

fn parse_learning_datetime(value: &str) -> Option<DateTime<Utc>> {
    if let Ok(value) = DateTime::parse_from_rfc3339(value) {
        return Some(value.with_timezone(&Utc));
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

fn validate_course_id(course_id: &str) -> Result<(), LearnAnnouncementError> {
    if course_id.trim().is_empty() {
        return Err(LearnAnnouncementError::EmptyCourseId);
    }
    if course_id.len() > MAX_ID_CHARS || course_id.chars().any(char::is_control) {
        return Err(LearnAnnouncementError::InvalidCourseId);
    }
    Ok(())
}

fn validate_announcement_id(announcement_id: &str) -> Result<(), LearnAnnouncementError> {
    if announcement_id.trim().is_empty() {
        return Err(LearnAnnouncementError::EmptyAnnouncementId);
    }
    if announcement_id.len() > MAX_ID_CHARS || announcement_id.chars().any(char::is_control) {
        return Err(LearnAnnouncementError::InvalidAnnouncementId);
    }
    Ok(())
}

fn validate_parameter_name(parameter: &str) -> Result<(), LearnAnnouncementError> {
    if parameter.trim().is_empty()
        || parameter
            .chars()
            .any(|character| character.is_control() || matches!(character, '&' | '='))
    {
        return Err(LearnAnnouncementError::InvalidCsrfParameter);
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

/// Converts raw announcement HTML into bounded structured content blocks and
/// collected inline image references.
///
/// - Safe `https://`, `http://`, and `mailto:` links are retained; relative
///   Learn links are resolved against `base_url` with `_csrf` stripped.
/// - Unsafe links (`javascript:`, `data:`, control characters, userinfo) are
///   downgraded to plain text labels.
/// - `data:image/{png,jpeg,jpg,gif,webp};base64,...` inline images are decoded
///   and validated against a 12 MiB cap + magic bytes + bounded dimensions.
/// - Same-origin/WebVPN-scoped `<img src="...">` references are stored as
///   `AuthenticatedUrl` (with `_csrf` stripped). External `http(s)` image URLs
///   never receive Learn cookies or `_csrf`; they are downgraded to safe link
///   spans instead.
pub fn parse_announcement_html(html: &str, base_url: &Url) -> ParsedAnnouncementBody {
    if html.trim().is_empty() {
        return ParsedAnnouncementBody::default();
    }
    let fragment = Html::parse_fragment(html);
    let root = fragment.root_element();

    let has_child_elements = root
        .children()
        .any(|child| ElementRef::wrap(child).is_some());
    if !has_child_elements {
        return parse_plain_text_body(html);
    }

    let mut walker = HtmlBodyWalker::new(base_url);
    walker.walk_children(root, 0, false, false);
    walker.finish()
}

fn parse_plain_text_body(raw: &str) -> ParsedAnnouncementBody {
    let mut blocks = Vec::new();
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    for line in normalized.split('\n') {
        if blocks.len() >= MAX_PARSED_BLOCKS {
            break;
        }
        let cleaned = collapse_horizontal_whitespace(line);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        blocks.push(AnnouncementBlock::Paragraph {
            spans: vec![AnnouncementInlineSpan::Text {
                text: truncate_utf8(trimmed, MAX_SPAN_TEXT_BYTES),
            }],
        });
    }
    ParsedAnnouncementBody {
        blocks,
        images: Vec::new(),
    }
}

const SKIP_HTML_TAGS: &[&str] = &[
    "script", "style", "noscript", "template", "iframe", "object", "embed", "svg", "head", "title",
    "meta", "link",
];

const BLOCK_HTML_TAGS: &[&str] = &[
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "aside",
    "dl",
    "dt",
    "dd",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "hr",
    "figure",
    "figcaption",
];

struct HtmlBodyWalker<'a> {
    base_url: &'a Url,
    blocks: Vec<AnnouncementBlock>,
    images: Vec<AnnouncementImageSource>,
    current_spans: Vec<AnnouncementInlineSpan>,
    current_is_list_item: bool,
    total_spans: usize,
    active_link: Option<String>,
    pending_cell_separator: bool,
}

impl<'a> HtmlBodyWalker<'a> {
    fn new(base_url: &'a Url) -> Self {
        Self {
            base_url,
            blocks: Vec::new(),
            images: Vec::new(),
            current_spans: Vec::new(),
            current_is_list_item: false,
            total_spans: 0,
            active_link: None,
            pending_cell_separator: false,
        }
    }

    fn at_block_limit(&self) -> bool {
        self.blocks.len() >= MAX_PARSED_BLOCKS
    }

    fn finish(mut self) -> ParsedAnnouncementBody {
        self.flush_current_block();
        ParsedAnnouncementBody {
            blocks: self.blocks,
            images: self.images,
        }
    }

    fn walk_children(
        &mut self,
        element: ElementRef<'_>,
        depth: usize,
        in_list_item: bool,
        in_pre: bool,
    ) {
        if depth > MAX_PARSED_DEPTH || self.at_block_limit() {
            return;
        }
        for child in element.children() {
            if self.at_block_limit() {
                break;
            }
            if let Some(child_el) = ElementRef::wrap(child) {
                self.walk_element(child_el, depth + 1, in_list_item, in_pre);
            } else if let Node::Text(text) = child.value() {
                self.push_text_node(text, in_list_item, in_pre);
            }
        }
    }

    fn walk_element(
        &mut self,
        element: ElementRef<'_>,
        depth: usize,
        in_list_item: bool,
        in_pre: bool,
    ) {
        if depth > MAX_PARSED_DEPTH || self.at_block_limit() {
            return;
        }
        let tag = element.value().name().to_ascii_lowercase();
        if SKIP_HTML_TAGS.contains(&tag.as_str()) {
            return;
        }
        match tag.as_str() {
            "br" => {
                if !self.current_spans.is_empty() {
                    self.push_inline_piece("\n", in_list_item, false);
                }
            }
            "img" => {
                self.handle_img(element, in_list_item);
            }
            "a" => {
                let saved_link = self.active_link.clone();
                let resolved = if saved_link.is_none() {
                    element
                        .value()
                        .attr("href")
                        .and_then(|href| resolve_safe_link_url(href, self.base_url))
                } else {
                    None
                };
                if resolved.is_some() {
                    self.active_link = resolved;
                }
                self.walk_children(element, depth, in_list_item, in_pre);
                self.active_link = saved_link;
            }
            "ul" | "ol" => {
                self.flush_current_block();
                self.walk_children(element, depth, false, in_pre);
                self.flush_current_block();
            }
            "li" => {
                self.flush_current_block();
                self.current_is_list_item = true;
                self.walk_children(element, depth, true, in_pre);
                self.flush_current_block();
                self.current_is_list_item = in_list_item;
            }
            "tr" => {
                self.flush_current_block();
                self.pending_cell_separator = false;
                self.walk_children(element, depth, in_list_item, in_pre);
                self.pending_cell_separator = false;
                self.flush_current_block();
            }
            "td" | "th" => {
                if !self.current_spans.is_empty() {
                    self.pending_cell_separator = true;
                }
                self.walk_children(element, depth, in_list_item, in_pre);
            }
            "pre" => {
                self.flush_current_block();
                self.walk_children(element, depth, in_list_item, true);
                self.flush_current_block();
            }
            name if BLOCK_HTML_TAGS.contains(&name) => {
                self.flush_current_block();
                self.walk_children(element, depth, in_list_item, in_pre);
                self.flush_current_block();
            }
            _ => {
                self.walk_children(element, depth, in_list_item, in_pre);
            }
        }
    }

    fn handle_img(&mut self, element: ElementRef<'_>, in_list_item: bool) {
        let alt = element.value().attr("alt").and_then(clean_alt_text);
        let Some(src) = element.value().attr("src").map(str::trim) else {
            if let Some(alt_text) = alt {
                self.push_inline_piece(&alt_text, in_list_item, true);
            }
            return;
        };
        if src.is_empty() {
            if let Some(alt_text) = alt {
                self.push_inline_piece(&alt_text, in_list_item, true);
            }
            return;
        }

        if src.len() >= 5 && src[..5].eq_ignore_ascii_case("data:") {
            if let Some((mime_type, bytes)) = parse_inline_image_data_uri(src) {
                self.emit_image(
                    AnnouncementImageSource::InlineBytes { mime_type, bytes },
                    alt,
                );
            } else if let Some(alt_text) = alt {
                self.push_inline_piece(&alt_text, in_list_item, true);
            }
            return;
        }

        if let Ok(url) = resolve_learn_request_url(self.base_url, src) {
            self.emit_image(AnnouncementImageSource::AuthenticatedUrl { url }, alt);
            return;
        }

        // External http(s) image: never send Learn cookies or _csrf. Emit a
        // validated external link span instead so the user can open it safely.
        if let Some(external_url) = resolve_external_http_url(src, self.base_url) {
            let label = alt.unwrap_or_else(|| "[外部图片]".to_owned());
            self.push_explicit_link(label, external_url, in_list_item);
        } else if let Some(alt_text) = alt {
            self.push_inline_piece(&alt_text, in_list_item, true);
        }
    }

    fn emit_image(&mut self, source: AnnouncementImageSource, alt: Option<String>) {
        self.flush_current_block();
        if self.at_block_limit() || self.images.len() >= MAX_PARSED_IMAGES {
            return;
        }
        let image_index = self.images.len();
        self.images.push(source);
        self.blocks
            .push(AnnouncementBlock::Image { image_index, alt });
    }

    fn push_text_node(&mut self, raw: &str, in_list_item: bool, in_pre: bool) {
        if raw.is_empty() {
            return;
        }
        let cleaned = if in_pre {
            raw.replace("\r\n", "\n")
                .replace('\r', "\n")
                .chars()
                .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
                .collect::<String>()
        } else {
            collapse_html_text_whitespace(raw)
        };
        if cleaned.is_empty() {
            return;
        }
        self.push_inline_piece(&cleaned, in_list_item, true);
    }

    fn push_explicit_link(&mut self, label: String, url: String, in_list_item: bool) {
        if self.total_spans >= MAX_PARSED_TOTAL_SPANS
            || self.current_spans.len() >= MAX_PARSED_SPANS_PER_BLOCK
        {
            return;
        }
        if self.current_spans.is_empty() {
            self.current_is_list_item = in_list_item;
        }
        if self.pending_cell_separator {
            self.pending_cell_separator = false;
            self.append_plain_text(" | ");
        }
        self.current_spans
            .push(AnnouncementInlineSpan::Link { label, url });
        self.total_spans += 1;
    }

    fn push_inline_piece(&mut self, text: &str, in_list_item: bool, allow_cell_sep: bool) {
        if text.is_empty() || self.total_spans >= MAX_PARSED_TOTAL_SPANS {
            return;
        }
        if self.current_spans.is_empty() {
            self.current_is_list_item = in_list_item;
        }
        if allow_cell_sep && self.pending_cell_separator && !text.trim().is_empty() {
            self.pending_cell_separator = false;
            self.append_plain_text(" | ");
        }
        if let Some(url) = self.active_link.clone() {
            if let Some(AnnouncementInlineSpan::Link {
                label,
                url: prev_url,
            }) = self.current_spans.last_mut()
                && prev_url == &url
            {
                append_bounded(label, text, MAX_SPAN_TEXT_BYTES);
                return;
            }
            if self.current_spans.len() >= MAX_PARSED_SPANS_PER_BLOCK {
                return;
            }
            self.current_spans.push(AnnouncementInlineSpan::Link {
                label: truncate_utf8(text, MAX_SPAN_TEXT_BYTES),
                url,
            });
            self.total_spans += 1;
        } else {
            self.append_plain_text(text);
        }
    }

    fn append_plain_text(&mut self, text: &str) {
        if let Some(AnnouncementInlineSpan::Text { text: existing }) = self.current_spans.last_mut()
        {
            append_bounded(existing, text, MAX_SPAN_TEXT_BYTES);
            return;
        }
        if self.current_spans.len() >= MAX_PARSED_SPANS_PER_BLOCK
            || self.total_spans >= MAX_PARSED_TOTAL_SPANS
        {
            return;
        }
        self.current_spans.push(AnnouncementInlineSpan::Text {
            text: truncate_utf8(text, MAX_SPAN_TEXT_BYTES),
        });
        self.total_spans += 1;
    }

    fn flush_current_block(&mut self) {
        self.pending_cell_separator = false;
        if self.current_spans.is_empty() {
            return;
        }
        let raw_spans = std::mem::take(&mut self.current_spans);
        let is_list_item = self.current_is_list_item;
        let normalized = normalize_block_spans(raw_spans);
        if normalized.is_empty() || self.at_block_limit() {
            return;
        }
        if is_list_item {
            self.blocks
                .push(AnnouncementBlock::ListItem { spans: normalized });
        } else {
            self.blocks
                .push(AnnouncementBlock::Paragraph { spans: normalized });
        }
    }
}

fn collapse_html_text_whitespace(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = false;
    for ch in raw.chars() {
        if ch.is_whitespace() || ch == '\u{a0}' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else if !ch.is_control() {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn collapse_horizontal_whitespace(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = false;
    for ch in raw.chars() {
        if ch == ' ' || ch == '\t' || ch == '\u{a0}' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else if !ch.is_control() {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn normalize_span_newlines(raw: &str) -> String {
    if !raw.contains('\n') {
        return collapse_horizontal_whitespace(raw);
    }
    let mut lines = Vec::new();
    let mut empty_run = 0usize;
    for part in raw.split('\n') {
        let collapsed = collapse_horizontal_whitespace(part);
        let trimmed = collapsed.trim();
        if trimmed.is_empty() {
            empty_run += 1;
            if empty_run <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            empty_run = 0;
            lines.push(trimmed.to_owned());
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let joined = lines.join("\n");
    // Preserve boundary horizontal space if raw started/ended with space (not newline).
    let mut out = String::with_capacity(joined.len() + 2);
    if raw.starts_with(' ') && !joined.starts_with('\n') && !joined.starts_with(' ') {
        out.push(' ');
    }
    out.push_str(&joined);
    if raw.ends_with(' ') && !joined.ends_with('\n') && !joined.ends_with(' ') {
        out.push(' ');
    }
    out
}

fn normalize_block_spans(raw: Vec<AnnouncementInlineSpan>) -> Vec<AnnouncementInlineSpan> {
    let mut cleaned: Vec<AnnouncementInlineSpan> = Vec::with_capacity(raw.len());
    for span in raw {
        match span {
            AnnouncementInlineSpan::Text { text } => {
                let text = normalize_span_newlines(&text);
                if text.is_empty() {
                    continue;
                }
                if let Some(AnnouncementInlineSpan::Text { text: prev }) = cleaned.last_mut() {
                    if prev.ends_with(' ') && text.starts_with(' ') {
                        prev.push_str(&text[1..]);
                    } else {
                        prev.push_str(&text);
                    }
                } else {
                    cleaned.push(AnnouncementInlineSpan::Text { text });
                }
            }
            AnnouncementInlineSpan::Link { label, url } => {
                let norm = normalize_span_newlines(&label);
                let had_leading_space = norm.starts_with(' ');
                let had_trailing_space = norm.ends_with(' ');
                let trimmed = norm.trim().to_owned();
                if trimmed.is_empty() {
                    continue;
                }
                if had_leading_space {
                    if let Some(AnnouncementInlineSpan::Text { text: prev }) = cleaned.last_mut() {
                        if !prev.ends_with(' ') && !prev.ends_with('\n') {
                            prev.push(' ');
                        }
                    } else if !cleaned.is_empty() {
                        cleaned.push(AnnouncementInlineSpan::Text {
                            text: " ".to_owned(),
                        });
                    }
                }
                cleaned.push(AnnouncementInlineSpan::Link {
                    label: trimmed,
                    url,
                });
                if had_trailing_space {
                    cleaned.push(AnnouncementInlineSpan::Text {
                        text: " ".to_owned(),
                    });
                }
            }
        }
    }

    // Trim leading whitespace/newlines from the start of the block.
    while let Some(first) = cleaned.first_mut() {
        match first {
            AnnouncementInlineSpan::Text { text } => {
                let trimmed = text.trim_start_matches([' ', '\n']).to_owned();
                if trimmed.is_empty() {
                    cleaned.remove(0);
                } else {
                    *text = trimmed;
                    break;
                }
            }
            AnnouncementInlineSpan::Link { .. } => break,
        }
    }

    // Trim trailing whitespace/newlines from the end of the block.
    while let Some(last) = cleaned.last_mut() {
        match last {
            AnnouncementInlineSpan::Text { text } => {
                let trimmed = text.trim_end_matches([' ', '\n']).to_owned();
                if trimmed.is_empty() {
                    cleaned.pop();
                } else {
                    *text = trimmed;
                    break;
                }
            }
            AnnouncementInlineSpan::Link { .. } => break,
        }
    }

    // Merge any adjacent Text spans and collapse redundant whitespace boundaries.
    let mut merged: Vec<AnnouncementInlineSpan> = Vec::with_capacity(cleaned.len());
    for span in cleaned {
        match span {
            AnnouncementInlineSpan::Text { text } => {
                if text.is_empty() {
                    continue;
                }
                if let Some(AnnouncementInlineSpan::Text { text: prev }) = merged.last_mut() {
                    if prev.ends_with(' ') && text.starts_with(' ') {
                        prev.push_str(&text[1..]);
                    } else {
                        prev.push_str(&text);
                    }
                } else {
                    merged.push(AnnouncementInlineSpan::Text { text });
                }
            }
            AnnouncementInlineSpan::Link { label, url } => {
                merged.push(AnnouncementInlineSpan::Link { label, url });
            }
        }
    }
    merged
}

fn clean_alt_text(raw: &str) -> Option<String> {
    let collapsed = collapse_html_text_whitespace(raw);
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bounded: String = trimmed.chars().take(MAX_ALT_CHARS).collect();
    Some(bounded)
}

fn append_bounded(target: &mut String, extra: &str, max_bytes: usize) {
    if target.len() >= max_bytes {
        return;
    }
    let remaining = max_bytes - target.len();
    if extra.len() <= remaining {
        target.push_str(extra);
    } else {
        target.push_str(&truncate_utf8(extra, remaining));
    }
}

fn truncate_utf8(value: &str, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

fn parse_inline_image_data_uri(src: &str) -> Option<(String, Vec<u8>)> {
    let rest = src.get(5..)?;
    if !src[..5].eq_ignore_ascii_case("data:") {
        return None;
    }
    let (meta, payload) = rest.split_once(',')?;
    let meta_lower = meta.trim().to_ascii_lowercase();
    let mime_raw = meta_lower.strip_suffix(";base64")?;
    let mime = match mime_raw.trim() {
        "image/png" => "image/png",
        "image/jpeg" | "image/jpg" => "image/jpeg",
        "image/gif" => "image/gif",
        "image/webp" => "image/webp",
        _ => return None,
    };
    let max_b64_len = (MAX_INLINE_IMAGE_BYTES / 3 + 2) * 4;
    let cleaned: String = payload
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .take(max_b64_len + 1)
        .collect();
    if cleaned.is_empty() || cleaned.len() > max_b64_len {
        return None;
    }
    let bytes = BASE64.decode(cleaned.as_bytes()).ok()?;
    let verified_mime = validate_announcement_raster(Some(mime), &bytes, true)?;
    Some((verified_mime, bytes))
}

fn validate_announcement_raster(
    mime_hint: Option<&str>,
    bytes: &[u8],
    require_hint_match: bool,
) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_INLINE_IMAGE_BYTES {
        return None;
    }
    let normalized_hint = mime_hint
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|value| !value.is_empty());

    if let Some(hint) = normalized_hint.as_deref() {
        if hint.starts_with("text/")
            || hint == "application/json"
            || hint == "application/xml"
            || hint == "image/svg+xml"
        {
            return None;
        }
    }

    let (detected_mime, (width, height)) = detect_raster_dimensions(bytes)?;
    if width == 0
        || height == 0
        || width > MAX_IMAGE_DIMENSION
        || height > MAX_IMAGE_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return None;
    }

    if let Some(hint) = normalized_hint.as_deref() {
        let canonical_hint = match hint {
            "image/jpg" | "image/pjpeg" => "image/jpeg",
            "image/x-png" => "image/png",
            other => other,
        };
        if require_hint_match {
            if canonical_hint != detected_mime {
                return None;
            }
        } else if canonical_hint.starts_with("image/") && canonical_hint != detected_mime {
            return None;
        } else if !canonical_hint.starts_with("image/")
            && !matches!(
                canonical_hint,
                "application/octet-stream"
                    | "binary/octet-stream"
                    | "application/force-download"
                    | "application/x-download"
                    | "application/x-msdownload"
                    | "application/download"
            )
        {
            return None;
        }
    }

    Some(detected_mime.to_owned())
}

fn detect_raster_dimensions(bytes: &[u8]) -> Option<(&'static str, (u32, u32))> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && bytes.len() >= 33
        && bytes[8..16] == *b"\0\0\0\rIHDR"
    {
        let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some(("image/png", (width, height)));
    }
    if bytes.len() >= 13 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let width = u16::from_le_bytes(bytes[6..8].try_into().ok()?) as u32;
        let height = u16::from_le_bytes(bytes[8..10].try_into().ok()?) as u32;
        return Some(("image/gif", (width, height)));
    }
    if let Some(dims) = captcha_image::jpeg_dimensions(bytes) {
        return Some(("image/jpeg", dims));
    }
    if let Some(dims) = webp_dimensions(bytes) {
        return Some(("image/webp", dims));
    }
    None
}

fn webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 25 || !bytes.starts_with(b"RIFF") || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let length = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    if length.checked_add(8)? > bytes.len() {
        return None;
    }
    match &bytes[12..16] {
        b"VP8X" if bytes.len() >= 30 => {
            let le24 =
                |s: &[u8]| u32::from(s[0]) | (u32::from(s[1]) << 8) | (u32::from(s[2]) << 16);
            Some((le24(&bytes[24..27]) + 1, le24(&bytes[27..30]) + 1))
        }
        b"VP8L" if bytes[20] == 0x2f => {
            let bits = u32::from_le_bytes(bytes[21..25].try_into().ok()?);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8 " if bytes.len() >= 30 && &bytes[23..26] == b"\x9d\x01\x2a" => Some((
            (u16::from_le_bytes(bytes[26..28].try_into().ok()?) & 0x3fff) as u32,
            (u16::from_le_bytes(bytes[28..30].try_into().ok()?) & 0x3fff) as u32,
        )),
        _ => None,
    }
}

fn strip_csrf_query_param(url: &mut Url) {
    if url.query().is_none() {
        return;
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| key != "_csrf")
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        let mut pairs = url.query_pairs_mut();
        pairs.clear();
        for (key, value) in kept {
            pairs.append_pair(&key, &value);
        }
    }
}

fn url_with_bound_csrf(url: &Url, csrf: &BoundCsrfToken) -> Url {
    let mut request_url = url.clone();
    let token = csrf.as_csrf_token().as_str();
    let already_matches = request_url
        .query_pairs()
        .any(|(key, value)| key == "_csrf" && value == token)
        && request_url
            .query_pairs()
            .filter(|(key, _)| key == "_csrf")
            .count()
            == 1;
    if already_matches {
        return request_url;
    }
    strip_csrf_query_param(&mut request_url);
    request_url.query_pairs_mut().append_pair("_csrf", token);
    request_url
}

fn resolve_safe_link_url(raw: &str, base_url: &Url) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_LINK_URL_BYTES
        || trimmed.chars().any(char::is_control)
        || trimmed.starts_with('#')
    {
        return None;
    }
    if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("mailto:") {
        let recipient = trimmed[7..].trim();
        if recipient.is_empty() || trimmed.chars().any(char::is_whitespace) {
            return None;
        }
        return Some(trimmed.to_owned());
    }
    if let Some(external) = resolve_external_http_url(trimmed, base_url) {
        return Some(external);
    }
    if let Ok(mut learn_url) = resolve_learn_request_url(base_url, trimmed) {
        strip_csrf_query_param(&mut learn_url);
        return Some(learn_url.to_string());
    }
    None
}

fn resolve_external_http_url(raw: &str, base_url: &Url) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_LINK_URL_BYTES
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    let candidate_str = if trimmed.starts_with("//") {
        format!("{}:{trimmed}", base_url.scheme())
    } else {
        trimmed.to_owned()
    };
    let mut parsed = Url::parse(&candidate_str).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    if same_origin(base_url, &parsed) {
        // Same-origin links must pass the Learn/WebVPN mapping allowlist.
        let mut check_url = parsed.clone();
        check_url.set_fragment(None);
        if !endpoint_is_allowed(base_url, &check_url)
            || decoded_webvpn_navigation_path(check_url.path()).is_none()
        {
            return None;
        }
    }
    strip_csrf_query_param(&mut parsed);
    Some(parsed.to_string())
}

fn base_webvpn_prefix(base_url: &Url) -> Option<&str> {
    let path = base_url.path();
    if path.is_empty() || path == "/" || !path.ends_with('/') {
        return None;
    }
    Some(path.trim_end_matches('/'))
}

fn looks_like_webvpn_mapping_path(path: &str) -> bool {
    ["/http/", "/https/", "/http-", "/https-"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
}

fn has_scheme_prefix(raw: &str) -> bool {
    let before_delim = raw.split(['/', '?', '#']).next().unwrap_or("");
    before_delim.contains(':')
}

/// Resolves an HTML `href` or `src` reference against the Learn `base_url`
/// (preserving WebVPN mapping prefixes and query strings while enforcing
/// `endpoint_is_allowed` and path-traversal checks). Strips `_csrf` and
/// fragments so stored URLs never carry stale tokens.
fn resolve_learn_request_url(base_url: &Url, raw: &str) -> Result<Url, LearnAnnouncementError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_LINK_URL_BYTES
        || trimmed.chars().any(char::is_control)
    {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement URL is empty or contains control characters".to_owned(),
        ));
    }
    let before_frag = trimmed.split('#').next().unwrap_or("").trim();
    if before_frag.is_empty() {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement URL has no path".to_owned(),
        ));
    }

    if let Ok(parsed) = Url::parse(before_frag) {
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(LearnAnnouncementError::InvalidRoute(
                "announcement URL uses a disallowed scheme".to_owned(),
            ));
        }
        let mut resolved = resolve_endpoint_or_absolute(base_url, parsed.as_str())
            .map_err(|error| LearnAnnouncementError::InvalidRoute(error.to_string()))?;
        if decoded_webvpn_navigation_path(resolved.path()).is_none()
            || !endpoint_is_allowed(base_url, &resolved)
        {
            return Err(LearnAnnouncementError::InvalidRoute(
                "announcement URL escaped the allowed Learn scope".to_owned(),
            ));
        }
        strip_csrf_query_param(&mut resolved);
        return Ok(resolved);
    }

    if before_frag.starts_with("//") {
        let with_scheme = format!("{}:{before_frag}", base_url.scheme());
        return resolve_learn_request_url(base_url, &with_scheme);
    }

    if has_scheme_prefix(before_frag) {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement URL uses a disallowed scheme".to_owned(),
        ));
    }

    let (raw_path, raw_query) = before_frag
        .split_once('?')
        .map_or((before_frag, None), |(path, query)| (path, Some(query)));

    let normalized_path = if raw_path.starts_with('/') {
        if let Some(prefix) = base_webvpn_prefix(base_url) {
            if raw_path == prefix {
                "/".to_owned()
            } else if let Some(rest) = raw_path.strip_prefix(&format!("{prefix}/")) {
                format!("/{rest}")
            } else if looks_like_webvpn_mapping_path(raw_path) {
                return Err(LearnAnnouncementError::InvalidRoute(
                    "announcement URL escaped the configured WebVPN mapping".to_owned(),
                ));
            } else {
                raw_path.to_owned()
            }
        } else {
            raw_path.to_owned()
        }
    } else {
        format!("/{raw_path}")
    };

    let mut url = resolve_endpoint(base_url, &normalized_path)
        .map_err(|error| LearnAnnouncementError::InvalidRoute(error.to_string()))?;
    if let Some(query) = raw_query {
        if query.chars().any(char::is_control) {
            return Err(LearnAnnouncementError::InvalidRoute(
                "announcement URL query contains control characters".to_owned(),
            ));
        }
        url.set_query(Some(query));
    }
    if decoded_webvpn_navigation_path(url.path()).is_none() || !endpoint_is_allowed(base_url, &url)
    {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement URL escaped the allowed Learn scope".to_owned(),
        ));
    }
    strip_csrf_query_param(&mut url);
    Ok(url)
}

/// Builds the exclusive `GET` request for an announcement detail page
/// (`beforeViewXs` for students, `beforeViewJs` for teachers).
pub fn build_announcement_detail_request(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    course_id: &str,
    announcement_id: &str,
) -> Result<reqwest::Request, LearnAnnouncementError> {
    validate_course_id(course_id)?;
    validate_announcement_id(announcement_id)?;
    if csrf.service() != ServiceId::Learn {
        return Err(LearnAnnouncementError::ForeignCsrf);
    }
    if csrf.as_csrf_token().as_str().trim().is_empty() {
        return Err(LearnAnnouncementError::MissingCsrf);
    }
    let path = match learn.config().role() {
        CourseRole::Student => STUDENT_DETAIL_PATH,
        CourseRole::Teacher => TEACHER_DETAIL_PATH,
    };
    let mut url = learn
        .resolve_endpoint(path)
        .map_err(|error| LearnAnnouncementError::InvalidRoute(error.to_string()))?;
    url.query_pairs_mut()
        .append_pair("wlkcid", course_id)
        .append_pair("id", announcement_id)
        .append_pair("_csrf", csrf.as_csrf_token().as_str());
    transport
        .client()
        .get(url)
        .build()
        .map_err(|error| LearnAnnouncementError::Transport(TransportError::Request(error)))
}

/// Fetches an announcement detail page via `execute_once_exclusive` (marking
/// student announcements read on the server), verifies the Learn response
/// boundary, extracts attachment metadata and validated download URL, and
/// parses the announcement HTML body into structured blocks & inline images.
pub async fn fetch_announcement_detail(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    course_id: &str,
    announcement_id: &str,
    fallback_body_html: Option<&str>,
    fallback_attachment_name: Option<&str>,
) -> Result<LearnAnnouncementDetail, LearnAnnouncementError> {
    let request =
        build_announcement_detail_request(learn, transport, csrf, course_id, announcement_id)?;
    let expected_url = request.url().clone();
    let response = transport
        .execute_once_exclusive(transport.client(), request)
        .await
        .map_err(|error| LearnAnnouncementError::Transport(TransportError::Request(error)))?;

    let status = response.status();
    let final_url = response.url().clone();
    let redirect_location = response
        .headers()
        .get(LOCATION)
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| LearnAnnouncementError::LearnClient(LearnClientError::UnexpectedOrigin))?;

    if response
        .content_length()
        .is_some_and(|size| size > MAX_DETAIL_HTML_BYTES as u64)
    {
        return Err(LearnAnnouncementError::ResponseTooLarge);
    }

    let body = crate::telemetry::timing::read_text(response)
        .await
        .map_err(|error| LearnAnnouncementError::Transport(TransportError::Decode(error)))?;
    if body.len() > MAX_DETAIL_HTML_BYTES {
        return Err(LearnAnnouncementError::ResponseTooLarge);
    }

    let mapped = learn.map_html_response_with_redirect(
        status,
        Some(&final_url),
        redirect_location.as_deref(),
        &body,
    )?;
    if matches!(
        mapped.classification,
        LearnPageClassification::LoginExpired(_)
    ) || matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
    {
        return Err(LearnAnnouncementError::SessionExpired);
    }
    if !endpoint_is_allowed(&learn.config().base_url, &final_url)
        || final_url != expected_url
        || redirect_location.is_some()
        || status.is_redirection()
    {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement detail ended outside the requested Learn endpoint".to_owned(),
        ));
    }
    if status != StatusCode::OK {
        return Err(LearnAnnouncementError::HttpStatus { status });
    }
    if body.trim().is_empty() {
        return Err(LearnAnnouncementError::InvalidDetail);
    }
    if is_login_failure_message(body.trim()) {
        return Err(LearnAnnouncementError::SessionExpired);
    }

    parse_announcement_detail_html(
        &body,
        learn.config().role(),
        &learn.config().base_url,
        course_id,
        announcement_id,
        fallback_body_html,
        fallback_attachment_name,
    )
}

/// Parses a verified `beforeViewXs` / `beforeViewJs` detail HTML document.
pub fn parse_announcement_detail_html(
    html: &str,
    role: CourseRole,
    base_url: &Url,
    course_id: &str,
    announcement_id: &str,
    fallback_body_html: Option<&str>,
    fallback_attachment_name: Option<&str>,
) -> Result<LearnAnnouncementDetail, LearnAnnouncementError> {
    validate_course_id(course_id)?;
    validate_announcement_id(announcement_id)?;
    if html.trim().is_empty() {
        return Err(LearnAnnouncementError::InvalidDetail);
    }
    let document = Html::parse_document(html);

    let attachment =
        extract_detail_attachment(&document, role, base_url, fallback_attachment_name)?;
    let fallback_clean = fallback_body_html
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);

    // Learn's list endpoint (`ggnr`) is the authoritative announcement body;
    // `beforeViewXs` often wraps metadata, attachment buttons, and discussion
    // navigation links in outer `.detail` containers. Prefer the list body
    // when available and only fall back to strict detail-body selectors when
    // opening an announcement whose cached list item omitted `content`.
    let (body_html, mut parsed_body) = match fallback_clean {
        Some(fallback) => {
            let parsed = parse_announcement_html(&fallback, base_url);
            if !parsed.blocks.is_empty() || !parsed.images.is_empty() {
                (Some(fallback), parsed)
            } else if let Some(detail_html) = extract_detail_body_html(&document) {
                let detail_parsed = parse_announcement_html(&detail_html, base_url);
                (Some(detail_html), detail_parsed)
            } else {
                (Some(fallback), parsed)
            }
        }
        None => match extract_detail_body_html(&document) {
            Some(detail_html) => {
                let parsed = parse_announcement_html(&detail_html, base_url);
                (Some(detail_html), parsed)
            }
            None => (None, ParsedAnnouncementBody::default()),
        },
    };

    // Preview image attachments (e.g. course group QR codes uploaded as `.png`
    // attachments) directly inline so users do not have to download them first.
    if let Some(att) = attachment.as_ref()
        && is_previewable_image_filename(&att.suggested_filename)
        && parsed_body.images.len() < MAX_PARSED_IMAGES
        && !parsed_body.images.iter().any(|existing| {
            matches!(
                existing,
                AnnouncementImageSource::AuthenticatedUrl { url } if url == &att.download_url
            )
        })
    {
        let image_index = parsed_body.images.len();
        parsed_body
            .images
            .push(AnnouncementImageSource::AuthenticatedUrl {
                url: att.download_url.clone(),
            });
        parsed_body.blocks.push(AnnouncementBlock::Image {
            image_index,
            alt: Some(att.name.clone()),
        });
    }

    Ok(LearnAnnouncementDetail {
        course_id: course_id.to_owned(),
        announcement_id: announcement_id.to_owned(),
        body_html,
        parsed_body,
        attachment,
        marked_read: true,
    })
}

fn is_previewable_image_filename(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn extract_detail_body_html(document: &Html) -> Option<String> {
    // Only match dedicated body containers; never match outer page wrappers
    // like `div.detail` that enclose metadata headers, `#attachment`, and
    // navigation links (`去答疑` / `去讨论`).
    const BODY_SELECTORS: &[&str] = &[
        "div#ggnr",
        "section#ggnr",
        "article#ggnr",
        "td#ggnr",
        "p#ggnr",
        ".ggnr",
        "div.list.calendar.clearfix > div.fl.right > div.c55",
        "div.list.calendar > div.right > div.c55",
        "div.right > div.c55",
    ];
    for pattern in BODY_SELECTORS {
        let Ok(selector) = Selector::parse(pattern) else {
            continue;
        };
        if let Some(element) = document.select(&selector).next() {
            let inner = element.inner_html();
            let trimmed = inner.trim();
            if !trimmed.is_empty()
                && !trimmed.contains("id=\"attachment\"")
                && !trimmed.contains("id='attachment'")
                && !trimmed.contains("公告附件")
            {
                return Some(inner);
            }
        }
    }
    if let Ok(textarea_sel) = Selector::parse("textarea#ggnr")
        && let Some(element) = document.select(&textarea_sel).next()
    {
        let text: String = element.text().collect();
        if !text.trim().is_empty() {
            return Some(text);
        }
    }
    None
}

fn extract_detail_attachment(
    document: &Html,
    role: CourseRole,
    base_url: &Url,
    fallback_attachment_name: Option<&str>,
) -> Result<Option<LearnAnnouncementAttachment>, LearnAnnouncementError> {
    let selectors: &[&str] = match role {
        CourseRole::Student => &[
            "div#attachment a.ml-10[href]",
            "a.ml-10[href]",
            "div#attachment a[href*=\"download\"]",
            "div#attachment a[href]",
        ],
        CourseRole::Teacher => &[
            "div#attachment a#wjid[href]",
            "a#wjid[href]",
            "div#attachment a[href*=\"download\"]",
            "div#attachment a[href]",
        ],
    };

    let mut chosen: Option<(Url, String)> = None;
    'outer: for pattern in selectors {
        let Ok(selector) = Selector::parse(pattern) else {
            continue;
        };
        for anchor in document.select(&selector) {
            let Some(href) = anchor.value().attr("href").map(str::trim) else {
                continue;
            };
            if href.is_empty()
                || href.starts_with('#')
                || (href.len() >= 11 && href[..11].eq_ignore_ascii_case("javascript:"))
            {
                continue;
            }
            let download_url = resolve_learn_request_url(base_url, href)?;
            let anchor_text = collapse_html_text_whitespace(&anchor.text().collect::<Vec<_>>().join(" "));
            let anchor_text = anchor_text.trim();
            let raw_name = choose_attachment_name(
                anchor_text,
                anchor.value().attr("download"),
                anchor.value().attr("title"),
                fallback_attachment_name,
            );
            chosen = Some((download_url, raw_name));
            break 'outer;
        }
    }

    let Some((download_url, name)) = chosen else {
        return Ok(None);
    };

    let size = extract_attachment_size(document);
    let suggested = suggested_filename(&name, None);
    Ok(Some(LearnAnnouncementAttachment {
        download_url,
        name,
        suggested_filename: suggested,
        size,
    }))
}

fn choose_attachment_name(
    anchor_text: &str,
    download_attr: Option<&str>,
    title_attr: Option<&str>,
    fallback_attachment_name: Option<&str>,
) -> String {
    let is_generic = |text: &str| {
        let trimmed = text.trim();
        trimmed.is_empty()
            || matches!(
                trimmed.to_ascii_lowercase().as_str(),
                "下载" | "附件下载" | "点击下载" | "download" | "attachment"
            )
    };
    let sanitize = |raw: &str| -> Option<String> {
        let decoded = decode_learn_html(raw.trim());
        let collapsed = collapse_html_text_whitespace(&decoded);
        let trimmed = collapsed.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.chars().take(MAX_ATTACHMENT_NAME_CHARS).collect())
        }
    };

    if !is_generic(anchor_text)
        && let Some(clean) = sanitize(anchor_text)
    {
        return clean;
    }
    if let Some(fallback) = fallback_attachment_name
        && !is_generic(fallback)
        && let Some(clean) = sanitize(fallback)
    {
        return clean;
    }
    if let Some(attr) = download_attr
        && !is_generic(attr)
        && let Some(clean) = sanitize(attr)
    {
        return clean;
    }
    if let Some(attr) = title_attr
        && !is_generic(attr)
        && let Some(clean) = sanitize(attr)
    {
        return clean;
    }
    sanitize(anchor_text).unwrap_or_else(|| "公告附件".to_owned())
}

fn extract_attachment_size(document: &Html) -> Option<String> {
    for pattern in [
        "div#attachment > div.fl > span[class^=\"color\"]",
        "div#attachment span[class^=\"color\"]",
    ] {
        let Ok(selector) = Selector::parse(pattern) else {
            continue;
        };
        if let Some(element) = document.select(&selector).next() {
            let text =
                collapse_html_text_whitespace(&element.text().collect::<Vec<_>>().join(" "));
            let trimmed = text.trim();
            if !trimmed.is_empty() && trimmed.chars().count() <= MAX_ATTACHMENT_SIZE_CHARS {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn redirect_looks_like_login(location: Option<&str>) -> bool {
    let Some(location) = location else {
        return false;
    };
    let lower = location.to_ascii_lowercase();
    lower.contains("/do/off/ui/auth/login")
        || lower.contains("/auth/login")
        || lower.contains("id.tsinghua.edu.cn")
        || lower.ends_with("/login")
}

fn bytes_look_like_session_expired(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(4096)];
    let Ok(text) = std::str::from_utf8(sample) else {
        return false;
    };
    let lower = text.to_ascii_lowercase();
    is_login_failure_message(text)
        || lower.contains("登录失效")
        || lower.contains("请重新登录")
        || lower.contains("登录超时")
        || lower.contains("session expired")
        || lower.contains("login_timeout")
        || lower.contains("id.tsinghua.edu.cn/do/off/ui/auth/login")
}

/// Fetches an authenticated inline image from a verified Learn-origin URL.
///
/// Never mutates `url`; clones it and ensures `_csrf` matches `csrf`. Rejects
/// off-origin URLs, redirects, non-200 statuses, login pages, > 12 MiB bodies,
/// and non-raster/unbounded-dimension payloads.
pub async fn fetch_announcement_image(
    url: &Url,
    base_url: &Url,
    csrf: &BoundCsrfToken,
    transport: &CampusHttpTransport,
) -> Result<LearnAnnouncementImage, LearnAnnouncementError> {
    if csrf.service() != ServiceId::Learn {
        return Err(LearnAnnouncementError::ForeignCsrf);
    }
    if csrf.as_csrf_token().as_str().trim().is_empty() {
        return Err(LearnAnnouncementError::MissingCsrf);
    }
    if !endpoint_is_allowed(base_url, url) || decoded_webvpn_navigation_path(url.path()).is_none() {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement image URL is outside the allowed Learn scope".to_owned(),
        ));
    }

    let request_url = url_with_bound_csrf(url, csrf);
    if !endpoint_is_allowed(base_url, &request_url) {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement image request URL is outside the allowed Learn scope".to_owned(),
        ));
    }

    let request = transport
        .client()
        .get(request_url.clone())
        .build()
        .map_err(|error| LearnAnnouncementError::Transport(TransportError::Request(error)))?;
    let response = transport
        .execute_once(transport.client(), request)
        .await
        .map_err(|error| LearnAnnouncementError::Transport(TransportError::Request(error)))?;

    let status = response.status();
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(LearnAnnouncementError::SessionExpired);
    }
    let redirect = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if redirect_looks_like_login(redirect.as_deref()) {
        return Err(LearnAnnouncementError::SessionExpired);
    }
    if response.url() != &request_url || redirect.is_some() || status.is_redirection() {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement image response redirected unexpectedly".to_owned(),
        ));
    }
    if status != StatusCode::OK {
        return Err(LearnAnnouncementError::HttpStatus { status });
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_INLINE_IMAGE_BYTES as u64)
    {
        return Err(LearnAnnouncementError::ImageTooLarge);
    }

    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = read_bounded_bytes(response, MAX_INLINE_IMAGE_BYTES)
        .await
        .map_err(|error| match error {
            BoundedBodyError::Request(err) => {
                LearnAnnouncementError::Transport(TransportError::Decode(err))
            }
            BoundedBodyError::TooLarge => LearnAnnouncementError::ImageTooLarge,
        })?;

    if bytes_look_like_session_expired(&bytes) {
        return Err(LearnAnnouncementError::SessionExpired);
    }
    if content_type.as_deref().is_some_and(|value| {
        let lower = value.to_ascii_lowercase();
        lower.starts_with("text/html") || lower.starts_with("application/json")
    }) {
        return Err(LearnAnnouncementError::SessionExpired);
    }

    let mime_type = validate_announcement_raster(content_type.as_deref(), &bytes, false)
        .ok_or(LearnAnnouncementError::InvalidImage)?;

    Ok(LearnAnnouncementImage { mime_type, bytes })
}

/// Downloads a verified Learn announcement attachment atomically to `output_path`.
///
/// Mirrors the exact atomic streaming safety rules of `learn_file_download`:
/// validates `output_path` via `checked_destination`, refuses existing targets
/// or symlinks, streams at most 512 MiB to a private `0o600` temp file in the
/// destination directory, rejects redirects / HTML / JSON / empty bodies, and
/// commits via `fs::hard_link` before unlinking the temp file.
pub async fn download_announcement_attachment(
    download_url: &Url,
    base_url: &Url,
    csrf: &BoundCsrfToken,
    transport: &CampusHttpTransport,
    suggested_filename: &str,
    output_path: &Path,
) -> Result<u64, LearnAnnouncementError> {
    if csrf.service() != ServiceId::Learn {
        return Err(LearnAnnouncementError::ForeignCsrf);
    }
    if csrf.as_csrf_token().as_str().trim().is_empty() {
        return Err(LearnAnnouncementError::MissingCsrf);
    }
    if !endpoint_is_allowed(base_url, download_url)
        || decoded_webvpn_navigation_path(download_url.path()).is_none()
    {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement attachment URL is outside the allowed Learn scope".to_owned(),
        ));
    }
    if suggested_filename.trim().is_empty()
        || suggested_filename.len() > 255
        || suggested_filename == "."
        || suggested_filename == ".."
        || suggested_filename
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\'))
    {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement attachment suggested filename is invalid".to_owned(),
        ));
    }
    let output_path_str = output_path.to_str().ok_or_else(|| {
        LearnAnnouncementError::InvalidRoute(
            "announcement attachment destination path is not valid UTF-8".to_owned(),
        )
    })?;
    let destination = checked_destination(output_path_str).map_err(map_download_destination_error)?;
    if destination.symlink_metadata().is_ok() {
        return Err(LearnAnnouncementError::DestinationExists);
    }

    let temporary = destination
        .parent()
        .ok_or(LearnAnnouncementError::Storage)?
        .join(format!(
            ".thyou-announcement-download-{}.part",
            Uuid::new_v4()
        ));
    let guard = TemporaryFile {
        path: temporary.clone(),
    };
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temporary)
        .map_err(|_| LearnAnnouncementError::Storage)?;

    let bytes =
        download_verified_learn_url(download_url, base_url, csrf, transport, &mut file).await?;
    file.sync_all()
        .map_err(|_| LearnAnnouncementError::Storage)?;
    drop(file);

    fs::hard_link(&temporary, &destination).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            LearnAnnouncementError::DestinationExists
        } else {
            LearnAnnouncementError::Storage
        }
    })?;
    drop(guard);
    Ok(bytes as u64)
}

async fn download_verified_learn_url<W: Write>(
    download_url: &Url,
    base_url: &Url,
    csrf: &BoundCsrfToken,
    transport: &CampusHttpTransport,
    writer: &mut W,
) -> Result<usize, LearnAnnouncementError> {
    let request_url = url_with_bound_csrf(download_url, csrf);
    if !endpoint_is_allowed(base_url, &request_url) {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement attachment request URL is outside the allowed Learn scope".to_owned(),
        ));
    }

    let request = transport
        .client()
        .get(request_url.clone())
        .build()
        .map_err(|error| LearnAnnouncementError::Transport(TransportError::Request(error)))?;
    let response = transport
        .execute_once(transport.client(), request)
        .await
        .map_err(|error| LearnAnnouncementError::Transport(TransportError::Request(error)))?;

    let status = response.status();
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(LearnAnnouncementError::SessionExpired);
    }
    let redirect = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if redirect_looks_like_login(redirect.as_deref()) {
        return Err(LearnAnnouncementError::SessionExpired);
    }
    if response.url() != &request_url || redirect.is_some() || status.is_redirection() {
        return Err(LearnAnnouncementError::InvalidRoute(
            "announcement attachment redirected unexpectedly".to_owned(),
        ));
    }
    if status != StatusCode::OK {
        return Err(LearnAnnouncementError::HttpStatus { status });
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_ATTACHMENT_DOWNLOAD_BYTES as u64)
    {
        return Err(LearnAnnouncementError::AttachmentTooLarge);
    }
    if response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            let mime = value.to_ascii_lowercase();
            mime.starts_with("text/html") || mime.starts_with("application/json")
        })
    {
        return Err(LearnAnnouncementError::SessionExpired);
    }

    let receipt = stream_bounded_to_writer(response, writer, MAX_ATTACHMENT_DOWNLOAD_BYTES)
        .await
        .map_err(|error| match error {
            BoundedStreamError::Request(err) => {
                LearnAnnouncementError::Transport(TransportError::Decode(err))
            }
            BoundedStreamError::TooLarge => LearnAnnouncementError::AttachmentTooLarge,
            BoundedStreamError::Io(_) => LearnAnnouncementError::Storage,
        })?;

    let prefix = receipt
        .prefix
        .strip_prefix(&[0xef, 0xbb, 0xbf])
        .unwrap_or(&receipt.prefix);
    let prefix = prefix
        .iter()
        .copied()
        .skip_while(u8::is_ascii_whitespace)
        .collect::<Vec<_>>();
    if receipt.bytes_written == 0
        || prefix.starts_with(b"<")
        || prefix.starts_with(b"{")
        || prefix.starts_with(b"[")
    {
        if bytes_look_like_session_expired(&receipt.prefix) {
            return Err(LearnAnnouncementError::SessionExpired);
        }
        return Err(LearnAnnouncementError::InvalidAttachmentContent);
    }

    Ok(receipt.bytes_written)
}

fn map_download_destination_error(error: LearnFileDownloadError) -> LearnAnnouncementError {
    match error {
        LearnFileDownloadError::Exists => LearnAnnouncementError::DestinationExists,
        LearnFileDownloadError::Storage => LearnAnnouncementError::Storage,
        LearnFileDownloadError::Route => LearnAnnouncementError::InvalidRoute(
            "announcement attachment destination path is invalid".to_owned(),
        ),
        LearnFileDownloadError::Session => LearnAnnouncementError::SessionExpired,
        LearnFileDownloadError::TooLarge => LearnAnnouncementError::AttachmentTooLarge,
        LearnFileDownloadError::Content => LearnAnnouncementError::InvalidAttachmentContent,
        LearnFileDownloadError::Http(code) => LearnAnnouncementError::HttpStatus {
            status: StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        },
        LearnFileDownloadError::Network => LearnAnnouncementError::Storage,
    }
}

struct TemporaryFile {
    path: PathBuf,
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        learn_client::LearnClientConfig,
        protocol::CsrfToken,
        session::ServiceSessionStateMachine,
    };
    use std::io::Read;
    use std::net::TcpListener;
    use std::thread;

    fn learn_base() -> Url {
        Url::parse("https://learn.tsinghua.edu.cn/").expect("valid base url")
    }

    fn webvpn_learn_base() -> Url {
        Url::parse(
            "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421fcf2408e297e7c4377068ea48d546d30ca8cc97bcc/",
        )
        .expect("valid webvpn url")
    }

    fn learn_csrf(value: &str) -> BoundCsrfToken {
        ServiceSessionStateMachine::new(ServiceId::Learn)
            .bind_csrf(CsrfToken::new(value).expect("valid csrf"))
    }

    fn minimal_png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(45);
        bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 2, 0, 0, 0]); // bit depth, color type, etc.
        bytes.extend_from_slice(&[0, 0, 0, 0]); // dummy CRC
        bytes.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
        bytes
    }

    fn minimal_jpeg_bytes(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[0xff, 0xd8]); // SOI
        bytes.extend_from_slice(&[0xff, 0xc0]); // SOF0
        bytes.extend_from_slice(&11u16.to_be_bytes()); // length
        bytes.push(8); // precision
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&[1, 1, 0x11, 0]); // 1 component
        bytes.extend_from_slice(&[0xff, 0xd9]); // EOI
        bytes
    }

    fn spawn_single_response_server(raw_response: Vec<u8>) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request_line = String::from_utf8_lossy(&buf[..n]).into_owned();
            let _ = stream.write_all(&raw_response);
            let _ = stream.flush();
            request_line
        });
        (format!("http://{addr}/"), handle)
    }

    #[test]
    fn parse_announcement_list_extracts_attachment_name_and_ggnr_str_fallback() {
        let ggnr_b64 = BASE64.encode("<p>Base64 body</p>");
        let json = serde_json::json!({
            "result": "success",
            "object": {
                "aaData": [
                    {
                        "wlkcid": "c-1",
                        "ggid": "g-student",
                        "bt": "期中考试通知",
                        "fbrxm": "张老师",
                        "fbsj": "2026-10-12 09:30:00",
                        "ggnr": ggnr_b64,
                        "fjmc": "  考试范围 &amp; 指南.pdf  ",
                        "sfyd": "否",
                        "sfqd": 1,
                        "sfsc": "是"
                    },
                    {
                        "wlkcid": "c-1",
                        "ggid": "g-teacher",
                        "bt": "课程群二维码",
                        "fbrxm": "李助教",
                        "fbsjStr": "2026-10-13 10:00:00",
                        "ggnr": "",
                        "ggnrStr": "&lt;p&gt;请扫码入群&lt;/p&gt;",
                        "fjbt": "  分组名单.xlsx ",
                        "sfyd": "是",
                        "sfqd": "0",
                        "sfsc": "否"
                    },
                    {
                        "wlkcid": "c-1",
                        "ggid": "g-empty-fj",
                        "bt": "无附件公告",
                        "fbsj": "2026-10-14 08:00:00",
                        "fjmc": "   "
                    }
                ]
            }
        })
        .to_string();

        let items = parse_announcement_list(&json, "c-1", LearnAnnouncementBucket::Active)
            .expect("list should parse");
        assert_eq!(items.len(), 3);

        assert_eq!(items[0].announcement_id, "g-student");
        assert_eq!(items[0].content.as_deref(), Some("<p>Base64 body</p>"));
        assert_eq!(
            items[0].attachment_name.as_deref(),
            Some("考试范围 & 指南.pdf")
        );

        assert_eq!(items[1].announcement_id, "g-teacher");
        assert_eq!(items[1].content.as_deref(), Some("<p>请扫码入群</p>"));
        assert_eq!(items[1].attachment_name.as_deref(), Some("分组名单.xlsx"));

        assert_eq!(items[2].announcement_id, "g-empty-fj");
        assert_eq!(items[2].content, None);
        assert_eq!(items[2].attachment_name, None);
    }

    #[test]
    fn parse_announcement_list_rejects_oversized_or_control_attachment_name() {
        let oversized = "a".repeat(MAX_ATTACHMENT_NAME_CHARS + 1);
        let json = serde_json::json!({
            "result": "success",
            "object": {
                "aaData": [{
                    "wlkcid": "c-1",
                    "ggid": "g-1",
                    "bt": "标题",
                    "fbsj": "2026-10-12 09:30:00",
                    "fjmc": oversized
                }]
            }
        })
        .to_string();
        assert_eq!(
            parse_announcement_list(&json, "c-1", LearnAnnouncementBucket::Active).unwrap_err(),
            LearnAnnouncementParseError::InvalidField {
                index: 0,
                field: "attachment name"
            }
        );

        let with_ctrl = serde_json::json!({
            "result": "success",
            "object": {
                "aaData": [{
                    "wlkcid": "c-1",
                    "ggid": "g-1",
                    "bt": "标题",
                    "fbsj": "2026-10-12 09:30:00",
                    "fjmc": "bad\u{0000}name.pdf"
                }]
            }
        })
        .to_string();
        assert_eq!(
            parse_announcement_list(&with_ctrl, "c-1", LearnAnnouncementBucket::Active).unwrap_err(),
            LearnAnnouncementParseError::InvalidField {
                index: 0,
                field: "attachment name"
            }
        );
    }

    #[test]
    fn parse_announcement_html_handles_qr_images_links_lists_and_tables() {
        let base = learn_base();
        let png_b64 = BASE64.encode(minimal_png_bytes(120, 120));
        let html = format!(
            r#"
            <h1>课程群通知</h1>
            <script>alert('xss')</script>
            <p>请扫描下方二维码：<img src="/b/wlxt/kcgg/wlkc_ggb/student/showImg?id=42&_csrf=secret_tok" alt="微信群二维码">如有问题请联系 <a href="mailto:ta@tsinghua.edu.cn">助教邮箱</a>。</p>
            <p>内嵌图：<img src="data:image/png;base64,{png_b64}" alt="内嵌二维码"/></p>
            <p>外链图：<img src="https://cdn.example.com/poster.png" alt="海报"/></p>
            <p>链接：<a href="/f/wlxt/index?_csrf=leak&amp;tab=1">相对链接</a> 与 <a href="javascript:alert(1)">危险链接</a> 与 <a href="data:text/html,hi">数据链接</a></p>
            <ul>
                <li>第一点<br/>换行说明</li>
                <li>第二点 <a href="https://example.org/doc">参考文档</a></li>
            </ul>
            <table><tr><th>班次</th><th>教室</th></tr><tr><td>1班</td><td>6A101</td></tr></table>
            "#
        );

        let parsed = parse_announcement_html(&html, &base);
        assert_eq!(parsed.images.len(), 2);

        match &parsed.images[0] {
            AnnouncementImageSource::AuthenticatedUrl { url } => {
                assert_eq!(
                    url.as_str(),
                    "https://learn.tsinghua.edu.cn/b/wlxt/kcgg/wlkc_ggb/student/showImg?id=42"
                );
                assert!(!url.as_str().contains("_csrf"));
            }
            other => panic!("expected AuthenticatedUrl, got {other:?}"),
        }
        match &parsed.images[1] {
            AnnouncementImageSource::InlineBytes { mime_type, bytes } => {
                assert_eq!(mime_type, "image/png");
                assert!(!bytes.is_empty());
            }
            other => panic!("expected InlineBytes, got {other:?}"),
        }

        // Verify no script text leaked.
        let debug_all = format!("{:?}", parsed.blocks);
        assert!(!debug_all.contains("alert('xss')"));
        assert!(!debug_all.contains("javascript:"));
        assert!(!debug_all.contains("_csrf=leak"));

        // Verify heading, inline QR image, external image downgraded to Link,
        // relative link with _csrf stripped, unsafe links downgraded to Text,
        // list items with <br>, and table rows.
        assert_eq!(
            parsed.blocks[0],
            AnnouncementBlock::Paragraph {
                spans: vec![AnnouncementInlineSpan::Text {
                    text: "课程群通知".to_owned()
                }]
            }
        );
        assert_eq!(
            parsed.blocks[1],
            AnnouncementBlock::Paragraph {
                spans: vec![AnnouncementInlineSpan::Text {
                    text: "请扫描下方二维码：".to_owned()
                }]
            }
        );
        assert_eq!(
            parsed.blocks[2],
            AnnouncementBlock::Image {
                image_index: 0,
                alt: Some("微信群二维码".to_owned())
            }
        );
        assert_eq!(
            parsed.blocks[3],
            AnnouncementBlock::Paragraph {
                spans: vec![
                    AnnouncementInlineSpan::Text {
                        text: "如有问题请联系 ".to_owned()
                    },
                    AnnouncementInlineSpan::Link {
                        label: "助教邮箱".to_owned(),
                        url: "mailto:ta@tsinghua.edu.cn".to_owned()
                    },
                    AnnouncementInlineSpan::Text {
                        text: "。".to_owned()
                    },
                ]
            }
        );
        assert!(parsed.blocks.contains(&AnnouncementBlock::Image {
            image_index: 1,
            alt: Some("内嵌二维码".to_owned())
        }));
        assert!(parsed.blocks.contains(&AnnouncementBlock::Paragraph {
            spans: vec![
                AnnouncementInlineSpan::Text {
                    text: "外链图：".to_owned()
                },
                AnnouncementInlineSpan::Link {
                    label: "海报".to_owned(),
                    url: "https://cdn.example.com/poster.png".to_owned()
                }
            ]
        }));
        assert!(parsed.blocks.contains(&AnnouncementBlock::Paragraph {
            spans: vec![
                AnnouncementInlineSpan::Text {
                    text: "链接：".to_owned()
                },
                AnnouncementInlineSpan::Link {
                    label: "相对链接".to_owned(),
                    url: "https://learn.tsinghua.edu.cn/f/wlxt/index?tab=1".to_owned()
                },
                AnnouncementInlineSpan::Text {
                    text: " 与 危险链接 与 数据链接".to_owned()
                },
            ]
        }));
        assert!(parsed.blocks.contains(&AnnouncementBlock::ListItem {
            spans: vec![AnnouncementInlineSpan::Text {
                text: "第一点\n换行说明".to_owned()
            }]
        }));
        assert!(parsed.blocks.contains(&AnnouncementBlock::Paragraph {
            spans: vec![AnnouncementInlineSpan::Text {
                text: "班次 | 教室".to_owned()
            }]
        }));
        assert!(parsed.blocks.contains(&AnnouncementBlock::Paragraph {
            spans: vec![AnnouncementInlineSpan::Text {
                text: "1班 | 6A101".to_owned()
            }]
        }));
    }

    #[test]
    fn parse_announcement_html_rejects_svg_fake_png_and_oversized_dimensions() {
        let base = learn_base();
        let svg_b64 = BASE64.encode("<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>");
        let html_disguised_b64 = BASE64.encode("<html><body>not a png</body></html>");
        let bomb_png_b64 = BASE64.encode(minimal_png_bytes(20_000, 20_000));
        let valid_jpg_b64 = BASE64.encode(minimal_jpeg_bytes(320, 240));

        let html = format!(
            r#"
            <img src="data:image/svg+xml;base64,{svg_b64}" alt="svg"/>
            <img src="data:image/png;base64,{html_disguised_b64}" alt="fake"/>
            <img src="data:image/png;base64,{bomb_png_b64}" alt="bomb"/>
            <img src="data:image/jpg;base64,{valid_jpg_b64}" alt="ok"/>
            "#
        );

        let parsed = parse_announcement_html(&html, &base);
        assert_eq!(parsed.images.len(), 1);
        match &parsed.images[0] {
            AnnouncementImageSource::InlineBytes { mime_type, .. } => {
                assert_eq!(mime_type, "image/jpeg");
            }
            other => panic!("expected InlineBytes jpeg, got {other:?}"),
        }
        assert!(parsed.blocks.contains(&AnnouncementBlock::Image {
            image_index: 0,
            alt: Some("ok".to_owned())
        }));
    }

    #[test]
    fn parse_announcement_html_preserves_webvpn_mapping_and_blocks_escape() {
        let base = webvpn_learn_base();
        let html = concat!(
            r#"<img src="/b/wlxt/img?id=1" alt="rel"/>"#,
            r#"<img src="/https/77726476706e69737468656265737421fcf2408e297e7c4377068ea48d546d30ca8cc97bcc/b/wlxt/img?id=2" alt="prefixed"/>"#,
            r#"<img src="/https/77726476706e6973746865626573742100000000000000000000000000000000/b/wlxt/img?id=3" alt="other_map"/>"#,
            r#"<img src="/b/wlxt/../secret.png" alt="traversal"/>"#,
        );
        let parsed = parse_announcement_html(html, &base);
        assert_eq!(parsed.images.len(), 2);
        let expected_prefix =
            "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421fcf2408e297e7c4377068ea48d546d30ca8cc97bcc";
        match &parsed.images[0] {
            AnnouncementImageSource::AuthenticatedUrl { url } => {
                assert_eq!(url.as_str(), format!("{expected_prefix}/b/wlxt/img?id=1"));
            }
            other => panic!("unexpected {other:?}"),
        }
        match &parsed.images[1] {
            AnnouncementImageSource::AuthenticatedUrl { url } => {
                assert_eq!(url.as_str(), format!("{expected_prefix}/b/wlxt/img?id=2"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parse_announcement_html_caps_blocks_and_images_and_handles_plain_text() {
        let base = learn_base();
        let many_blocks: String = (0..600).map(|i| format!("<p>P{i}</p>")).collect();
        let parsed = parse_announcement_html(&many_blocks, &base);
        assert_eq!(parsed.blocks.len(), MAX_PARSED_BLOCKS);

        let many_imgs: String = (0..50)
            .map(|i| format!(r#"<img src="/b/wlxt/img?i={i}"/>"#))
            .collect();
        let parsed_imgs = parse_announcement_html(&many_imgs, &base);
        assert_eq!(parsed_imgs.images.len(), MAX_PARSED_IMAGES);
        assert_eq!(parsed_imgs.blocks.len(), MAX_PARSED_IMAGES);

        let plain = parse_announcement_html("第一行\r\n\r\n第二行", &base);
        assert_eq!(plain.blocks.len(), 2);
        assert_eq!(
            plain.blocks[0],
            AnnouncementBlock::Paragraph {
                spans: vec![AnnouncementInlineSpan::Text {
                    text: "第一行".to_owned()
                }]
            }
        );
        assert_eq!(
            plain.blocks[1],
            AnnouncementBlock::Paragraph {
                spans: vec![AnnouncementInlineSpan::Text {
                    text: "第二行".to_owned()
                }]
            }
        );
    }

    #[test]
    fn build_detail_request_and_parse_detail_html_for_student_and_teacher() {
        let transport = CampusHttpTransport::new("THYou/test").expect("transport");
        let csrf = learn_csrf("tok-detail-1");

        let student_client = LearnClient::new(
            LearnClientConfig::new("https://learn.tsinghua.edu.cn/", CourseRole::Student)
                .expect("config"),
        );
        let req = build_announcement_detail_request(
            &student_client,
            &transport,
            &csrf,
            "c-101",
            "gg-202",
        )
        .expect("student detail request");
        assert_eq!(req.method(), reqwest::Method::GET);
        assert_eq!(
            req.url().as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kcgg/wlkc_ggb/student/beforeViewXs?wlkcid=c-101&id=gg-202&_csrf=tok-detail-1"
        );

        let teacher_client = LearnClient::new(
            LearnClientConfig::new("https://learn.tsinghua.edu.cn/", CourseRole::Teacher)
                .expect("config"),
        );
        let treq = build_announcement_detail_request(
            &teacher_client,
            &transport,
            &csrf,
            "c-101",
            "gg-202",
        )
        .expect("teacher detail request");
        assert_eq!(
            treq.url().as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kcgg/wlkc_ggb/teacher/beforeViewJs?wlkcid=c-101&id=gg-202&_csrf=tok-detail-1"
        );

        let student_html = r#"
            <html><body>
              <div id="ggnr"><p>期中复习资料见附件。</p><img src="/b/wlxt/img?id=9" alt="安排表"/></div>
              <div id="attachment" class="list fujian clearfix">
                <div class="fl">
                  <a href="javascript:void(0)">预览</a>
                  <a class="ml-10" href="/b/wlxt/kcgg/wlkc_ggb/student/downloadFile?wjid=w-99&_csrf=old">下载</a>
                  <span class="color999">2.4 MB</span>
                </div>
              </div>
            </body></html>
        "#;
        let detail = parse_announcement_detail_html(
            student_html,
            CourseRole::Student,
            &learn_base(),
            "c-101",
            "gg-202",
            None,
            Some("复习提纲/2026.pdf"),
        )
        .expect("student detail parse");
        assert!(detail.marked_read);
        assert_eq!(detail.parsed_body.images.len(), 1);
        let attachment = detail.attachment.expect("attachment present");
        assert_eq!(
            attachment.download_url.as_str(),
            "https://learn.tsinghua.edu.cn/b/wlxt/kcgg/wlkc_ggb/student/downloadFile?wjid=w-99"
        );
        assert_eq!(attachment.name, "复习提纲/2026.pdf");
        assert_eq!(attachment.suggested_filename, "复习提纲_2026.pdf");
        assert_eq!(attachment.size.as_deref(), Some("2.4 MB"));

        let teacher_html = r#"
            <html><body>
              <div id="attachment">
                <div class="fl">
                  <a id="wjid" href="/b/wlxt/kcgg/wlkc_ggb/teacher/downloadFile?wjid=tw-1">教学计划.docx</a>
                  <span class="color666">512 KB</span>
                </div>
              </div>
            </body></html>
        "#;
        let tdetail = parse_announcement_detail_html(
            teacher_html,
            CourseRole::Teacher,
            &learn_base(),
            "c-101",
            "gg-202",
            Some("<p>来自列表缓存的正文</p>"),
            None,
        )
        .expect("teacher detail parse");
        assert_eq!(
            tdetail.parsed_body.blocks,
            vec![AnnouncementBlock::Paragraph {
                spans: vec![AnnouncementInlineSpan::Text {
                    text: "来自列表缓存的正文".to_owned()
                }]
            }]
        );
        let t_att = tdetail.attachment.expect("teacher attachment");
        assert_eq!(t_att.name, "教学计划.docx");
        assert_eq!(t_att.suggested_filename, "教学计划.docx");
        assert_eq!(t_att.size.as_deref(), Some("512 KB"));

        let off_origin_html = r#"
            <html><body>
              <div id="attachment"><div class="fl">
                <a class="ml-10" href="https://evil.example/payload.pdf">evil.pdf</a>
              </div></div>
            </body></html>
        "#;
        assert!(matches!(
            parse_announcement_detail_html(
                off_origin_html,
                CourseRole::Student,
                &learn_base(),
                "c-101",
                "gg-202",
                None,
                None,
            ),
            Err(LearnAnnouncementError::InvalidRoute(_))
        ));
    }

    #[tokio::test]
    async fn fetch_announcement_image_appends_csrf_validates_raster_and_blocks_off_origin() {
        let png = minimal_png_bytes(64, 64);
        let mut raw_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            png.len()
        )
        .into_bytes();
        raw_resp.extend_from_slice(&png);
        let (base_str, handle) = spawn_single_response_server(raw_resp);
        let base_url = Url::parse(&base_str).expect("base url");
        let img_url = base_url.join("b/wlxt/img?id=7").expect("img url");
        let original_str = img_url.as_str().to_owned();
        let csrf = learn_csrf("img-csrf-7");
        let transport = CampusHttpTransport::new("THYou/test").expect("transport");

        let fetched = fetch_announcement_image(&img_url, &base_url, &csrf, &transport)
            .await
            .expect("image fetch should succeed");
        assert_eq!(img_url.as_str(), original_str, "stored URL must not mutate");
        assert_eq!(fetched.mime_type, "image/png");
        assert_eq!(fetched.bytes, png);

        let request_text = handle.join().expect("server thread");
        assert!(request_text.contains("GET /b/wlxt/img?id=7&_csrf=img-csrf-7 "));

        // Off-origin URL rejected before any HTTP call.
        let external = Url::parse("https://evil.example/qr.png").expect("external");
        assert!(matches!(
            fetch_announcement_image(&external, &base_url, &csrf, &transport).await,
            Err(LearnAnnouncementError::InvalidRoute(_))
        ));

        // Login HTML returned for an image must fail with SessionExpired.
        let login_html = "<html><body>登录失效，请重新登录</body></html>";
        let login_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{login_html}",
            login_html.len()
        )
        .into_bytes();
        let (base_str2, handle2) = spawn_single_response_server(login_resp);
        let base_url2 = Url::parse(&base_str2).expect("base url 2");
        let img_url2 = base_url2.join("b/wlxt/img?id=8").expect("img url 2");
        assert!(matches!(
            fetch_announcement_image(&img_url2, &base_url2, &csrf, &transport).await,
            Err(LearnAnnouncementError::SessionExpired)
        ));
        let _ = handle2.join();
    }

    #[tokio::test]
    async fn download_announcement_attachment_streams_atomically_and_rejects_bad_content() {
        let payload = b"%PDF-1.7\nhello announcement attachment\n";
        let mut raw_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        )
        .into_bytes();
        raw_resp.extend_from_slice(payload);
        let (base_str, handle) = spawn_single_response_server(raw_resp);
        let base_url = Url::parse(&base_str).expect("base url");
        let dl_url = base_url
            .join("b/wlxt/kcgg/wlkc_ggb/student/downloadFile?wjid=abc")
            .expect("dl url");
        let csrf = learn_csrf("dl-csrf-9");
        let transport = CampusHttpTransport::new("THYou/test").expect("transport");

        let temp_dir = std::env::temp_dir().join(format!("thukit-ann-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        let output_path = temp_dir.join("syllabus.pdf");

        let written = download_announcement_attachment(
            &dl_url,
            &base_url,
            &csrf,
            &transport,
            "syllabus.pdf",
            &output_path,
        )
        .await
        .expect("attachment download should succeed");
        assert_eq!(written, payload.len() as u64);
        assert_eq!(fs::read(&output_path).expect("read saved"), payload);

        let request_text = handle.join().expect("server thread");
        assert!(request_text.contains("_csrf=dl-csrf-9"));

        // Existing destination must be refused without making a network request.
        assert!(matches!(
            download_announcement_attachment(
                &dl_url,
                &base_url,
                &csrf,
                &transport,
                "syllabus.pdf",
                &output_path,
            )
            .await,
            Err(LearnAnnouncementError::DestinationExists)
        ));

        // HTML body disguised as octet-stream must be rejected and leave no target file.
        let bad_body = b"<html><body>unexpected</body></html>";
        let mut bad_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bad_body.len()
        )
        .into_bytes();
        bad_resp.extend_from_slice(bad_body);
        let (base_str2, handle2) = spawn_single_response_server(bad_resp);
        let base_url2 = Url::parse(&base_str2).expect("base url 2");
        let dl_url2 = base_url2
            .join("b/wlxt/kcgg/wlkc_ggb/student/downloadFile?wjid=bad")
            .expect("dl url 2");
        let bad_output = temp_dir.join("bad.pdf");
        assert!(matches!(
            download_announcement_attachment(
                &dl_url2,
                &base_url2,
                &csrf,
                &transport,
                "bad.pdf",
                &bad_output,
            )
            .await,
            Err(LearnAnnouncementError::InvalidAttachmentContent)
        ));
        assert!(!bad_output.exists());
        let _ = handle2.join();

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn fetch_announcement_detail_executes_exclusive_and_detects_expiry() {
        let html = r#"<html><body><div id="ggnr"><p>详情正文</p></div></body></html>"#;
        let raw_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
            html.len()
        )
        .into_bytes();
        let (base_str, handle) = spawn_single_response_server(raw_resp);
        let learn = LearnClient::new(
            LearnClientConfig::new(&base_str, CourseRole::Student).expect("config"),
        );
        let transport = CampusHttpTransport::new("THYou/test").expect("transport");
        let csrf = learn_csrf("det-tok");

        let detail = fetch_announcement_detail(
            &learn,
            &transport,
            &csrf,
            "c-1",
            "g-1",
            None,
            None,
        )
        .await
        .expect("detail should succeed");
        assert!(detail.marked_read);
        assert_eq!(
            detail.parsed_body.blocks,
            vec![AnnouncementBlock::Paragraph {
                spans: vec![AnnouncementInlineSpan::Text {
                    text: "详情正文".to_owned()
                }]
            }]
        );
        let req_line = handle.join().expect("server thread");
        assert!(req_line.contains(
            "GET /f/wlxt/kcgg/wlkc_ggb/student/beforeViewXs?wlkcid=c-1&id=g-1&_csrf=det-tok "
        ));

        let expired_html = "<html><body>登录失效，请重新登录</body></html>";
        let expired_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{expired_html}",
            expired_html.len()
        )
        .into_bytes();
        let (base_str2, handle2) = spawn_single_response_server(expired_resp);
        let learn2 = LearnClient::new(
            LearnClientConfig::new(&base_str2, CourseRole::Student).expect("config"),
        );
        assert!(matches!(
            fetch_announcement_detail(&learn2, &transport, &csrf, "c-1", "g-1", None, None).await,
            Err(LearnAnnouncementError::SessionExpired)
        ));
        let _ = handle2.join();
    }

    #[test]
    fn detail_ignores_outer_chrome_prefers_list_body_and_previews_image_attachment() {
        let base = Url::parse("https://learn.tsinghua.edu.cn/").expect("base");
        let html = r#"
            <html><body>
              <div class="detail">
                <div>发布日期： 对象：</div>
                <div id="attachment">
                  <div class="fl">公告附件 <span class="color9">0.21M</span></div>
                  <a class="ml-10" href="/b/wlxt/kcgg/wlkc_ggb/student/downloadFile?wjid=123">下载</a>
                </div>
                <a href="/f/wlxt/bbs/bbs_tltb/student/beforeIndex">去答疑</a>
                <a href="/f/wlxt/bbs/bbs_tltb/student/beforeIndex2">去讨论</a>
              </div>
            </body></html>
        "#;
        let detail = parse_announcement_detail_html(
            html,
            CourseRole::Student,
            &base,
            "c-1",
            "g-1",
            Some("<p>请同学们扫码进入课程群，并实名</p>"),
            Some("mmqrcode1791788351247.png"),
        )
        .expect("detail should parse cleanly");

        assert_eq!(detail.parsed_body.images.len(), 1);
        assert_eq!(
            detail.parsed_body.blocks,
            vec![
                AnnouncementBlock::Paragraph {
                    spans: vec![AnnouncementInlineSpan::Text {
                        text: "请同学们扫码进入课程群，并实名".to_owned(),
                    }],
                },
                AnnouncementBlock::Image {
                    image_index: 0,
                    alt: Some("mmqrcode1791788351247.png".to_owned()),
                },
            ]
        );
        let attachment = detail.attachment.expect("attachment");
        assert_eq!(attachment.name, "mmqrcode1791788351247.png");
        assert_eq!(attachment.size.as_deref(), Some("0.21M"));
    }
}
