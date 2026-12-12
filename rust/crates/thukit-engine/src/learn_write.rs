//! Write operations for Tsinghua Web Learning (Learn2018 / 网络学堂).
//!
//! This module shares the `base_url`, `_csrf` query parameter, [`LearnClient`],
//! [`BoundCsrfToken`], and [`CampusHttpTransport`] conventions used by
//! `learn_client`, `learn_homework`, `learn_discussions`, and
//! `learn_announcements`.
//!
//! Every mutating request is dispatched exactly once via
//! [`CampusHttpTransport::execute_once_exclusive`] so an unconfirmed write is
//! never silently replayed or redirected across origins.

use std::fmt;

use reqwest::{
    StatusCode, Url,
    header::{CONTENT_TYPE, LOCATION},
};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::{
    learn_client::{
        LearnClient, LearnClientError, LearnPageClassification, is_login_failure_message,
    },
    protocol::{CourseRole, ServiceId},
    session::BoundCsrfToken,
    transport::CampusHttpTransport,
};

/// Student homework submission route (`POST` multipart/form-data).
pub const LEARN_SUBMIT_HOMEWORK_PATH: &str = "/b/wlxt/kczy/zy/student/tjzy";

/// Student discussion topic creation route (`POST` form-urlencoded).
pub const LEARN_STUDENT_DISCUSSION_CREATE_PATH: &str = "/b/wlxt/bbs/bbs_tltb/student/add";

/// Teacher discussion topic creation route (`POST` form-urlencoded).
pub const LEARN_TEACHER_DISCUSSION_CREATE_PATH: &str = "/b/wlxt/bbs/bbs_tltb/teacher/add";

/// Student discussion reply route (`POST` form-urlencoded).
pub const LEARN_STUDENT_DISCUSSION_REPLY_PATH: &str = "/b/wlxt/bbs/bbs_tltb/student/reply";

/// Teacher discussion reply route (`POST` form-urlencoded).
pub const LEARN_TEACHER_DISCUSSION_REPLY_PATH: &str = "/b/wlxt/bbs/bbs_tltb/teacher/reply";

/// Student announcement detail route whose fetch marks the announcement read (`GET`).
pub const LEARN_STUDENT_ANNOUNCEMENT_READ_PATH: &str =
    "/f/wlxt/kcgg/wlkc_ggb/student/beforeViewXs";

/// Teacher announcement detail route (`GET`).
pub const LEARN_TEACHER_ANNOUNCEMENT_READ_PATH: &str =
    "/f/wlxt/kcgg/wlkc_ggb/teacher/beforeViewJs";

/// Student announcement favorite addition route (`GET`, student-only).
pub const LEARN_STUDENT_ANNOUNCEMENT_FAVORITE_ADD_PATH: &str = "/b/xt/wlkc_xsscb/student/add";

/// Student announcement favorite removal route (`GET`, student-only).
pub const LEARN_STUDENT_ANNOUNCEMENT_FAVORITE_DELETE_PATH: &str = "/b/xt/wlkc_xsscb/student/delete";

const LEARN_FAVORITE_ANNOUNCEMENT_TYPE: &str = "KCGG";

const DEFAULT_CSRF_PARAMETER: &str = "_csrf";
const MAX_ID_CHARS: usize = 256;
const MAX_TITLE_CHARS: usize = 512;
const MAX_CONTENT_BYTES: usize = 512 * 1024;
const MAX_ATTACHMENT_BYTES: usize = 50 * 1024 * 1024;
const MAX_FILENAME_CHARS: usize = 255;
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

/// Errors returned by Web Learning write operations.
///
/// Variants never embed raw HTML bodies or CSRF token values.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum LearnWriteError {
    #[error("Learn write session expired")]
    SessionExpired,

    #[error("Learn write role is not permitted for this operation")]
    UnsupportedRole,

    #[error("Learn write CSRF proof or parameter is invalid")]
    InvalidCsrf,

    #[error("Learn write input validation failed: {field}")]
    InvalidInput { field: &'static str },

    #[error("Learn write route or redirect target was rejected")]
    RouteRejected,

    #[error("Learn write network request failed")]
    Network,

    #[error("Learn write returned HTTP status {0}")]
    HttpStatus(u16),

    #[error("Learn write was rejected by server")]
    ServiceRejected { code: Option<i64> },

    #[error("Learn write outcome could not be confirmed")]
    Unconfirmed,
}

/// Optional attachment payload for [`LearnHomeworkSubmission`].
#[derive(Clone, PartialEq, Eq)]
pub struct LearnHomeworkAttachment {
    pub filename: String,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for LearnHomeworkAttachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LearnHomeworkAttachment")
            .field("filename", &self.filename)
            .field("content_type", &self.content_type)
            .field("bytes_len", &self.bytes.len())
            .finish()
    }
}

/// Parameters for submitting student homework (`POST /b/wlxt/kczy/zy/student/tjzy`).
#[derive(Clone, PartialEq, Eq)]
pub struct LearnHomeworkSubmission {
    /// Student homework identifier (`xszyid`).
    pub student_homework_id: String,
    /// Submission body text (`zynr`).
    pub content: String,
    /// Optional attachment uploaded as the `fileupload` multipart field.
    pub attachment: Option<LearnHomeworkAttachment>,
    /// Whether to delete a previously uploaded attachment (`isDeleted=1`).
    pub remove_existing_attachment: bool,
}

impl fmt::Debug for LearnHomeworkSubmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LearnHomeworkSubmission")
            .field("student_homework_id", &self.student_homework_id)
            .field("content_len", &self.content.len())
            .field("has_attachment", &self.attachment.is_some())
            .field("remove_existing_attachment", &self.remove_existing_attachment)
            .finish()
    }
}

/// Parameters for creating a new course discussion post.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCreateDiscussionRequest {
    /// Course identifier (`wlkcid`).
    pub course_id: String,
    /// Optional board identifier (`bqid`).
    pub board_id: Option<String>,
    /// Discussion title (`bt`).
    pub title: String,
    /// Discussion body (`nr`).
    pub content: String,
}

impl fmt::Debug for LearnCreateDiscussionRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LearnCreateDiscussionRequest")
            .field("course_id", &self.course_id)
            .field("board_id", &self.board_id)
            .field("title_len", &self.title.len())
            .field("content_len", &self.content.len())
            .finish()
    }
}

/// Parameters for replying to an existing course discussion topic.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnReplyDiscussionRequest {
    /// Course identifier (`wlkcid`).
    pub course_id: String,
    /// Discussion topic identifier (`id`).
    pub topic_id: String,
    /// Optional parent reply identifier (`hfid`).
    pub parent_reply_id: Option<String>,
    /// Reply body (`nr`).
    pub content: String,
}

impl fmt::Debug for LearnReplyDiscussionRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LearnReplyDiscussionRequest")
            .field("course_id", &self.course_id)
            .field("topic_id", &self.topic_id)
            .field("parent_reply_id", &self.parent_reply_id)
            .field("content_len", &self.content.len())
            .finish()
    }
}

/// Confirmed outcome of a Learn2018 JSON write operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnWriteReceipt {
    /// Optional server-assigned identifier extracted from `object` or `id`.
    pub object_id: Option<String>,
}

/// Confirmed outcome of marking an announcement read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnAnnouncementReadReceipt {
    pub course_id: String,
    pub announcement_id: String,
}

/// Write adapter for Tsinghua Web Learning (Learn2018).
pub struct LearnWriteAdapter {
    learn: LearnClient,
    transport: CampusHttpTransport,
    csrf_parameter: String,
}

impl fmt::Debug for LearnWriteAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LearnWriteAdapter")
            .field("role", &self.learn.config().role())
            .field("csrf_parameter", &self.csrf_parameter)
            .finish()
    }
}

impl LearnWriteAdapter {
    /// Creates a write adapter bound to an existing [`LearnClient`] and
    /// cookie-aware [`CampusHttpTransport`].
    pub fn new(learn: LearnClient, transport: CampusHttpTransport) -> Self {
        Self {
            learn,
            transport,
            csrf_parameter: DEFAULT_CSRF_PARAMETER.to_owned(),
        }
    }

    /// Creates a write adapter directly from a `base_url`, [`CourseRole`], and
    /// shared [`CampusHttpTransport`].
    pub fn with_base_url(
        base_url: &str,
        role: CourseRole,
        transport: CampusHttpTransport,
    ) -> Result<Self, LearnClientError> {
        let config = crate::learn_client::LearnClientConfig::new(base_url, role)?;
        Ok(Self::new(LearnClient::new(config), transport))
    }

    /// Overrides the CSRF query parameter name (defaults to `_csrf`).
    pub fn with_csrf_parameter(
        mut self,
        parameter: impl Into<String>,
    ) -> Result<Self, LearnWriteError> {
        let parameter = parameter.into();
        validate_csrf_parameter(&parameter)?;
        self.csrf_parameter = parameter;
        Ok(self)
    }

    pub fn learn(&self) -> &LearnClient {
        &self.learn
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub fn csrf_parameter(&self) -> &str {
        &self.csrf_parameter
    }

    /// Submits student homework (`POST /b/wlxt/kczy/zy/student/tjzy`) with text
    /// and an optional file attachment.
    pub async fn submit_homework(
        &self,
        csrf: &BoundCsrfToken,
        submission: &LearnHomeworkSubmission,
    ) -> Result<LearnWriteReceipt, LearnWriteError> {
        let boundary = format!("----ThuKitLearnBoundary{}", Uuid::new_v4().simple());
        let request = self.build_submit_homework_request(csrf, submission, &boundary)?;
        let body = self.dispatch_exclusive(request).await?;
        parse_learn_write_json(&body)
    }

    /// Creates a new course discussion topic.
    pub async fn create_discussion_post(
        &self,
        csrf: &BoundCsrfToken,
        post: &LearnCreateDiscussionRequest,
    ) -> Result<LearnWriteReceipt, LearnWriteError> {
        let request = self.build_create_discussion_request(csrf, post)?;
        let body = self.dispatch_exclusive(request).await?;
        parse_learn_write_json(&body)
    }

    /// Posts a reply to an existing course discussion topic.
    pub async fn reply_discussion(
        &self,
        csrf: &BoundCsrfToken,
        reply: &LearnReplyDiscussionRequest,
    ) -> Result<LearnWriteReceipt, LearnWriteError> {
        let request = self.build_reply_discussion_request(csrf, reply)?;
        let body = self.dispatch_exclusive(request).await?;
        parse_learn_write_json(&body)
    }

    /// Marks an announcement read by fetching its Learn2018 detail endpoint
    /// (`GET /f/wlxt/kcgg/wlkc_ggb/student/beforeViewXs` for students).
    pub async fn mark_announcement_read(
        &self,
        csrf: &BoundCsrfToken,
        course_id: &str,
        announcement_id: &str,
    ) -> Result<LearnAnnouncementReadReceipt, LearnWriteError> {
        let request = self.build_mark_announcement_read_request(csrf, course_id, announcement_id)?;
        let body = self.dispatch_exclusive(request).await?;
        validate_announcement_read_body(&body)?;
        Ok(LearnAnnouncementReadReceipt {
            course_id: course_id.to_owned(),
            announcement_id: announcement_id.to_owned(),
        })
    }

    /// Favorites or unfavorites a Learn course announcement (student-only).
    ///
    /// - `favorited == true`: `GET /b/xt/wlkc_xsscb/student/add?ywid=...&ywlx=KCGG&_csrf=...`
    /// - `favorited == false`: `GET /b/xt/wlkc_xsscb/student/delete?ywid=...&_csrf=...`
    pub async fn set_announcement_favorite(
        &self,
        csrf: &BoundCsrfToken,
        announcement_id: &str,
        favorited: bool,
    ) -> Result<bool, LearnWriteError> {
        let request =
            self.build_set_announcement_favorite_request(csrf, announcement_id, favorited)?;
        let body = self.dispatch_exclusive(request).await?;
        parse_announcement_favorite_json(&body)?;
        Ok(favorited)
    }

    /// Builds the `POST /b/wlxt/kczy/zy/student/tjzy` multipart request without
    /// sending it.
    pub fn build_submit_homework_request(
        &self,
        csrf: &BoundCsrfToken,
        submission: &LearnHomeworkSubmission,
        boundary: &str,
    ) -> Result<reqwest::Request, LearnWriteError> {
        if self.learn.config().role() != CourseRole::Student {
            return Err(LearnWriteError::UnsupportedRole);
        }
        validate_bound_csrf(csrf, &self.csrf_parameter)?;
        validate_id(&submission.student_homework_id, "student_homework_id")?;
        validate_content(&submission.content, "content", true)?;
        if submission.content.trim().is_empty()
            && submission.attachment.is_none()
            && !submission.remove_existing_attachment
        {
            return Err(LearnWriteError::InvalidInput { field: "content" });
        }
        if let Some(attachment) = &submission.attachment {
            validate_attachment(attachment)?;
        }
        validate_boundary(boundary)?;

        let url = self.endpoint_with_csrf(LEARN_SUBMIT_HOMEWORK_PATH, csrf)?;
        let body = encode_multipart_homework_body(submission, boundary);
        let content_type = format!("multipart/form-data; boundary={boundary}");

        self.transport
            .client()
            .post(url)
            .header(CONTENT_TYPE, content_type)
            .body(body)
            .build()
            .map_err(|_| LearnWriteError::RouteRejected)
    }

    /// Builds the `POST` form request to create a course discussion post.
    pub fn build_create_discussion_request(
        &self,
        csrf: &BoundCsrfToken,
        post: &LearnCreateDiscussionRequest,
    ) -> Result<reqwest::Request, LearnWriteError> {
        validate_bound_csrf(csrf, &self.csrf_parameter)?;
        validate_id(&post.course_id, "course_id")?;
        if let Some(board_id) = &post.board_id {
            validate_id(board_id, "board_id")?;
        }
        validate_title(&post.title)?;
        validate_content(&post.content, "content", false)?;

        let path = match self.learn.config().role() {
            CourseRole::Student => LEARN_STUDENT_DISCUSSION_CREATE_PATH,
            CourseRole::Teacher => LEARN_TEACHER_DISCUSSION_CREATE_PATH,
        };
        let url = self.endpoint_with_csrf(path, csrf)?;
        let mut form: Vec<(&str, &str)> = Vec::with_capacity(4);
        form.push(("wlkcid", post.course_id.as_str()));
        if let Some(board_id) = post.board_id.as_deref() {
            form.push(("bqid", board_id));
        }
        form.push(("bt", post.title.as_str()));
        form.push(("nr", post.content.as_str()));

        self.transport
            .client()
            .post(url)
            .form(&form)
            .build()
            .map_err(|_| LearnWriteError::RouteRejected)
    }

    /// Builds the `POST` form request to reply to a course discussion topic.
    pub fn build_reply_discussion_request(
        &self,
        csrf: &BoundCsrfToken,
        reply: &LearnReplyDiscussionRequest,
    ) -> Result<reqwest::Request, LearnWriteError> {
        validate_bound_csrf(csrf, &self.csrf_parameter)?;
        validate_id(&reply.course_id, "course_id")?;
        validate_id(&reply.topic_id, "topic_id")?;
        if let Some(parent_reply_id) = &reply.parent_reply_id {
            validate_id(parent_reply_id, "parent_reply_id")?;
        }
        validate_content(&reply.content, "content", false)?;

        let path = match self.learn.config().role() {
            CourseRole::Student => LEARN_STUDENT_DISCUSSION_REPLY_PATH,
            CourseRole::Teacher => LEARN_TEACHER_DISCUSSION_REPLY_PATH,
        };
        let url = self.endpoint_with_csrf(path, csrf)?;
        let mut form: Vec<(&str, &str)> = Vec::with_capacity(4);
        form.push(("wlkcid", reply.course_id.as_str()));
        form.push(("id", reply.topic_id.as_str()));
        if let Some(parent_reply_id) = reply.parent_reply_id.as_deref() {
            form.push(("hfid", parent_reply_id));
        }
        form.push(("nr", reply.content.as_str()));

        self.transport
            .client()
            .post(url)
            .form(&form)
            .build()
            .map_err(|_| LearnWriteError::RouteRejected)
    }

    /// Builds the `GET` request that marks an announcement read.
    pub fn build_mark_announcement_read_request(
        &self,
        csrf: &BoundCsrfToken,
        course_id: &str,
        announcement_id: &str,
    ) -> Result<reqwest::Request, LearnWriteError> {
        validate_bound_csrf(csrf, &self.csrf_parameter)?;
        validate_id(course_id, "course_id")?;
        validate_id(announcement_id, "announcement_id")?;

        let path = match self.learn.config().role() {
            CourseRole::Student => LEARN_STUDENT_ANNOUNCEMENT_READ_PATH,
            CourseRole::Teacher => LEARN_TEACHER_ANNOUNCEMENT_READ_PATH,
        };
        let mut url = self
            .learn
            .resolve_endpoint(path)
            .map_err(|_| LearnWriteError::RouteRejected)?;
        url.query_pairs_mut()
            .append_pair("wlkcid", course_id)
            .append_pair("id", announcement_id)
            .append_pair(&self.csrf_parameter, csrf.as_csrf_token().as_str());

        self.transport
            .client()
            .get(url)
            .build()
            .map_err(|_| LearnWriteError::RouteRejected)
    }

    /// Builds the student-only `GET` request to favorite or unfavorite a Learn
    /// course announcement without sending it.
    pub fn build_set_announcement_favorite_request(
        &self,
        csrf: &BoundCsrfToken,
        announcement_id: &str,
        favorited: bool,
    ) -> Result<reqwest::Request, LearnWriteError> {
        if self.learn.config().role() != CourseRole::Student {
            return Err(LearnWriteError::UnsupportedRole);
        }
        validate_bound_csrf(csrf, &self.csrf_parameter)?;
        validate_id(announcement_id, "announcement_id")?;

        let path = if favorited {
            LEARN_STUDENT_ANNOUNCEMENT_FAVORITE_ADD_PATH
        } else {
            LEARN_STUDENT_ANNOUNCEMENT_FAVORITE_DELETE_PATH
        };
        let mut url = self
            .learn
            .resolve_endpoint(path)
            .map_err(|_| LearnWriteError::RouteRejected)?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("ywid", announcement_id);
            if favorited {
                pairs.append_pair("ywlx", LEARN_FAVORITE_ANNOUNCEMENT_TYPE);
            }
            pairs.append_pair(&self.csrf_parameter, csrf.as_csrf_token().as_str());
        }
        self.transport
            .client()
            .get(url)
            .build()
            .map_err(|_| LearnWriteError::RouteRejected)
    }

    fn endpoint_with_csrf(
        &self,
        path: &str,
        csrf: &BoundCsrfToken,
    ) -> Result<Url, LearnWriteError> {
        let mut url = self
            .learn
            .resolve_endpoint(path)
            .map_err(|_| LearnWriteError::RouteRejected)?;
        url.query_pairs_mut()
            .append_pair(&self.csrf_parameter, csrf.as_csrf_token().as_str());
        Ok(url)
    }

    async fn dispatch_exclusive(
        &self,
        request: reqwest::Request,
    ) -> Result<String, LearnWriteError> {
        let expected_url = request.url().clone();
        let response = self
            .transport
            .execute_once_exclusive(self.transport.client(), request)
            .await
            .map_err(|_| LearnWriteError::Network)?;

        let status = response.status();
        let final_url = response.url().clone();
        let redirect = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| LearnWriteError::RouteRejected)?;

        if response
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE_BYTES as u64)
        {
            return Err(LearnWriteError::Unconfirmed);
        }

        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|_| LearnWriteError::Network)?;
        if body.len() > MAX_RESPONSE_BYTES {
            return Err(LearnWriteError::Unconfirmed);
        }

        let mapped = self
            .learn
            .map_html_response_with_redirect(status, Some(&final_url), redirect.as_deref(), &body)
            .map_err(|error| match error {
                LearnClientError::SessionExpired => LearnWriteError::SessionExpired,
                _ => LearnWriteError::RouteRejected,
            })?;

        if matches!(
            mapped.classification,
            LearnPageClassification::LoginExpired(_)
        ) || matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
        {
            return Err(LearnWriteError::SessionExpired);
        }

        if final_url != expected_url || redirect.is_some() {
            return Err(LearnWriteError::RouteRejected);
        }
        if status != StatusCode::OK {
            return Err(LearnWriteError::HttpStatus(status.as_u16()));
        }

        Ok(body)
    }
}

/// Encodes a [`LearnHomeworkSubmission`] as a `multipart/form-data` payload.
pub fn encode_multipart_homework_body(
    submission: &LearnHomeworkSubmission,
    boundary: &str,
) -> Vec<u8> {
    let mut body = Vec::new();
    append_text_part(&mut body, boundary, "xszyid", &submission.student_homework_id);
    append_text_part(&mut body, boundary, "zynr", &submission.content);
    append_text_part(
        &mut body,
        boundary,
        "isDeleted",
        if submission.remove_existing_attachment {
            "1"
        } else {
            "0"
        },
    );
    if let Some(attachment) = &submission.attachment {
        let content_type = attachment
            .content_type
            .as_deref()
            .unwrap_or("application/octet-stream");
        body.extend_from_slice(b"--");
        body.extend_from_slice(boundary.as_bytes());
        body.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"fileupload\"; filename=\"");
        body.extend_from_slice(attachment.filename.as_bytes());
        body.extend_from_slice(b"\"\r\nContent-Type: ");
        body.extend_from_slice(content_type.as_bytes());
        body.extend_from_slice(b"\r\n\r\n");
        body.extend_from_slice(&attachment.bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(b"--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(b"--\r\n");
    body
}

fn append_text_part(body: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    body.extend_from_slice(b"--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"");
    body.extend_from_slice(name.as_bytes());
    body.extend_from_slice(b"\"\r\n\r\n");
    body.extend_from_slice(value.as_bytes());
    body.extend_from_slice(b"\r\n");
}

/// Parses the JSON envelope returned by Learn2018 write endpoints.
///
/// Learn2018 endpoints typically respond with:
/// - `{"result": "success", "msg": "...", "object": ...}`
/// - `{"result": "error", "msg": "..."}`
/// - `{"code": 0, ...}`
pub fn parse_learn_write_json(body: &str) -> Result<LearnWriteReceipt, LearnWriteError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(LearnWriteError::Unconfirmed);
    }
    let value: Value =
        serde_json::from_str(trimmed).map_err(|_| LearnWriteError::Unconfirmed)?;
    let object = value.as_object().ok_or(LearnWriteError::Unconfirmed)?;

    if let Some(msg) = object.get("msg").and_then(Value::as_str)
        && is_login_failure_message(msg)
    {
        return Err(LearnWriteError::SessionExpired);
    }
    if let Some(message) = object.get("message").and_then(Value::as_str)
        && is_login_failure_message(message)
    {
        return Err(LearnWriteError::SessionExpired);
    }

    if let Some(result) = object.get("result").and_then(Value::as_str) {
        let normalized = result.trim().to_ascii_lowercase();
        if normalized == "success" || normalized == "ok" || normalized == "true" {
            return Ok(LearnWriteReceipt {
                object_id: extract_object_id(object),
            });
        }
        if normalized == "error" || normalized == "fail" || normalized == "false" {
            let code = object.get("code").and_then(Value::as_i64);
            return Err(LearnWriteError::ServiceRejected { code });
        }
        return Err(LearnWriteError::Unconfirmed);
    }

    if let Some(success) = object.get("success").and_then(Value::as_bool) {
        return if success {
            Ok(LearnWriteReceipt {
                object_id: extract_object_id(object),
            })
        } else {
            Err(LearnWriteError::ServiceRejected {
                code: object.get("code").and_then(Value::as_i64),
            })
        };
    }

    if let Some(code) = object.get("code").and_then(Value::as_i64) {
        return if code == 0 {
            Ok(LearnWriteReceipt {
                object_id: extract_object_id(object),
            })
        } else {
            Err(LearnWriteError::ServiceRejected { code: Some(code) })
        };
    }

    Err(LearnWriteError::Unconfirmed)
}

fn extract_object_id(object: &serde_json::Map<String, Value>) -> Option<String> {
    for key in ["object", "id", "data"] {
        match object.get(key) {
            Some(Value::String(s)) if !s.trim().is_empty() && !s.chars().any(char::is_control) => {
                return Some(s.trim().to_owned());
            }
            Some(Value::Object(inner)) => {
                if let Some(id) = inner.get("id").and_then(Value::as_str)
                    && !id.trim().is_empty()
                    && !id.chars().any(char::is_control)
                {
                    return Some(id.trim().to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

/// Validates that the announcement read/detail response is a non-empty page
/// that did not carry an embedded login failure message.
pub fn validate_announcement_read_body(body: &str) -> Result<(), LearnWriteError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(LearnWriteError::Unconfirmed);
    }
    if is_login_failure_message(trimmed) {
        return Err(LearnWriteError::SessionExpired);
    }
    Ok(())
}

/// Validates the strict JSON envelope returned by Learn2018 student
/// announcement favorite add/delete endpoints (`"result": "success"`).
pub fn parse_announcement_favorite_json(body: &str) -> Result<(), LearnWriteError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(LearnWriteError::Unconfirmed);
    }
    let value: Value = serde_json::from_str(trimmed).map_err(|_| LearnWriteError::Unconfirmed)?;
    let object = value.as_object().ok_or(LearnWriteError::Unconfirmed)?;

    if let Some(msg) = object.get("msg").and_then(Value::as_str)
        && is_login_failure_message(msg)
    {
        return Err(LearnWriteError::SessionExpired);
    }
    if let Some(message) = object.get("message").and_then(Value::as_str)
        && is_login_failure_message(message)
    {
        return Err(LearnWriteError::SessionExpired);
    }

    match object.get("result").and_then(Value::as_str) {
        Some("success") => Ok(()),
        Some(other) => {
            let normalized = other.trim().to_ascii_lowercase();
            if matches!(normalized.as_str(), "error" | "fail" | "false") {
                Err(LearnWriteError::ServiceRejected {
                    code: object.get("code").and_then(Value::as_i64),
                })
            } else {
                Err(LearnWriteError::Unconfirmed)
            }
        }
        None => Err(LearnWriteError::Unconfirmed),
    }
}

fn validate_bound_csrf(csrf: &BoundCsrfToken, csrf_parameter: &str) -> Result<(), LearnWriteError> {
    if csrf.service() != ServiceId::Learn {
        return Err(LearnWriteError::InvalidCsrf);
    }
    validate_csrf_parameter(csrf_parameter)?;
    if csrf.as_csrf_token().as_str().trim().is_empty() {
        return Err(LearnWriteError::InvalidCsrf);
    }
    Ok(())
}

fn validate_csrf_parameter(parameter: &str) -> Result<(), LearnWriteError> {
    if parameter.trim().is_empty()
        || parameter.len() > 64
        || parameter
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '&' | '=' | '?' | '#'))
    {
        return Err(LearnWriteError::InvalidCsrf);
    }
    Ok(())
}

fn validate_id(value: &str, field: &'static str) -> Result<(), LearnWriteError> {
    if value.trim().is_empty()
        || value.len() > MAX_ID_CHARS
        || value.chars().any(char::is_control)
    {
        return Err(LearnWriteError::InvalidInput { field });
    }
    Ok(())
}

fn validate_title(title: &str) -> Result<(), LearnWriteError> {
    if title.trim().is_empty()
        || title.chars().count() > MAX_TITLE_CHARS
        || title.chars().any(char::is_control)
    {
        return Err(LearnWriteError::InvalidInput { field: "title" });
    }
    Ok(())
}

fn validate_content(
    content: &str,
    field: &'static str,
    allow_empty: bool,
) -> Result<(), LearnWriteError> {
    if (!allow_empty && content.trim().is_empty()) || content.len() > MAX_CONTENT_BYTES {
        return Err(LearnWriteError::InvalidInput { field });
    }
    if content
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return Err(LearnWriteError::InvalidInput { field });
    }
    Ok(())
}

fn validate_attachment(attachment: &LearnHomeworkAttachment) -> Result<(), LearnWriteError> {
    if attachment.filename.trim().is_empty()
        || attachment.filename.chars().count() > MAX_FILENAME_CHARS
        || attachment.filename.chars().any(|ch| {
            ch.is_control() || matches!(ch, '"' | '\\' | '/' | '\r' | '\n')
        })
    {
        return Err(LearnWriteError::InvalidInput {
            field: "attachment.filename",
        });
    }
    if attachment.bytes.is_empty() || attachment.bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(LearnWriteError::InvalidInput {
            field: "attachment.bytes",
        });
    }
    if let Some(content_type) = &attachment.content_type
        && (content_type.trim().is_empty()
            || content_type.len() > 128
            || content_type.chars().any(char::is_control))
    {
        return Err(LearnWriteError::InvalidInput {
            field: "attachment.content_type",
        });
    }
    Ok(())
}

fn validate_boundary(boundary: &str) -> Result<(), LearnWriteError> {
    if boundary.is_empty()
        || boundary.len() > 70
        || !boundary
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(LearnWriteError::InvalidInput { field: "boundary" });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::CsrfToken;

    fn test_adapter(role: CourseRole) -> LearnWriteAdapter {
        let transport = CampusHttpTransport::new("THYou/test").expect("transport");
        LearnWriteAdapter::with_base_url("https://learn.tsinghua.edu.cn/", role, transport)
            .expect("adapter")
    }

    fn learn_csrf(value: &str) -> BoundCsrfToken {
        crate::session::ServiceSessionStateMachine::new(ServiceId::Learn)
            .bind_csrf(CsrfToken::new(value).expect("valid csrf token"))
    }

    #[test]
    fn build_submit_homework_request_encodes_multipart_with_attachment() {
        let adapter = test_adapter(CourseRole::Student);
        let csrf = learn_csrf("csrf-token-123");
        let submission = LearnHomeworkSubmission {
            student_homework_id: "xszy-001".to_owned(),
            content: "Here is my solution.".to_owned(),
            attachment: Some(LearnHomeworkAttachment {
                filename: "hw1.pdf".to_owned(),
                content_type: Some("application/pdf".to_owned()),
                bytes: b"%PDF-1.7\n...".to_vec(),
            }),
            remove_existing_attachment: false,
        };

        let request = adapter
            .build_submit_homework_request(&csrf, &submission, "TestBoundary42")
            .expect("request should build");

        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(
            request.url().as_str(),
            "https://learn.tsinghua.edu.cn/b/wlxt/kczy/zy/student/tjzy?_csrf=csrf-token-123"
        );
        assert_eq!(
            request.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("multipart/form-data; boundary=TestBoundary42")
        );

        let body_bytes = request
            .body()
            .and_then(|b| b.as_bytes())
            .expect("in-memory multipart body");
        let body_str = std::str::from_utf8(body_bytes).expect("utf-8 test payload");
        assert!(body_str.contains("name=\"xszyid\"\r\n\r\nxszy-001\r\n"));
        assert!(body_str.contains("name=\"zynr\"\r\n\r\nHere is my solution.\r\n"));
        assert!(body_str.contains("name=\"isDeleted\"\r\n\r\n0\r\n"));
        assert!(body_str.contains(
            "name=\"fileupload\"; filename=\"hw1.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.7\n...\r\n"
        ));
        assert!(body_str.ends_with("--TestBoundary42--\r\n"));
    }

    #[test]
    fn build_submit_homework_rejects_teacher_role_and_bad_filename() {
        let teacher = test_adapter(CourseRole::Teacher);
        let csrf = learn_csrf("csrf-123");
        let submission = LearnHomeworkSubmission {
            student_homework_id: "xszy-001".to_owned(),
            content: "answer".to_owned(),
            attachment: None,
            remove_existing_attachment: false,
        };
        assert_eq!(
            teacher.build_submit_homework_request(&csrf, &submission, "B1").unwrap_err(),
            LearnWriteError::UnsupportedRole
        );

        let student = test_adapter(CourseRole::Student);
        let bad_attachment = LearnHomeworkSubmission {
            student_homework_id: "xszy-001".to_owned(),
            content: "answer".to_owned(),
            attachment: Some(LearnHomeworkAttachment {
                filename: "../evil.pdf".to_owned(),
                content_type: None,
                bytes: vec![1, 2, 3],
            }),
            remove_existing_attachment: false,
        };
        assert_eq!(
            student
                .build_submit_homework_request(&csrf, &bad_attachment, "B1")
                .unwrap_err(),
            LearnWriteError::InvalidInput {
                field: "attachment.filename"
            }
        );
    }

    #[test]
    fn build_create_and_reply_discussion_requests_use_role_paths_and_csrf() {
        let adapter = test_adapter(CourseRole::Student);
        let csrf = learn_csrf("tok-999");

        let create_req = adapter
            .build_create_discussion_request(
                &csrf,
                &LearnCreateDiscussionRequest {
                    course_id: "2026-2027-1-1010001-0".to_owned(),
                    board_id: Some("bq-1".to_owned()),
                    title: "Question about Lab 2".to_owned(),
                    content: "Can we use Rust?".to_owned(),
                },
            )
            .expect("create discussion request");
        assert_eq!(create_req.method(), reqwest::Method::POST);
        assert_eq!(
            create_req.url().as_str(),
            "https://learn.tsinghua.edu.cn/b/wlxt/bbs/bbs_tltb/student/add?_csrf=tok-999"
        );
        let create_body = std::str::from_utf8(
            create_req.body().and_then(|b| b.as_bytes()).expect("body"),
        )
        .expect("utf8");
        assert!(create_body.contains("wlkcid=2026-2027-1-1010001-0"));
        assert!(create_body.contains("bqid=bq-1"));
        assert!(create_body.contains("bt=Question+about+Lab+2"));
        assert!(create_body.contains("nr=Can+we+use+Rust%3F"));

        let reply_req = adapter
            .build_reply_discussion_request(
                &csrf,
                &LearnReplyDiscussionRequest {
                    course_id: "2026-2027-1-1010001-0".to_owned(),
                    topic_id: "topic-77".to_owned(),
                    parent_reply_id: Some("reply-12".to_owned()),
                    content: "Yes, Cargo is fine.".to_owned(),
                },
            )
            .expect("reply discussion request");
        assert_eq!(reply_req.method(), reqwest::Method::POST);
        assert_eq!(
            reply_req.url().as_str(),
            "https://learn.tsinghua.edu.cn/b/wlxt/bbs/bbs_tltb/student/reply?_csrf=tok-999"
        );
        let reply_body = std::str::from_utf8(
            reply_req.body().and_then(|b| b.as_bytes()).expect("body"),
        )
        .expect("utf8");
        assert!(reply_body.contains("wlkcid=2026-2027-1-1010001-0"));
        assert!(reply_body.contains("id=topic-77"));
        assert!(reply_body.contains("hfid=reply-12"));
    }

    #[test]
    fn build_mark_announcement_read_request_uses_before_view_endpoint() {
        let adapter = test_adapter(CourseRole::Student);
        let csrf = learn_csrf("tok-abc");
        let req = adapter
            .build_mark_announcement_read_request(&csrf, "2026-2027-1-1010001-0", "gg-42")
            .expect("mark read request");
        assert_eq!(req.method(), reqwest::Method::GET);
        assert_eq!(
            req.url().as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kcgg/wlkc_ggb/student/beforeViewXs?wlkcid=2026-2027-1-1010001-0&id=gg-42&_csrf=tok-abc"
        );
    }

    #[test]
    fn parse_learn_write_json_handles_success_rejection_session_and_malformed() {
        assert_eq!(
            parse_learn_write_json(r#"{"result":"success","msg":"提交成功","object":"post-1"}"#),
            Ok(LearnWriteReceipt {
                object_id: Some("post-1".to_owned())
            })
        );
        assert_eq!(
            parse_learn_write_json(r#"{"result":"error","msg":"已过截止时间"}"#),
            Err(LearnWriteError::ServiceRejected { code: None })
        );
        assert_eq!(
            parse_learn_write_json(r#"{"result":"error","msg":"登录失效，请重新登录"}"#),
            Err(LearnWriteError::SessionExpired)
        );
        assert_eq!(
            parse_learn_write_json(r#"{"code":0,"data":{"id":"rec-9"}}"#),
            Ok(LearnWriteReceipt {
                object_id: Some("rec-9".to_owned())
            })
        );
        assert_eq!(
            parse_learn_write_json("<html>unexpected</html>"),
            Err(LearnWriteError::Unconfirmed)
        );
    }

    #[test]
    fn rejects_non_learn_csrf_binding() {
        let adapter = test_adapter(CourseRole::Student);
        let wrong_csrf = crate::session::ServiceSessionStateMachine::new(ServiceId::Info)
            .bind_csrf(CsrfToken::new("info-token").expect("token"));
        assert_eq!(
            adapter
                .build_mark_announcement_read_request(&wrong_csrf, "course-1", "gg-1")
                .unwrap_err(),
            LearnWriteError::InvalidCsrf
        );
        assert_eq!(
            adapter
                .build_set_announcement_favorite_request(&wrong_csrf, "gg-1", true)
                .unwrap_err(),
            LearnWriteError::InvalidCsrf
        );
    }

    #[test]
    fn build_set_announcement_favorite_requests_encode_add_and_delete_for_student_only() {
        let student = test_adapter(CourseRole::Student);
        let csrf = learn_csrf("fav-tok-1");

        let add_req = student
            .build_set_announcement_favorite_request(&csrf, "gg-99", true)
            .expect("favorite add request");
        assert_eq!(add_req.method(), reqwest::Method::GET);
        assert_eq!(
            add_req.url().as_str(),
            "https://learn.tsinghua.edu.cn/b/xt/wlkc_xsscb/student/add?ywid=gg-99&ywlx=KCGG&_csrf=fav-tok-1"
        );

        let delete_req = student
            .build_set_announcement_favorite_request(&csrf, "gg-99", false)
            .expect("favorite delete request");
        assert_eq!(delete_req.method(), reqwest::Method::GET);
        assert_eq!(
            delete_req.url().as_str(),
            "https://learn.tsinghua.edu.cn/b/xt/wlkc_xsscb/student/delete?ywid=gg-99&_csrf=fav-tok-1"
        );

        let teacher = test_adapter(CourseRole::Teacher);
        assert_eq!(
            teacher
                .build_set_announcement_favorite_request(&csrf, "gg-99", true)
                .unwrap_err(),
            LearnWriteError::UnsupportedRole
        );
        assert_eq!(
            teacher
                .build_set_announcement_favorite_request(&csrf, "gg-99", false)
                .unwrap_err(),
            LearnWriteError::UnsupportedRole
        );

        assert_eq!(
            student
                .build_set_announcement_favorite_request(&csrf, "  ", true)
                .unwrap_err(),
            LearnWriteError::InvalidInput {
                field: "announcement_id"
            }
        );
        assert_eq!(
            student
                .build_set_announcement_favorite_request(&csrf, "gg\n1", true)
                .unwrap_err(),
            LearnWriteError::InvalidInput {
                field: "announcement_id"
            }
        );
    }

    #[test]
    fn parse_announcement_favorite_json_enforces_strict_result_success() {
        assert_eq!(
            parse_announcement_favorite_json(r#"{"result":"success","msg":"操作成功"}"#),
            Ok(())
        );
        assert_eq!(
            parse_announcement_favorite_json(r#"{"result":"error","msg":"收藏失败","code":400}"#),
            Err(LearnWriteError::ServiceRejected { code: Some(400) })
        );
        assert_eq!(
            parse_announcement_favorite_json(r#"{"result":"error","msg":"登录失效，请重新登录"}"#),
            Err(LearnWriteError::SessionExpired)
        );
        assert_eq!(
            parse_announcement_favorite_json(r#"{"result":"ok"}"#),
            Err(LearnWriteError::Unconfirmed)
        );
        assert_eq!(
            parse_announcement_favorite_json(r#"{"code":0}"#),
            Err(LearnWriteError::Unconfirmed)
        );
        assert_eq!(
            parse_announcement_favorite_json("<html>login</html>"),
            Err(LearnWriteError::Unconfirmed)
        );
    }

    #[tokio::test]
    async fn set_announcement_favorite_executes_exclusive_and_validates_response() {
        use std::io::{Read, Write as _};
        use std::net::TcpListener;
        use std::thread;

        let body = r#"{"result":"success","msg":"收藏成功"}"#;
        let raw_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("addr");
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let _ = stream.write_all(&raw_resp);
            let _ = stream.flush();
            req
        });

        let transport = CampusHttpTransport::new("THYou/test").expect("transport");
        let adapter = LearnWriteAdapter::with_base_url(
            &format!("http://{addr}/"),
            CourseRole::Student,
            transport,
        )
        .expect("adapter");
        let csrf = learn_csrf("tok-live-fav");
        let result = adapter
            .set_announcement_favorite(&csrf, "gg-55", true)
            .await
            .expect("favorite should succeed");
        assert!(result);

        let req_text = handle.join().expect("server thread");
        assert!(req_text.contains(
            "GET /b/xt/wlkc_xsscb/student/add?ywid=gg-55&ywlx=KCGG&_csrf=tok-live-fav "
        ));
    }
}
