//! Read-only adapter for Tsinghua Hetang Yuketang (`荷塘雨课堂`, `https://pro.yuketang.cn/`).
//!
//! Live-verified endpoints on `https://pro.yuketang.cn`:
//!
//! * Landing / web shell:
//!   * `GET /` -> `302` -> `/web` (`200 text/html`)
//!   * `GET /v2/web/index` (`200 text/html`, PC web application shell)
//! * Session & user profile:
//!   * `GET /v2/api/web/userinfo` (v2 envelope: HTTP `401` `{"errcode":401002,"errmsg":"Cookie has no sessionid"}` when unauthenticated)
//!   * `GET /api/v3/user/basic-info` (v3 envelope: HTTP `200` `{"code":50000,"msg":"UNAUTHENTICATED","data":""}` when unauthenticated)
//! * Student classroom / course list:
//!   * `GET /v2/api/web/courses/list?identity=2` (`identity=2` selects student enrollments)
//! * Course learning logs & activities:
//!   * `GET /v2/api/web/logs/learn/{classroom_id}?actype=-1&page={page}&offset={offset}&sort=-1`
//! * Presentation, card, and replay details:
//!   * `GET /v2/api/web/cards/detlist/{card_id}?classroom_id={classroom_id}`
//!   * `GET /v2/api/web/lessonaudience/presentation/{presentation_id}`
//!   * `GET /api/v3/classroom/presentation/fetch?presentation_id={presentation_id}`
//!   * `GET /api/v3/classroom/lesson/replay/info?lesson_id={lesson_id}`
//!
//! Authentication relies on the `sessionid` cookie on `pro.yuketang.cn` (obtained via
//! Tsinghua / Yuketang web login) plus the `xtbz: ykt` header used by the PC web frontend.

use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, CONTENT_TYPE, HeaderValue, LOCATION, REFERER},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::telemetry::timing::read_text;
use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for Tsinghua Hetang Yuketang.
pub const YUKETANG_BASE_URL: &str = "https://pro.yuketang.cn";
/// Web login landing path (used as `Referer` during QR login).
pub const YUKETANG_WEB_LOGIN_PATH: &str = "/web";
/// Web shell entry path (used as the `Referer` header on API calls).
pub const YUKETANG_WEB_INDEX_PATH: &str = "/v2/web/index";
/// v3 QR code pre-info endpoint (`GET`, returns `qrContent` + signed JWT `token`).
pub const YUKETANG_QR_PRE_INFO_PATH: &str = "/api/v3/user/login/app-web-pre-info";
/// v3 QR code long-poll confirmation endpoint (`POST {"token": "..."}`).
pub const YUKETANG_QR_LOGIN_CONFIRM_PATH: &str = "/api/v3/user/login/app-web-login";
/// Legacy PC web login cookie-exchange endpoint (`POST {"UserID": ..., "Auth": "..."}`).
pub const YUKETANG_PC_WEB_LOGIN_PATH: &str = "/pc/web_login";
/// v2 session and user info endpoint.
pub const YUKETANG_USERINFO_PATH: &str = "/v2/api/web/userinfo";
/// v3 basic user info endpoint.
pub const YUKETANG_BASIC_INFO_PATH: &str = "/api/v3/user/basic-info";
/// Student classroom/course list endpoint (`identity=2` for student role).
pub const YUKETANG_COURSES_LIST_PATH: &str = "/v2/api/web/courses/list";
/// Prefix for course learning logs (`/v2/api/web/logs/learn/{classroom_id}`).
pub const YUKETANG_LEARN_LOGS_PREFIX: &str = "/v2/api/web/logs/learn";
/// Prefix for classroom metadata (`/v2/api/web/classrooms/{classroom_id}`).
pub const YUKETANG_CLASSROOMS_PREFIX: &str = "/v2/api/web/classrooms";
/// MOOC / SPOC chapter outline endpoint (`/mooc-api/v1/lms/learn/course/chapter`).
pub const YUKETANG_MOOC_CHAPTER_PATH: &str = "/mooc-api/v1/lms/learn/course/chapter";
/// Prefix for courseware card detail lists (`/v2/api/web/cards/detlist/{card_id}`).
pub const YUKETANG_CARDS_DETLIST_PREFIX: &str = "/v2/api/web/cards/detlist";
/// Prefix for audience presentation details (`/v2/api/web/lessonaudience/presentation/{id}`).
pub const YUKETANG_LESSON_PRESENTATION_PREFIX: &str = "/v2/api/web/lessonaudience/presentation";
/// v3 presentation fetch endpoint.
pub const YUKETANG_PRESENTATION_FETCH_PATH: &str = "/api/v3/classroom/presentation/fetch";
/// v3 lesson replay info endpoint.
pub const YUKETANG_REPLAY_INFO_PATH: &str = "/api/v3/classroom/lesson/replay/info";

/// Student role query parameter for [`YUKETANG_COURSES_LIST_PATH`].
pub const YUKETANG_STUDENT_IDENTITY: u8 = 2;
/// `xtbz` platform header value observed in the `pro.yuketang.cn` frontend bundle.
pub const YUKETANG_XTBZ_HEADER: &str = "xtbz";
pub const YUKETANG_XTBZ_VALUE: &str = "ykt";
/// Candidate CAS / Tsinghua SSO entry paths on `pro.yuketang.cn`.
pub const YUKETANG_CAS_LOGIN_PATHS: &[&str] = &[
    "/v/index/cas_login",
    "/pro/lms/cas",
    "/cas/login",
];

/// Maximum JSON response size accepted from Yuketang endpoints.
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
/// v2 error code returned when the `sessionid` cookie is absent or expired.
const V2_ERRCODE_NO_SESSION: i64 = 401_002;
/// v3 error code returned for unauthenticated requests.
const V3_CODE_UNAUTHENTICATED: i64 = 50_000;

/// Authenticated user summary returned by Yuketang session check endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangUserInfo {
    pub user_id: u64,
    pub name: String,
    pub school_number: Option<String>,
    pub school_name: Option<String>,
    pub avatar_url: Option<String>,
    pub email: Option<String>,
}

/// QR code login session returned by `GET /api/v3/user/login/app-web-pre-info`.
///
/// The client renders `qr_content` as a QR code for the user to scan with WeChat
/// or the Yuketang app, and passes `token` to [`YuketangAdapter::poll_qr_login`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangQrLoginSession {
    /// URL payload to encode into the QR code (`data.qrContent`).
    pub qr_content: String,
    /// Optional pre-rendered QR image URL/data URI if returned (`data.qrImage`).
    pub qr_image: Option<String>,
    /// Signed JWT login token passed to `POST /api/v3/user/login/app-web-login`.
    pub token: String,
    /// Best-effort expiration timestamp decoded from the JWT `exp` claim.
    pub expires_at: Option<DateTime<Utc>>,
}

/// Outcome of one [`YuketangAdapter::poll_qr_login`] call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum YuketangQrLoginPollResult {
    /// User has not yet scanned/confirmed before the poll timeout elapsed.
    Pending,
    /// QR scan succeeded and session cookies have been stored in the shared cookie jar.
    Authenticated {
        user_id: Option<u64>,
        auth: Option<String>,
        has_session_cookie: bool,
    },
    /// Upstream requires secondary TOTP verification (`50201`) or binding (`50202`).
    TotpRequired {
        /// `"verify"` (code `50201`) or `"bind"` (code `50202`).
        flow: String,
        /// `challengeToken` or `bindToken` returned by upstream.
        token: String,
    },
    /// The QR login token expired or was rejected; caller should start a fresh session.
    Expired {
        message: String,
    },
}

/// Current Yuketang authentication state returned by [`YuketangAdapter::check_login_status`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangLoginStatus {
    pub authenticated: bool,
    pub has_session_cookie: bool,
    pub user: Option<YuketangUserInfo>,
}

/// A student-enrolled classroom / course returned by `/v2/api/web/courses/list?identity=2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangCourse {
    pub classroom_id: u64,
    pub course_id: u64,
    pub classroom_name: String,
    pub course_name: String,
    pub teacher_name: Option<String>,
    pub term: Option<String>,
    pub cover_url: Option<String>,
    pub university_id: Option<u64>,
}

/// Normalized category of a Yuketang classroom learning activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YuketangActivityKind {
    Homework,
    Quiz,
    Presentation,
    Replay,
    Announcement,
    Other,
}

impl YuketangActivityKind {
    /// Maps Yuketang's numeric activity `type` code (and optional text hint) to a typed kind.
    pub fn from_raw(raw_type: i64, type_label: Option<&str>) -> Self {
        match raw_type {
            // 1 / 14: live lesson or recorded classroom replay
            1 | 14 => Self::Replay,
            // 2: slide deck / courseware presentation
            2 => Self::Presentation,
            // 3 / 4 / 20: in-class or standalone quiz / MOOC online exam
            3 | 4 | 20 => Self::Quiz,
            // 5 / 9: course announcement / notice
            5 | 9 => Self::Announcement,
            // 6 / 15: homework / exercise / assignment / MOOC online study unit
            6 | 15 => Self::Homework,
            _ => match type_label.map(|s| s.trim().to_ascii_lowercase()) {
                Some(ref s) if s.contains("homework") || s.contains("exercise") || s.contains("作业") => {
                    Self::Homework
                }
                Some(ref s) if s.contains("quiz") || s.contains("exam") || s.contains("测验") || s.contains("试卷") => {
                    Self::Quiz
                }
                Some(ref s)
                    if s.contains("ppt")
                        || s.contains("slide")
                        || s.contains("presentation")
                        || s.contains("课件") =>
                {
                    Self::Presentation
                }
                Some(ref s)
                    if s.contains("replay")
                        || s.contains("lesson")
                        || s.contains("video")
                        || s.contains("回放")
                        || s.contains("课堂") =>
                {
                    Self::Replay
                }
                Some(ref s) if s.contains("notice") || s.contains("announce") || s.contains("公告") => {
                    Self::Announcement
                }
                _ => Self::Other,
            },
        }
    }
}

/// One activity entry from `/v2/api/web/logs/learn/{classroom_id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangActivity {
    pub id: u64,
    pub classroom_id: u64,
    pub courseware_id: Option<String>,
    pub kind: YuketangActivityKind,
    pub raw_type: i64,
    pub title: String,
    pub created_at: Option<DateTime<Utc>>,
    pub deadline: Option<DateTime<Utc>>,
    pub status: Option<String>,
    pub problem_count: Option<u32>,
}

/// One page of classroom learning logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangActivityPage {
    pub classroom_id: u64,
    pub page: u32,
    pub offset: u32,
    pub total: u64,
    pub has_more: bool,
    pub activities: Vec<YuketangActivity>,
}

/// One slide inside a Yuketang presentation or card deck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangSlide {
    pub index: u32,
    pub cover_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub has_problem: bool,
}

/// Presentation metadata and slides returned by `/api/v3/classroom/presentation/fetch`
/// or `/v2/api/web/lessonaudience/presentation/{presentation_id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangPresentationDetail {
    pub presentation_id: u64,
    pub title: String,
    pub slides: Vec<YuketangSlide>,
}

/// Card detail payload returned by `/v2/api/web/cards/detlist/{card_id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangCardDetail {
    pub card_id: u64,
    pub classroom_id: u64,
    pub title: String,
    pub slide_count: u32,
    pub slides: Vec<YuketangSlide>,
}

/// Lesson replay metadata returned by `/api/v3/classroom/lesson/replay/info`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YuketangReplayInfo {
    pub lesson_id: u64,
    pub title: String,
    pub duration_seconds: Option<u64>,
    pub video_url: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
}

/// Errors returned by [`YuketangAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum YuketangAdapterError {
    #[error("invalid Yuketang base URL: {0}")]
    InvalidBaseUrl(String),

    #[error("Yuketang session is missing or expired")]
    SessionExpired,

    #[error("Yuketang redirected to an unexpected origin")]
    UnexpectedOrigin,

    #[error("Yuketang HTTP request failed: {0}")]
    Transport(#[from] TransportError),

    #[error("Yuketang returned unexpected HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("Yuketang API error ({code}): {message}")]
    ApiError { code: i64, message: String },

    #[error("Yuketang response could not be parsed: {0}")]
    Parse(String),

    #[error("Yuketang response exceeded size limit or was not JSON")]
    UnexpectedResponse,
}

/// Read-only HTTP adapter for Tsinghua Hetang Yuketang (`pro.yuketang.cn`).
#[derive(Clone)]
pub struct YuketangAdapter {
    transport: CampusHttpTransport,
    base_url: Url,
}

impl std::fmt::Debug for YuketangAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YuketangAdapter")
            .field("base_url", &self.base_url.as_str())
            .finish()
    }
}

impl YuketangAdapter {
    /// Creates an adapter targeting `https://pro.yuketang.cn`.
    pub fn new(transport: CampusHttpTransport) -> Result<Self, YuketangAdapterError> {
        let base_url = Url::parse(YUKETANG_BASE_URL)
            .map_err(|err| YuketangAdapterError::InvalidBaseUrl(err.to_string()))?;
        Ok(Self {
            transport,
            base_url,
        })
    }

    /// Creates an adapter targeting a custom origin (for tests or reverse-proxy setups).
    pub fn with_base_url(
        transport: CampusHttpTransport,
        base_url: Url,
    ) -> Result<Self, YuketangAdapterError> {
        if !matches!(base_url.scheme(), "http" | "https") || base_url.host_str().is_none() {
            return Err(YuketangAdapterError::InvalidBaseUrl(
                base_url.as_str().to_owned(),
            ));
        }
        Ok(Self {
            transport,
            base_url,
        })
    }

    /// Returns the configured base origin URL.
    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// Returns a reference to the underlying shared transport.
    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Returns `true` when the shared cookie jar currently holds an unexpired
    /// `sessionid` cookie scoped to this adapter's base URL.
    pub fn has_session_cookie(&self) -> bool {
        self.transport
            .cookie_jar()
            .with_cookie_store(|store| {
                store.iter_unexpired().any(|c| {
                    c.domain.matches(&self.base_url)
                        && c.name().eq_ignore_ascii_case("sessionid")
                        && !c.value().trim().is_empty()
                })
            })
            .unwrap_or(false)
    }

    /// Reads the current `csrftoken` cookie value scoped to `self.base_url`, if present.
    pub fn csrf_cookie_value(&self) -> Option<String> {
        self.transport
            .cookie_jar()
            .with_cookie_store(|store| {
                store
                    .iter_unexpired()
                    .filter(|c| c.domain.matches(&self.base_url))
                    .find(|c| c.name().eq_ignore_ascii_case("csrftoken"))
                    .map(|c| c.value().trim().to_owned())
                    .filter(|v| !v.is_empty())
            })
            .ok()
            .flatten()
    }

    /// Starts a WeChat / Yuketang app QR code login session via
    /// `GET /api/v3/user/login/app-web-pre-info`.
    ///
    /// Render the returned `qr_content` URL as a QR code and pass `token` to
    /// [`Self::poll_qr_login`].
    pub async fn start_qr_login(&self) -> Result<YuketangQrLoginSession, YuketangAdapterError> {
        let url = self.endpoint_url(YUKETANG_QR_PRE_INFO_PATH, &[])?;
        let referer = self.login_referer_header()?;
        let req = self
            .transport
            .client()
            .get(url)
            .header(ACCEPT, "application/json, text/plain, */*")
            .header(YUKETANG_XTBZ_HEADER, YUKETANG_XTBZ_VALUE)
            .header(REFERER, referer);
        let response = self
            .transport
            .send(req)
            .await
            .map_err(|err| YuketangAdapterError::Transport(TransportError::Request(err)))?;
        let status = response.status();
        let final_url = response.url().clone();
        if !same_origin(&self.base_url, &final_url) {
            return Err(YuketangAdapterError::UnexpectedOrigin);
        }
        let body = read_text(response)
            .await
            .map_err(|err| YuketangAdapterError::Transport(TransportError::Decode(err)))?;
        if body.len() > MAX_BODY_BYTES || looks_like_html(&body) {
            return Err(YuketangAdapterError::UnexpectedResponse);
        }
        if status != StatusCode::OK {
            return Err(YuketangAdapterError::HttpStatus { status });
        }
        parse_qr_pre_info(&body)
    }

    /// Long-polls `POST /api/v3/user/login/app-web-login` with the JWT `token`
    /// returned by [`Self::start_qr_login`].
    ///
    /// If `timeout` elapses before the user scans and confirms, returns
    /// `Ok(YuketangQrLoginPollResult::Pending)` so UI callers can retry cleanly.
    /// When confirmation succeeds and upstream returns `UserID` + `Auth`, this
    /// method automatically calls [`Self::complete_web_login`] (`POST /pc/web_login`)
    /// so the `sessionid` cookie is stored in the shared cookie jar.
    pub async fn poll_qr_login(
        &self,
        token: &str,
        timeout: Duration,
    ) -> Result<YuketangQrLoginPollResult, YuketangAdapterError> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(YuketangAdapterError::Parse(String::from(
                "QR login token must not be empty",
            )));
        }
        let url = self.endpoint_url(YUKETANG_QR_LOGIN_CONFIRM_PATH, &[])?;
        let referer = self.login_referer_header()?;
        let payload = serde_json::to_string(&json!({ "token": trimmed }))
            .map_err(|err| YuketangAdapterError::Parse(err.to_string()))?;

        let req = self
            .transport
            .client()
            .post(url)
            .timeout(timeout)
            .header(ACCEPT, "application/json, text/plain, */*")
            .header(CONTENT_TYPE, "application/json")
            .header(YUKETANG_XTBZ_HEADER, YUKETANG_XTBZ_VALUE)
            .header(REFERER, referer)
            .body(payload);

        let response = match self.transport.send(req).await {
            Ok(resp) => resp,
            Err(err) if err.is_timeout() => return Ok(YuketangQrLoginPollResult::Pending),
            Err(err) => return Err(YuketangAdapterError::Transport(TransportError::Request(err))),
        };

        let status = response.status();
        let final_url = response.url().clone();
        if !same_origin(&self.base_url, &final_url) {
            return Err(YuketangAdapterError::UnexpectedOrigin);
        }
        let body = read_text(response)
            .await
            .map_err(|err| YuketangAdapterError::Transport(TransportError::Decode(err)))?;
        if body.len() > MAX_BODY_BYTES || looks_like_html(&body) {
            return Err(YuketangAdapterError::UnexpectedResponse);
        }
        if status != StatusCode::OK && status != StatusCode::BAD_REQUEST {
            return Err(YuketangAdapterError::HttpStatus { status });
        }

        let parsed = parse_qr_login_confirm(&body)?;
        match parsed {
            YuketangQrLoginPollResult::Authenticated {
                user_id,
                auth,
                ..
            } => {
                if let (Some(uid), Some(auth_token)) = (user_id, auth.as_deref()) {
                    self.complete_web_login(uid, auth_token).await?;
                }
                Ok(YuketangQrLoginPollResult::Authenticated {
                    user_id,
                    auth,
                    has_session_cookie: self.has_session_cookie(),
                })
            }
            other => Ok(other),
        }
    }

    /// Exchanges `UserID` + `Auth` from QR login confirmation for a persistent
    /// `sessionid` cookie via `POST /pc/web_login`.
    ///
    /// Returns `true` when the shared cookie jar holds an unexpired `sessionid`
    /// cookie after the exchange.
    pub async fn complete_web_login(
        &self,
        user_id: u64,
        auth: &str,
    ) -> Result<bool, YuketangAdapterError> {
        let auth_trimmed = auth.trim();
        if auth_trimmed.is_empty() {
            return Err(YuketangAdapterError::Parse(String::from(
                "Yuketang web_login auth token must not be empty",
            )));
        }
        let url = self.endpoint_url(YUKETANG_PC_WEB_LOGIN_PATH, &[])?;
        let referer = self.login_referer_header()?;
        let payload = serde_json::to_string(&json!({
            "UserID": user_id,
            "Auth": auth_trimmed,
        }))
        .map_err(|err| YuketangAdapterError::Parse(err.to_string()))?;

        let req = self
            .transport
            .client()
            .post(url)
            .header(ACCEPT, "application/json, text/plain, */*")
            .header(CONTENT_TYPE, "application/json")
            .header(YUKETANG_XTBZ_HEADER, YUKETANG_XTBZ_VALUE)
            .header(REFERER, referer)
            .body(payload);
        let response = self
            .transport
            .send(req)
            .await
            .map_err(|err| YuketangAdapterError::Transport(TransportError::Request(err)))?;
        let status = response.status();
        let final_url = response.url().clone();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(YuketangAdapterError::SessionExpired);
        }
        if !same_origin(&self.base_url, &final_url) {
            return Err(YuketangAdapterError::UnexpectedOrigin);
        }
        let body = read_text(response)
            .await
            .map_err(|err| YuketangAdapterError::Transport(TransportError::Decode(err)))?;
        if body.len() > MAX_BODY_BYTES {
            return Err(YuketangAdapterError::UnexpectedResponse);
        }
        if !parse_pc_web_login_response(&body)? {
            return Err(YuketangAdapterError::SessionExpired);
        }
        Ok(self.has_session_cookie())
    }

    /// Checks whether the current Yuketang session is authenticated.
    ///
    /// Returns immediately with `authenticated: false` if no `sessionid` cookie is
    /// present; otherwise verifies the cookie live against `GET /v2/api/web/userinfo`
    /// (falling back to `GET /api/v3/user/basic-info`).
    pub async fn check_login_status(&self) -> Result<YuketangLoginStatus, YuketangAdapterError> {
        if !self.has_session_cookie() {
            return Ok(YuketangLoginStatus {
                authenticated: false,
                has_session_cookie: false,
                user: None,
            });
        }
        match self.user_info().await {
            Ok(user) => Ok(YuketangLoginStatus {
                authenticated: true,
                has_session_cookie: true,
                user: Some(user),
            }),
            Err(YuketangAdapterError::SessionExpired) => Ok(YuketangLoginStatus {
                authenticated: false,
                has_session_cookie: self.has_session_cookie(),
                user: None,
            }),
            Err(_) => match self.basic_user_info().await {
                Ok(user) => Ok(YuketangLoginStatus {
                    authenticated: true,
                    has_session_cookie: true,
                    user: Some(user),
                }),
                Err(YuketangAdapterError::SessionExpired) => Ok(YuketangLoginStatus {
                    authenticated: false,
                    has_session_cookie: self.has_session_cookie(),
                    user: None,
                }),
                Err(err) => Err(err),
            },
        }
    }

    fn login_referer_header(&self) -> Result<HeaderValue, YuketangAdapterError> {
        let referer = self
            .base_url
            .join(YUKETANG_WEB_LOGIN_PATH)
            .map_err(|err| YuketangAdapterError::InvalidBaseUrl(err.to_string()))?;
        HeaderValue::from_str(referer.as_str())
            .map_err(|err| YuketangAdapterError::InvalidBaseUrl(err.to_string()))
    }

    /// Verifies the current session and fetches user info via `GET /v2/api/web/userinfo`.
    pub async fn user_info(&self) -> Result<YuketangUserInfo, YuketangAdapterError> {
        let url = self.endpoint_url(YUKETANG_USERINFO_PATH, &[])?;
        let body = self.get_json_body(url).await?;
        parse_user_info(&body)
    }

    /// Verifies the current session and fetches basic user info via `GET /api/v3/user/basic-info`.
    pub async fn basic_user_info(&self) -> Result<YuketangUserInfo, YuketangAdapterError> {
        let url = self.endpoint_url(YUKETANG_BASIC_INFO_PATH, &[])?;
        let body = self.get_json_body(url).await?;
        parse_basic_user_info(&body)
    }

    /// Lists student-enrolled classrooms via `GET /v2/api/web/courses/list?identity=2`.
    pub async fn list_courses(&self) -> Result<Vec<YuketangCourse>, YuketangAdapterError> {
        let identity = YUKETANG_STUDENT_IDENTITY.to_string();
        let url = self.endpoint_url(YUKETANG_COURSES_LIST_PATH, &[("identity", &identity)])?;
        let body = self.get_json_body(url).await?;
        parse_courses_list(&body)
    }

    /// Lists classroom learning logs via
    /// `GET /v2/api/web/logs/learn/{classroom_id}?actype=-1&page={page}&offset={offset}&sort=-1`.
    ///
    /// Note that Yuketang's `page` parameter is **0-indexed** (`page=0` is the first page).
    /// When `page == 0` and `logs/learn` returns an empty list, this method falls back to
    /// MOOC/SPOC chapter content via `GET /v2/api/web/classrooms/{classroom_id}?role=5` and
    /// `GET /mooc-api/v1/lms/learn/course/chapter`.
    pub async fn list_activities(
        &self,
        classroom_id: u64,
        page: u32,
        offset: u32,
    ) -> Result<YuketangActivityPage, YuketangAdapterError> {
        let path = format!("{YUKETANG_LEARN_LOGS_PREFIX}/{classroom_id}");
        let page_str = page.to_string();
        let offset_str = offset.to_string();
        let url = self.endpoint_url(
            &path,
            &[
                ("actype", "-1"),
                ("page", &page_str),
                ("offset", &offset_str),
                ("sort", "-1"),
            ],
        )?;
        let body = self.get_json_body(url).await?;
        let parsed = parse_learning_logs(&body, classroom_id, page, offset)?;
        if page == 0 && parsed.activities.is_empty() {
            match self.fetch_mooc_chapter_activities(classroom_id).await {
                Ok(chapters) if !chapters.is_empty() => {
                    let total = chapters.len() as u64;
                    return Ok(YuketangActivityPage {
                        classroom_id,
                        page,
                        offset,
                        total,
                        has_more: false,
                        activities: chapters,
                    });
                }
                Err(YuketangAdapterError::SessionExpired) => {
                    return Err(YuketangAdapterError::SessionExpired);
                }
                _ => {}
            }
        }
        Ok(parsed)
    }

    /// Best-effort fallback for MOOC/SPOC courses whose content lives under
    /// `/mooc-api/v1/lms/learn/course/chapter` rather than `/v2/api/web/logs/learn`.
    async fn fetch_mooc_chapter_activities(
        &self,
        classroom_id: u64,
    ) -> Result<Vec<YuketangActivity>, YuketangAdapterError> {
        let cls_path = format!("{YUKETANG_CLASSROOMS_PREFIX}/{classroom_id}");
        let cls_url = self.endpoint_url(&cls_path, &[("role", "5")])?;
        let cls_body = self.get_json_body(cls_url).await?;
        let cls_data = unwrap_v2_data(&cls_body)?;
        let Some(course_sign) = json_str(&cls_data, &["course_sign", "sign"]) else {
            return Ok(Vec::new());
        };
        let uv_id = json_u64(&cls_data, &["uv_id", "university_id"]).unwrap_or(0);
        let cid_str = classroom_id.to_string();
        let uv_str = uv_id.to_string();
        let mut query: Vec<(&str, &str)> = vec![
            ("cid", &cid_str),
            ("sign", &course_sign),
            ("term", "latest"),
            ("classroom_id", &cid_str),
        ];
        if uv_id > 0 {
            query.push(("uv_id", &uv_str));
        }
        let chapter_url = self.endpoint_url(YUKETANG_MOOC_CHAPTER_PATH, &query)?;
        let mut headers: Vec<(&str, &str)> = vec![("classroom-id", &cid_str)];
        if uv_id > 0 {
            headers.push(("uv-id", &uv_str));
        }
        let chapter_body = self.get_json_body_with_headers(chapter_url, &headers).await?;
        parse_mooc_chapters(&chapter_body, classroom_id)
    }

    /// Fetches card / slide deck details via
    /// `GET /v2/api/web/cards/detlist/{card_id}?classroom_id={classroom_id}`.
    pub async fn card_detail(
        &self,
        classroom_id: u64,
        card_id: u64,
    ) -> Result<YuketangCardDetail, YuketangAdapterError> {
        let path = format!("{YUKETANG_CARDS_DETLIST_PREFIX}/{card_id}");
        let cid = classroom_id.to_string();
        let url = self.endpoint_url(&path, &[("classroom_id", &cid)])?;
        let body = self.get_json_body(url).await?;
        parse_card_detail(&body, classroom_id, card_id)
    }

    /// Fetches presentation slides via
    /// `GET /api/v3/classroom/presentation/fetch?presentation_id={presentation_id}`.
    pub async fn presentation_detail(
        &self,
        presentation_id: u64,
    ) -> Result<YuketangPresentationDetail, YuketangAdapterError> {
        let pid = presentation_id.to_string();
        let url = self.endpoint_url(
            YUKETANG_PRESENTATION_FETCH_PATH,
            &[("presentation_id", &pid)],
        )?;
        let body = self.get_json_body(url).await?;
        parse_presentation_detail(&body, presentation_id)
    }

    /// Fetches audience presentation details via
    /// `GET /v2/api/web/lessonaudience/presentation/{presentation_id}`.
    pub async fn lesson_presentation_detail(
        &self,
        presentation_id: u64,
    ) -> Result<YuketangPresentationDetail, YuketangAdapterError> {
        let path = format!("{YUKETANG_LESSON_PRESENTATION_PREFIX}/{presentation_id}");
        let url = self.endpoint_url(&path, &[])?;
        let body = self.get_json_body(url).await?;
        parse_v2_presentation_detail(&body, presentation_id)
    }

    /// Fetches recorded lesson replay metadata via
    /// `GET /api/v3/classroom/lesson/replay/info?lesson_id={lesson_id}`.
    pub async fn replay_info(
        &self,
        lesson_id: u64,
    ) -> Result<YuketangReplayInfo, YuketangAdapterError> {
        let lid = lesson_id.to_string();
        let url = self.endpoint_url(YUKETANG_REPLAY_INFO_PATH, &[("lesson_id", &lid)])?;
        let body = self.get_json_body(url).await?;
        parse_replay_info(&body, lesson_id)
    }

    fn endpoint_url(&self, path: &str, query: &[(&str, &str)]) -> Result<Url, YuketangAdapterError> {
        let mut url = self
            .base_url
            .join(path)
            .map_err(|err| YuketangAdapterError::InvalidBaseUrl(err.to_string()))?;
        if !query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in query {
                pairs.append_pair(k, v);
            }
        }
        Ok(url)
    }

    async fn get_json_body(&self, url: Url) -> Result<String, YuketangAdapterError> {
        self.get_json_body_with_headers(url, &[]).await
    }

    async fn get_json_body_with_headers(
        &self,
        url: Url,
        extra_headers: &[(&str, &str)],
    ) -> Result<String, YuketangAdapterError> {
        let referer = self
            .base_url
            .join(YUKETANG_WEB_INDEX_PATH)
            .map_err(|err| YuketangAdapterError::InvalidBaseUrl(err.to_string()))?;
        let referer_header = HeaderValue::from_str(referer.as_str())
            .map_err(|err| YuketangAdapterError::InvalidBaseUrl(err.to_string()))?;

        let mut req = self
            .transport
            .client()
            .get(url)
            .header(ACCEPT, "application/json, text/plain, */*")
            .header(YUKETANG_XTBZ_HEADER, YUKETANG_XTBZ_VALUE)
            .header(REFERER, referer_header);
        for (name, value) in extra_headers {
            if let Ok(val) = HeaderValue::from_str(value) {
                req = req.header(*name, val);
            }
        }
        if let Some(csrf) = self.csrf_cookie_value() {
            if let Ok(val) = HeaderValue::from_str(&csrf) {
                req = req.header("X-CSRFToken", val);
            }
        }
        let response = self
            .transport
            .send(req)
            .await
            .map_err(|err| YuketangAdapterError::Transport(TransportError::Request(err)))?;

        let status = response.status();
        let final_url = response.url().clone();

        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| final_url.join(v).ok());

        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_login_url(&final_url)
            || location.as_ref().is_some_and(looks_like_login_url)
        {
            return Err(YuketangAdapterError::SessionExpired);
        }

        if !same_origin(&self.base_url, &final_url) {
            return Err(YuketangAdapterError::UnexpectedOrigin);
        }

        let body = read_text(response)
            .await
            .map_err(|err| YuketangAdapterError::Transport(TransportError::Decode(err)))?;

        if body.len() > MAX_BODY_BYTES {
            return Err(YuketangAdapterError::UnexpectedResponse);
        }
        if looks_like_html(&body) {
            return Err(YuketangAdapterError::SessionExpired);
        }
        if status != StatusCode::OK {
            return Err(YuketangAdapterError::HttpStatus { status });
        }

        Ok(body)
    }
}

/// Parses `GET /api/v3/user/login/app-web-pre-info` into a [`YuketangQrLoginSession`].
pub fn parse_qr_pre_info(body: &str) -> Result<YuketangQrLoginSession, YuketangAdapterError> {
    let data = unwrap_v3_data(body)?;
    let qr_content = json_str(&data, &["qrContent", "qr_content"]).ok_or_else(|| {
        YuketangAdapterError::Parse(String::from("app-web-pre-info missing qrContent"))
    })?;
    let token = json_str(&data, &["token"]).ok_or_else(|| {
        YuketangAdapterError::Parse(String::from("app-web-pre-info missing token"))
    })?;
    let qr_image = json_str(&data, &["qrImage", "qr_image"]);
    let expires_at = decode_jwt_exp(&token);
    Ok(YuketangQrLoginSession {
        qr_content,
        qr_image,
        token,
        expires_at,
    })
}

/// Parses `POST /api/v3/user/login/app-web-login` JSON into a [`YuketangQrLoginPollResult`].
pub fn parse_qr_login_confirm(body: &str) -> Result<YuketangQrLoginPollResult, YuketangAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| YuketangAdapterError::Parse(err.to_string()))?;
    let code = root.get("code").and_then(Value::as_i64).unwrap_or(-1);
    let msg = json_str(&root, &["msg", "message"]).unwrap_or_default();

    if code == 50_201 {
        let token = root
            .get("data")
            .and_then(|d| json_str(d, &["challengeToken", "challenge_token"]))
            .ok_or_else(|| {
                YuketangAdapterError::Parse(String::from(
                    "app-web-login 50201 response missing challengeToken",
                ))
            })?;
        return Ok(YuketangQrLoginPollResult::TotpRequired {
            flow: String::from("verify"),
            token,
        });
    }
    if code == 50_202 {
        let token = root
            .get("data")
            .and_then(|d| json_str(d, &["bindToken", "bind_token"]))
            .ok_or_else(|| {
                YuketangAdapterError::Parse(String::from(
                    "app-web-login 50202 response missing bindToken",
                ))
            })?;
        return Ok(YuketangQrLoginPollResult::TotpRequired {
            flow: String::from("bind"),
            token,
        });
    }
    if code == 0 {
        let data = root.get("data").unwrap_or(&Value::Null);
        let user_id = json_u64(data, &["UserID", "user_id", "userId"]);
        let auth = json_str(data, &["Auth", "auth"]);
        return Ok(YuketangQrLoginPollResult::Authenticated {
            user_id,
            auth,
            has_session_cookie: false,
        });
    }

    let message = if msg.is_empty() {
        format!("QR login expired or failed (code {code})")
    } else {
        msg
    };
    Ok(YuketangQrLoginPollResult::Expired { message })
}

/// Parses `POST /pc/web_login` response body.
///
/// Upstream returns `{"success": true, ...}` on valid `UserID`+`Auth`, or an HTML
/// `data-status_code="401"` page / `{"success": false}` on invalid credentials.
pub fn parse_pc_web_login_response(body: &str) -> Result<bool, YuketangAdapterError> {
    if looks_like_html(body) {
        return Err(YuketangAdapterError::SessionExpired);
    }
    let root: Value =
        serde_json::from_str(body).map_err(|err| YuketangAdapterError::Parse(err.to_string()))?;
    if let Some(success) = root.get("success").and_then(Value::as_bool) {
        return Ok(success);
    }
    if let Some(code) = root.get("code").and_then(Value::as_i64) {
        return Ok(code == 0);
    }
    if let Some(errcode) = root.get("errcode").and_then(Value::as_i64) {
        return Ok(errcode == 0);
    }
    Err(YuketangAdapterError::Parse(String::from(
        "pc/web_login response missing success/code field",
    )))
}

fn decode_jwt_exp(token: &str) -> Option<DateTime<Utc>> {
    let payload_b64 = token.split('.').nth(1)?;
    let decoded = URL_SAFE_NO_PAD.decode(payload_b64.as_bytes()).ok()?;
    let claims: Value = serde_json::from_slice(&decoded).ok()?;
    claims.get("exp").and_then(parse_yuketang_timestamp)
}

/// Parses a `GET /v2/api/web/userinfo` JSON body.
pub fn parse_user_info(body: &str) -> Result<YuketangUserInfo, YuketangAdapterError> {
    let data = unwrap_v2_data(body)?;
    let record = match data {
        Value::Array(items) => items
            .into_iter()
            .next()
            .ok_or_else(|| YuketangAdapterError::Parse(String::from("empty userinfo list")))?,
        Value::Object(_) => data,
        _ => {
            return Err(YuketangAdapterError::Parse(String::from(
                "unexpected userinfo data shape",
            )));
        }
    };
    parse_user_record(&record)
}

/// Parses a `GET /api/v3/user/basic-info` JSON body.
pub fn parse_basic_user_info(body: &str) -> Result<YuketangUserInfo, YuketangAdapterError> {
    let data = unwrap_v3_data(body)?;
    parse_user_record(&data)
}

/// Parses a `GET /v2/api/web/courses/list?identity=2` JSON body.
pub fn parse_courses_list(body: &str) -> Result<Vec<YuketangCourse>, YuketangAdapterError> {
    let data = unwrap_v2_data(body)?;
    let list = data
        .get("list")
        .and_then(Value::as_array)
        .or_else(|| data.as_array())
        .ok_or_else(|| YuketangAdapterError::Parse(String::from("missing courses list array")))?;

    let mut courses = Vec::with_capacity(list.len());
    for item in list {
        let classroom_id = json_u64(item, &["classroom_id", "id"]).ok_or_else(|| {
            YuketangAdapterError::Parse(String::from("course entry missing classroom_id"))
        })?;
        let course_obj = item.get("course");
        let course_id = json_u64(item, &["course_id"])
            .or_else(|| course_obj.and_then(|c| json_u64(c, &["id", "course_id"])))
            .unwrap_or(classroom_id);
        let classroom_name = json_str(item, &["name", "classroom_name"])
            .or_else(|| course_obj.and_then(|c| json_str(c, &["name"])))
            .ok_or_else(|| {
                YuketangAdapterError::Parse(String::from("course entry missing name"))
            })?;
        let course_name = course_obj
            .and_then(|c| json_str(c, &["name"]))
            .or_else(|| json_str(item, &["course_name"]))
            .unwrap_or_else(|| classroom_name.clone());
        let teacher_name = item
            .get("teacher")
            .and_then(|t| json_str(t, &["name"]))
            .or_else(|| json_str(item, &["teacher_name"]));
        let term = json_str(item, &["term", "term_name"]).or_else(|| {
            item.get("term")
                .and_then(Value::as_u64)
                .filter(|&v| v > 0)
                .map(|v| v.to_string())
        });
        let cover_url = json_str(item, &["cover", "cover_url"])
            .or_else(|| course_obj.and_then(|c| json_str(c, &["cover"])));
        let university_id = json_u64(item, &["uv_id", "university_id"])
            .or_else(|| course_obj.and_then(|c| json_u64(c, &["university_id", "uv_id"])));

        courses.push(YuketangCourse {
            classroom_id,
            course_id,
            classroom_name,
            course_name,
            teacher_name,
            term,
            cover_url,
            university_id,
        });
    }
    Ok(courses)
}

/// Parses a `GET /v2/api/web/logs/learn/{classroom_id}` JSON body.
pub fn parse_learning_logs(
    body: &str,
    classroom_id: u64,
    page: u32,
    offset: u32,
) -> Result<YuketangActivityPage, YuketangAdapterError> {
    let data = unwrap_v2_data(body)?;
    let raw_total = json_u64(&data, &["total", "count"]);
    let items = data
        .get("activities")
        .and_then(Value::as_array)
        .or_else(|| data.get("list").and_then(Value::as_array))
        .ok_or_else(|| {
            YuketangAdapterError::Parse(String::from("learning logs missing activities array"))
        })?;

    let mut activities = Vec::with_capacity(items.len());
    for item in items {
        let id = json_u64(item, &["id", "courseware_id", "activity_id"]).ok_or_else(|| {
            YuketangAdapterError::Parse(String::from("activity entry missing id"))
        })?;
        let raw_type = item
            .get("type")
            .and_then(Value::as_i64)
            .or_else(|| item.get("actype").and_then(Value::as_i64))
            .unwrap_or(-1);
        let type_label = json_str(item, &["type_name", "category"]);
        let kind = YuketangActivityKind::from_raw(raw_type, type_label.as_deref());
        let title = json_str(item, &["title", "name"]).unwrap_or_default();
        let courseware_id = item.get("courseware_id").and_then(value_to_string);
        let created_at = item
            .get("create_time")
            .or_else(|| item.get("created_at"))
            .and_then(parse_yuketang_timestamp);
        let content_obj = item.get("content").filter(|v| v.is_object());
        let deadline = item
            .get("deadline")
            .or_else(|| item.get("end_time"))
            .or_else(|| item.get("end"))
            .or_else(|| {
                content_obj.and_then(|c| {
                    c.get("score_d")
                        .or_else(|| c.get("deadline"))
                        .or_else(|| c.get("end_time"))
                })
            })
            .and_then(parse_yuketang_timestamp);
        let status = json_str(item, &["status", "completion_status"])
            .or_else(|| derive_activity_status(item, raw_type, content_obj));
        let problem_count = item
            .get("problem_count")
            .or_else(|| item.get("count"))
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());

        activities.push(YuketangActivity {
            id,
            classroom_id,
            courseware_id,
            kind,
            raw_type,
            title,
            created_at,
            deadline,
            status,
            problem_count,
        });
    }

    let fetched = u64::from(page).saturating_mul(u64::from(offset)) + activities.len() as u64;
    let has_more = data
        .get("has_more")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| raw_total.is_some_and(|t| t > fetched));
    let total = raw_total.unwrap_or_else(|| if !has_more { fetched } else { 0 });

    Ok(YuketangActivityPage {
        classroom_id,
        page,
        offset,
        total,
        has_more,
        activities,
    })
}

fn derive_activity_status(
    item: &Value,
    raw_type: i64,
    content_obj: Option<&Value>,
) -> Option<String> {
    if item.get("is_finished").and_then(Value::as_bool) == Some(false) {
        return Some(String::from("进行中"));
    }
    if let Some(attended) = item.get("attend_status").and_then(Value::as_bool) {
        return Some(String::from(if attended { "已签到" } else { "缺勤" }));
    }
    if let Some(has_read) = item.get("hasRead").and_then(Value::as_bool) {
        return Some(String::from(if has_read { "已读" } else { "未读" }));
    }
    if let Some(done) = item
        .get("view")
        .and_then(|v| v.get("done"))
        .and_then(Value::as_bool)
    {
        return Some(String::from(if done { "已完成" } else { "未完成" }));
    }
    if raw_type == 15 {
        if let Some(content) = content_obj {
            let chapters = content.get("c_n").and_then(Value::as_u64).unwrap_or(0);
            let sections = content.get("s_n").and_then(Value::as_u64).unwrap_or(0);
            let units = content.get("l_n").and_then(Value::as_u64).unwrap_or(0);
            let mut parts = Vec::new();
            if chapters > 0 {
                parts.push(format!("{chapters}章"));
            }
            if sections > 0 {
                parts.push(format!("{sections}小节"));
            }
            if units > 0 {
                parts.push(format!("{units}个学习单元"));
            }
            if !parts.is_empty() {
                return Some(format!("包含{}", parts.join(" · ")));
            }
        }
    }
    None
}

/// Parses a `GET /mooc-api/v1/lms/learn/course/chapter` JSON body into flattened
/// [`YuketangActivity`] items for MOOC/SPOC courses whose `logs/learn` feed is empty.
pub fn parse_mooc_chapters(
    body: &str,
    classroom_id: u64,
) -> Result<Vec<YuketangActivity>, YuketangAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| YuketangAdapterError::Parse(err.to_string()))?;
    if root.get("success").and_then(Value::as_bool) == Some(false) {
        let message = json_str(&root, &["msg", "message"]).unwrap_or_default();
        return Err(YuketangAdapterError::ApiError { code: -1, message });
    }
    let Some(chapters) = root
        .get("data")
        .and_then(|d| d.get("course_chapter"))
        .and_then(Value::as_array)
    else {
        return Ok(Vec::new());
    };

    let mut activities = Vec::new();
    for chapter in chapters {
        let chapter_name = json_str(chapter, &["name", "title"]).unwrap_or_default();
        let Some(entries) = chapter.get("section_leaf_list").and_then(Value::as_array) else {
            continue;
        };
        for entry in entries {
            if let Some(leaves) = entry.get("leaf_list").and_then(Value::as_array) {
                let section_name = json_str(entry, &["name", "title"]).unwrap_or_default();
                for leaf in leaves {
                    if let Some(act) =
                        parse_mooc_leaf(leaf, classroom_id, &chapter_name, Some(&section_name))
                    {
                        activities.push(act);
                    }
                }
            } else if let Some(act) = parse_mooc_leaf(entry, classroom_id, &chapter_name, None) {
                activities.push(act);
            }
        }
    }
    Ok(activities)
}

fn parse_mooc_leaf(
    leaf: &Value,
    classroom_id: u64,
    chapter_name: &str,
    section_name: Option<&str>,
) -> Option<YuketangActivity> {
    let id = json_u64(leaf, &["id", "leafinfo_id"])?;
    let leaf_type = leaf.get("leaf_type").and_then(Value::as_i64).unwrap_or(-1);
    let kind = match leaf_type {
        0 | 8 => YuketangActivityKind::Replay,
        3 => YuketangActivityKind::Presentation,
        6 => YuketangActivityKind::Homework,
        7 => YuketangActivityKind::Quiz,
        _ => YuketangActivityKind::Other,
    };
    let raw_name = json_str(leaf, &["name", "title"]).unwrap_or_default();
    let is_generic_video = raw_name.is_empty() || raw_name.eq_ignore_ascii_case("video");
    let title = if is_generic_video {
        let ctx = section_name
            .filter(|s| !s.is_empty())
            .unwrap_or(chapter_name);
        if ctx.is_empty() {
            String::from("教学视频")
        } else {
            format!("{ctx} · 视频")
        }
    } else if let Some(sec) = section_name.filter(|s| !s.is_empty() && !raw_name.contains(*s)) {
        format!("{sec} · {raw_name}")
    } else {
        raw_name
    };

    let courseware_id = leaf
        .get("leafinfo_id")
        .or_else(|| leaf.get("id"))
        .and_then(value_to_string);
    let created_at = leaf
        .get("start_time")
        .or_else(|| leaf.get("create_time"))
        .and_then(parse_yuketang_timestamp);
    let deadline = leaf
        .get("score_deadline")
        .or_else(|| leaf.get("end_time"))
        .and_then(parse_yuketang_timestamp);
    let status = if leaf.get("is_locked").and_then(Value::as_bool) == Some(true) {
        Some(String::from("未开放"))
    } else if !chapter_name.is_empty() && chapter_name != "未分类教学活动" {
        Some(chapter_name.to_owned())
    } else {
        None
    };

    Some(YuketangActivity {
        id,
        classroom_id,
        courseware_id,
        kind,
        raw_type: leaf_type,
        title,
        created_at,
        deadline,
        status,
        problem_count: None,
    })
}

/// Parses a `GET /v2/api/web/cards/detlist/{card_id}` JSON body.
pub fn parse_card_detail(
    body: &str,
    classroom_id: u64,
    card_id: u64,
) -> Result<YuketangCardDetail, YuketangAdapterError> {
    let data = unwrap_v2_data(body)?;
    let title = json_str(&data, &["title", "name"]).unwrap_or_default();
    let slides = parse_slides_array(
        data.get("Slides")
            .or_else(|| data.get("slides"))
            .and_then(Value::as_array),
    );
    let slide_count = data
        .get("count")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(slides.len() as u32);

    Ok(YuketangCardDetail {
        card_id,
        classroom_id,
        title,
        slide_count,
        slides,
    })
}

/// Parses a `GET /api/v3/classroom/presentation/fetch` JSON body.
pub fn parse_presentation_detail(
    body: &str,
    presentation_id: u64,
) -> Result<YuketangPresentationDetail, YuketangAdapterError> {
    let data = unwrap_v3_data(body)?;
    Ok(extract_presentation_detail(&data, presentation_id))
}

/// Parses a `GET /v2/api/web/lessonaudience/presentation/{presentation_id}` JSON body.
pub fn parse_v2_presentation_detail(
    body: &str,
    presentation_id: u64,
) -> Result<YuketangPresentationDetail, YuketangAdapterError> {
    let data = unwrap_v2_data(body)?;
    Ok(extract_presentation_detail(&data, presentation_id))
}

/// Parses a `GET /api/v3/classroom/lesson/replay/info` JSON body.
pub fn parse_replay_info(
    body: &str,
    lesson_id: u64,
) -> Result<YuketangReplayInfo, YuketangAdapterError> {
    let data = unwrap_v3_data(body)?;
    let title = json_str(&data, &["title", "name"]).unwrap_or_default();
    let duration_seconds = json_u64(&data, &["duration", "duration_seconds"]);
    let video_url = json_str(&data, &["video_url", "play_url", "url"]);
    let created_at = data
        .get("create_time")
        .or_else(|| data.get("created_at"))
        .and_then(parse_yuketang_timestamp);

    Ok(YuketangReplayInfo {
        lesson_id,
        title,
        duration_seconds,
        video_url,
        created_at,
    })
}

fn unwrap_v2_data(body: &str) -> Result<Value, YuketangAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| YuketangAdapterError::Parse(err.to_string()))?;
    let errcode = root.get("errcode").and_then(Value::as_i64).unwrap_or(0);
    if errcode != 0 {
        let message = json_str(&root, &["errmsg", "msg"]).unwrap_or_default();
        let msg_lower = message.to_ascii_lowercase();
        if errcode == V2_ERRCODE_NO_SESSION
            || errcode == 401
            || (401_000..=401_999).contains(&errcode)
            || msg_lower.contains("sessionid")
            || msg_lower.contains("unauthenticated")
            || msg_lower.contains("not login")
            || message.contains("未登录")
            || message.contains("请登录")
        {
            return Err(YuketangAdapterError::SessionExpired);
        }
        return Err(YuketangAdapterError::ApiError {
            code: errcode,
            message,
        });
    }
    root.get("data")
        .cloned()
        .ok_or_else(|| YuketangAdapterError::Parse(String::from("v2 response missing data field")))
}

fn unwrap_v3_data(body: &str) -> Result<Value, YuketangAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| YuketangAdapterError::Parse(err.to_string()))?;
    let code = root.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        let message = json_str(&root, &["msg", "message"]).unwrap_or_default();
        let msg_lower = message.to_ascii_lowercase();
        if code == V3_CODE_UNAUTHENTICATED
            || code == 401
            || (401_000..=401_999).contains(&code)
            || message.eq_ignore_ascii_case("UNAUTHENTICATED")
            || msg_lower.contains("session")
            || message.contains("未登录")
            || message.contains("请登录")
        {
            return Err(YuketangAdapterError::SessionExpired);
        }
        return Err(YuketangAdapterError::ApiError { code, message });
    }
    root.get("data")
        .cloned()
        .ok_or_else(|| YuketangAdapterError::Parse(String::from("v3 response missing data field")))
}

fn parse_user_record(record: &Value) -> Result<YuketangUserInfo, YuketangAdapterError> {
    let user_id = json_u64(record, &["user_id", "id"])
        .ok_or_else(|| YuketangAdapterError::Parse(String::from("userinfo missing user_id")))?;
    let name = json_str(record, &["name", "nickname", "username"])
        .ok_or_else(|| YuketangAdapterError::Parse(String::from("userinfo missing name")))?;
    Ok(YuketangUserInfo {
        user_id,
        name,
        school_number: json_str(record, &["school_number", "student_number"]),
        school_name: json_str(record, &["school", "school_name", "university_name"]),
        avatar_url: json_str(record, &["avatar", "avatar_url"]),
        email: json_str(record, &["email"]),
    })
}

fn extract_presentation_detail(
    data: &Value,
    presentation_id: u64,
) -> YuketangPresentationDetail {
    let title = json_str(data, &["title", "name"]).unwrap_or_default();
    let slides = parse_slides_array(
        data.get("slides")
            .or_else(|| data.get("Slides"))
            .and_then(Value::as_array),
    );
    YuketangPresentationDetail {
        presentation_id,
        title,
        slides,
    }
}

fn parse_slides_array(items: Option<&Vec<Value>>) -> Vec<YuketangSlide> {
    let Some(items) = items else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(idx, slide)| {
            let index = slide
                .get("index")
                .or_else(|| slide.get("page"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or((idx + 1) as u32);
            let cover_url = json_str(slide, &["cover", "Cover", "cover_url", "image"]);
            let thumbnail_url = json_str(slide, &["thumbnail", "Thumbnail", "thumb_url"]);
            let has_problem = slide
                .get("problem")
                .map(|v| !v.is_null())
                .unwrap_or(false)
                || slide
                    .get("has_problem")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            YuketangSlide {
                index,
                cover_url,
                thumbnail_url,
                has_problem,
            }
        })
        .collect()
}

fn parse_yuketang_timestamp(value: &Value) -> Option<DateTime<Utc>> {
    if let Some(ts) = value.as_i64() {
        if ts <= 0 {
            return None;
        }
        // Distinguish millisecond timestamps (>= 1e12) from second timestamps.
        return if ts >= 1_000_000_000_000 {
            DateTime::from_timestamp_millis(ts)
        } else {
            DateTime::from_timestamp(ts, 0)
        };
    }
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Ok(ts) = trimmed.parse::<i64>() {
            return parse_yuketang_timestamp(&Value::from(ts));
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return Some(dt.with_timezone(&Utc));
        }
    }
    None
}

fn json_u64(obj: &Value, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(n) = val.as_u64() {
                return Some(n);
            }
            if let Some(s) = val.as_str().and_then(|s| s.trim().parse::<u64>().ok()) {
                return Some(s);
            }
        }
    }
    None
}

fn json_str(obj: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = obj.get(*key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn value_to_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn same_origin(expected: &Url, actual: &Url) -> bool {
    expected.scheme() == actual.scheme()
        && expected.host_str() == actual.host_str()
        && expected.port_or_known_default() == actual.port_or_known_default()
}

fn looks_like_login_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path == "/web"
        || path.starts_with("/web/")
        || path.contains("login")
        || path.contains("/pc/web_login")
}

fn looks_like_html(body: &str) -> bool {
    let trimmed = body.trim_start();
    trimmed.starts_with("<!DOCTYPE")
        || trimmed.starts_with("<!doctype")
        || trimmed.starts_with("<html")
        || trimmed.starts_with("<HTML")
}

/// Returns `true` when `url` targets `pro.yuketang.cn` or a `*.yuketang.cn` host.
pub fn is_yuketang_host(url: &Url) -> bool {
    url.host_str().is_some_and(|h| {
        let lower = h.to_ascii_lowercase();
        lower == "pro.yuketang.cn" || lower == "yuketang.cn" || lower.ends_with(".yuketang.cn")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_v2_userinfo_array_and_unauthenticated_error() {
        let ok_body = r#"{
            "errcode": 0,
            "data": [{
                "user_id": 123456,
                "name": "张三",
                "school_number": "2024010001",
                "school": "清华大学",
                "avatar": "https://pro.yuketang.cn/avatar.png",
                "email": "zhangsan@mails.tsinghua.edu.cn"
            }]
        }"#;
        let info = parse_user_info(ok_body).expect("userinfo should parse");
        assert_eq!(info.user_id, 123456);
        assert_eq!(info.name, "张三");
        assert_eq!(info.school_number.as_deref(), Some("2024010001"));
        assert_eq!(info.school_name.as_deref(), Some("清华大学"));

        let unauth = r#"{"errcode":401002,"errmsg":"Cookie has no sessionid"}"#;
        assert!(matches!(
            parse_user_info(unauth),
            Err(YuketangAdapterError::SessionExpired)
        ));
    }

    #[test]
    fn parse_v3_basic_info_and_unauthenticated() {
        let ok_body = r#"{
            "code": 0,
            "msg": "OK",
            "data": {
                "id": 998877,
                "name": "李四",
                "school_number": "2024010002"
            }
        }"#;
        let info = parse_basic_user_info(ok_body).expect("v3 basic info should parse");
        assert_eq!(info.user_id, 998877);
        assert_eq!(info.name, "李四");

        let unauth = r#"{"code":50000,"msg":"UNAUTHENTICATED","data":""}"#;
        assert!(matches!(
            parse_basic_user_info(unauth),
            Err(YuketangAdapterError::SessionExpired)
        ));
    }

    #[test]
    fn parse_student_courses_list() {
        let body = r#"{
            "errcode": 0,
            "data": {
                "list": [
                    {
                        "classroom_id": 19283746,
                        "name": "2026秋-数据结构(0)",
                        "term": "2026-2027-1",
                        "uv_id": 2785,
                        "course": {
                            "id": 554433,
                            "name": "数据结构",
                            "cover": "https://pro.yuketang.cn/cover.jpg"
                        },
                        "teacher": {
                            "name": "邓老师"
                        }
                    }
                ]
            }
        }"#;
        let courses = parse_courses_list(body).expect("courses should parse");
        assert_eq!(courses.len(), 1);
        let c = &courses[0];
        assert_eq!(c.classroom_id, 19283746);
        assert_eq!(c.course_id, 554433);
        assert_eq!(c.classroom_name, "2026秋-数据结构(0)");
        assert_eq!(c.course_name, "数据结构");
        assert_eq!(c.teacher_name.as_deref(), Some("邓老师"));
        assert_eq!(c.term.as_deref(), Some("2026-2027-1"));
        assert_eq!(c.university_id, Some(2785));
    }

    #[test]
    fn parse_learning_logs_maps_all_activity_kinds() {
        let body = r#"{
            "errcode": 0,
            "data": {
                "total": 6,
                "activities": [
                    {"id": 101, "type": 6, "title": "PA1 编程作业", "create_time": 1765500000000, "deadline": 1766000000000, "problem_count": 3},
                    {"id": 102, "type": 4, "title": "期中随堂测验", "create_time": 1765400000},
                    {"id": 103, "type": 2, "title": "第3讲 树与图", "courseware_id": "cw_88"},
                    {"id": 104, "type": 14, "title": "第3讲 课堂回放"},
                    {"id": 105, "type": 5, "title": "调课通知"},
                    {"id": 106, "type": 99, "title": "其他活动"}
                ]
            }
        }"#;
        let page = parse_learning_logs(body, 19283746, 0, 20).expect("logs should parse");
        assert_eq!(page.total, 6);
        assert!(!page.has_more);
        assert_eq!(page.activities.len(), 6);
        assert_eq!(page.activities[0].kind, YuketangActivityKind::Homework);
        assert_eq!(page.activities[0].problem_count, Some(3));
        assert!(page.activities[0].created_at.is_some());
        assert!(page.activities[0].deadline.is_some());
        assert_eq!(page.activities[1].kind, YuketangActivityKind::Quiz);
        assert!(page.activities[1].created_at.is_some());
        assert_eq!(page.activities[2].kind, YuketangActivityKind::Presentation);
        assert_eq!(page.activities[2].courseware_id.as_deref(), Some("cw_88"));
        assert_eq!(page.activities[3].kind, YuketangActivityKind::Replay);
        assert_eq!(page.activities[4].kind, YuketangActivityKind::Announcement);
        assert_eq!(page.activities[5].kind, YuketangActivityKind::Other);
    }

    #[test]
    fn parse_card_presentation_and_replay_details() {
        let card_body = r#"{
            "errcode": 0,
            "data": {
                "title": "第1讲 绪论",
                "count": 2,
                "Slides": [
                    {"index": 1, "Cover": "https://pro.yuketang.cn/s1.png", "Thumbnail": "https://pro.yuketang.cn/t1.png"},
                    {"index": 2, "Cover": "https://pro.yuketang.cn/s2.png", "problem": {"ProblemID": 10}}
                ]
            }
        }"#;
        let card = parse_card_detail(card_body, 10, 20).expect("card detail should parse");
        assert_eq!(card.slide_count, 2);
        assert_eq!(card.slides.len(), 2);
        assert!(!card.slides[0].has_problem);
        assert!(card.slides[1].has_problem);

        let pres_body = r#"{
            "code": 0,
            "msg": "OK",
            "data": {
                "title": "算法分析",
                "slides": [{"index": 1, "cover": "https://pro.yuketang.cn/p1.png"}]
            }
        }"#;
        let pres = parse_presentation_detail(pres_body, 30).expect("presentation should parse");
        assert_eq!(pres.presentation_id, 30);
        assert_eq!(pres.title, "算法分析");
        assert_eq!(pres.slides.len(), 1);

        let replay_body = r#"{
            "code": 0,
            "msg": "OK",
            "data": {
                "title": "第1讲 回放",
                "duration": 5400,
                "video_url": "https://pro.yuketang.cn/video.m3u8",
                "create_time": 1765500000
            }
        }"#;
        let replay = parse_replay_info(replay_body, 40).expect("replay should parse");
        assert_eq!(replay.lesson_id, 40);
        assert_eq!(replay.duration_seconds, Some(5400));
        assert_eq!(
            replay.video_url.as_deref(),
            Some("https://pro.yuketang.cn/video.m3u8")
        );
    }

    #[test]
    fn adapter_rejects_non_http_base_url() {
        let transport = CampusHttpTransport::new("thukit-test/0.1").expect("transport");
        let bad = Url::parse("ftp://pro.yuketang.cn").expect("url");
        assert!(matches!(
            YuketangAdapter::with_base_url(transport, bad),
            Err(YuketangAdapterError::InvalidBaseUrl(_))
        ));
    }

    #[test]
    fn detects_session_and_csrf_cookies_in_jar() {
        let transport = CampusHttpTransport::new("thukit-test/0.1").expect("transport");
        let adapter = YuketangAdapter::new(transport.clone()).expect("adapter");
        assert!(!adapter.has_session_cookie());
        assert_eq!(adapter.csrf_cookie_value(), None);

        let origin = Url::parse(YUKETANG_BASE_URL).expect("origin");
        transport
            .cookie_jar()
            .add_cookie_str("sessionid=abc123; Domain=pro.yuketang.cn; Path=/", &origin);
        transport
            .cookie_jar()
            .add_cookie_str("csrftoken=csrf999; Domain=pro.yuketang.cn; Path=/", &origin);
        assert!(adapter.has_session_cookie());
        assert_eq!(adapter.csrf_cookie_value().as_deref(), Some("csrf999"));
    }

    #[test]
    fn maps_extended_v2_and_v3_auth_errors_to_session_expired() {
        assert!(matches!(
            parse_user_info(r#"{"errcode":401,"errmsg":"未登录"}"#),
            Err(YuketangAdapterError::SessionExpired)
        ));
        assert!(matches!(
            parse_basic_user_info(r#"{"code":401002,"msg":"session expired","data":""}"#),
            Err(YuketangAdapterError::SessionExpired)
        ));
        assert!(is_yuketang_host(&Url::parse("https://pro.yuketang.cn/v2/web/index").unwrap()));
        assert!(!is_yuketang_host(&Url::parse("https://evil-yuketang.cn/").unwrap()));
    }

    #[test]
    fn parses_qr_pre_info_and_jwt_exp() {
        // JWT payload: {"id":"410f73d7","iat":1797609023,"exp":1797609323}
        let body = r#"{
            "code": 0,
            "msg": "",
            "data": {
                "qrContent": "https://pro.yuketang.cn/api/v3/user/login/app-web-qr?u=410f73d7&t=1797609023&s=B7411824&v=1",
                "qrImage": "",
                "token": "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.eyJpZCI6IjQxMGY3M2Q3IiwiaWF0IjoxNzk3NjA5MDIzLCJleHAiOjE3OTc2MDkzMjN9.sig"
            }
        }"#;
        let session = parse_qr_pre_info(body).expect("qr pre-info should parse");
        assert!(session.qr_content.contains("app-web-qr"));
        assert_eq!(session.qr_image, None);
        assert!(session.token.starts_with("eyJ"));
        assert_eq!(
            session.expires_at,
            DateTime::from_timestamp(1_797_609_323, 0)
        );
    }

    #[test]
    fn parses_qr_login_confirm_states() {
        let ok_upper = r#"{"code":0,"msg":"","data":{"UserID":123456,"Auth":"auth_tok_1"}}"#;
        assert_eq!(
            parse_qr_login_confirm(ok_upper).expect("ok_upper"),
            YuketangQrLoginPollResult::Authenticated {
                user_id: Some(123456),
                auth: Some("auth_tok_1".to_owned()),
                has_session_cookie: false,
            }
        );

        let ok_lower = r#"{"code":0,"msg":"","data":{"user_id":654321,"auth":"auth_tok_2"}}"#;
        assert_eq!(
            parse_qr_login_confirm(ok_lower).expect("ok_lower"),
            YuketangQrLoginPollResult::Authenticated {
                user_id: Some(654321),
                auth: Some("auth_tok_2".to_owned()),
                has_session_cookie: false,
            }
        );

        let totp_verify = r#"{"code":50201,"msg":"TOTP","data":{"challengeToken":"chal_abc"}}"#;
        assert_eq!(
            parse_qr_login_confirm(totp_verify).expect("totp_verify"),
            YuketangQrLoginPollResult::TotpRequired {
                flow: "verify".to_owned(),
                token: "chal_abc".to_owned(),
            }
        );

        let totp_bind = r#"{"code":50202,"msg":"TOTP_BIND","data":{"bindToken":"bind_xyz"}}"#;
        assert_eq!(
            parse_qr_login_confirm(totp_bind).expect("totp_bind"),
            YuketangQrLoginPollResult::TotpRequired {
                flow: "bind".to_owned(),
                token: "bind_xyz".to_owned(),
            }
        );

        let expired = r#"{"code":50400,"msg":"BAD_REQUEST","data":null}"#;
        assert!(matches!(
            parse_qr_login_confirm(expired).expect("expired"),
            YuketangQrLoginPollResult::Expired { .. }
        ));
    }

    #[test]
    fn parses_pc_web_login_json_and_html_401() {
        assert!(parse_pc_web_login_response(r#"{"success":true}"#).expect("true"));
        assert!(!parse_pc_web_login_response(r#"{"success":false}"#).expect("false"));
        assert!(matches!(
            parse_pc_web_login_response("<!DOCTYPE html><html><body data-status_code=\"401\"></body></html>"),
            Err(YuketangAdapterError::SessionExpired)
        ));
    }

    #[tokio::test]
    async fn check_login_status_without_cookie_is_unauthenticated() {
        let transport = CampusHttpTransport::new("thukit-test/0.1").expect("transport");
        let adapter = YuketangAdapter::new(transport).expect("adapter");
        let status = adapter.check_login_status().await.expect("status");
        assert!(!status.authenticated);
        assert!(!status.has_session_cookie);
        assert!(status.user.is_none());
    }

    #[test]
    fn parse_jijifenzi_live_learning_logs_fixture() {
        // Real captured payload from GET /v2/api/web/logs/learn/3210131?actype=-1&page=0&offset=20&sort=-1
        let body = r#"{
            "errcode": 0,
            "errmsg": "Success",
            "data": {
                "IS_SIMPLE": false,
                "prev_id": 9194202,
                "activities": [
                    {
                        "type": 14,
                        "id": 9209465,
                        "courseware_id": "1839656501130950528",
                        "title": "2026秋季学期积极分子学习班（下午场）",
                        "create_time": 1797140945000,
                        "attend_status": true,
                        "is_finished": true
                    },
                    {
                        "type": 14,
                        "id": 9209120,
                        "courseware_id": "1839489223059961728",
                        "title": "2026秋季学期积极分子学习班（上午场）",
                        "create_time": 1797121004000,
                        "attend_status": false,
                        "is_finished": true
                    },
                    {
                        "classroom_id": 3210131,
                        "title": "如何撰写《思想汇报》——严鸢飞 等",
                        "content": {
                            "p_l": 11,
                            "sku_id": 911277,
                            "node_no": 0,
                            "c_n": 1,
                            "score_d": 1798646399000,
                            "s_n": 4,
                            "l_n": 8,
                            "node_leaf_no": 0
                        },
                        "create_time": 1796313660000,
                        "courseware_id": "18930",
                        "type": 15,
                        "id": 9194202
                    }
                ],
                "has_more": false
            }
        }"#;
        let page = parse_learning_logs(body, 3210131, 0, 20).expect("jijifenzi logs should parse");
        assert_eq!(page.classroom_id, 3210131);
        assert_eq!(page.page, 0);
        assert_eq!(page.total, 3);
        assert!(!page.has_more);
        assert_eq!(page.activities.len(), 3);

        assert_eq!(page.activities[0].kind, YuketangActivityKind::Replay);
        assert_eq!(page.activities[0].status.as_deref(), Some("已签到"));

        assert_eq!(page.activities[1].kind, YuketangActivityKind::Replay);
        assert_eq!(page.activities[1].status.as_deref(), Some("缺勤"));

        assert_eq!(page.activities[2].kind, YuketangActivityKind::Homework);
        assert_eq!(page.activities[2].raw_type, 15);
        assert_eq!(
            page.activities[2].status.as_deref(),
            Some("包含1章 · 4小节 · 8个学习单元")
        );
        assert_eq!(
            page.activities[2].deadline,
            DateTime::from_timestamp_millis(1_798_646_399_000)
        );
    }

    #[test]
    fn parse_announcements_mooc_quizzes_and_courseware_status_fixture() {
        // Real captured items from 助教培训 (3208363) and 网络安全培训 (1498406)
        let body = r#"{
            "errcode": 0,
            "errmsg": "Success",
            "data": {
                "IS_SIMPLE": false,
                "prev_id": 9034573,
                "activities": [
                    {
                        "type": 9,
                        "id": 9206676,
                        "courseware_id": "932917",
                        "title": "2026年度网络安全培训课程（10）",
                        "create_time": 1796979537000,
                        "attachments": [],
                        "hasRead": false
                    },
                    {
                        "type": 9,
                        "id": 9084592,
                        "courseware_id": "929868",
                        "title": "关于开展补学补测工作的通知",
                        "create_time": 1790564400000,
                        "attachments": [],
                        "hasRead": true
                    },
                    {
                        "classroom_id": 3208363,
                        "title": "融合式教学环境及应用线上考试",
                        "content": {
                            "sku_id": 909958,
                            "score_d": 1792339199000,
                            "leaf_id": 6104014
                        },
                        "create_time": 1790564584000,
                        "courseware_id": "18103",
                        "type": 20,
                        "id": 9084596
                    },
                    {
                        "type": 2,
                        "id": 9170928,
                        "courseware_id": "1066722",
                        "title": "第九期 AI 安全使用规范",
                        "create_time": 1795074702000,
                        "end": 1792339200000,
                        "count": 12,
                        "view": {"depth": 12, "done": true},
                        "has_mooc": false
                    }
                ],
                "has_more": true
            }
        }"#;
        let page = parse_learning_logs(body, 3208363, 0, 20).expect("mixed logs should parse");
        assert!(page.has_more);
        assert_eq!(page.total, 0);
        assert_eq!(page.activities.len(), 4);

        assert_eq!(page.activities[0].kind, YuketangActivityKind::Announcement);
        assert_eq!(page.activities[0].status.as_deref(), Some("未读"));

        assert_eq!(page.activities[1].kind, YuketangActivityKind::Announcement);
        assert_eq!(page.activities[1].status.as_deref(), Some("已读"));

        assert_eq!(page.activities[2].kind, YuketangActivityKind::Quiz);
        assert_eq!(page.activities[2].raw_type, 20);
        assert_eq!(
            page.activities[2].deadline,
            DateTime::from_timestamp_millis(1_792_339_199_000)
        );

        assert_eq!(page.activities[3].kind, YuketangActivityKind::Presentation);
        assert_eq!(page.activities[3].status.as_deref(), Some("已完成"));
        assert_eq!(
            page.activities[3].deadline,
            DateTime::from_timestamp_millis(1_792_339_200_000)
        );
    }

    #[test]
    fn parse_live_courses_list_numeric_term_and_nested_university_id() {
        let body = r#"{
            "errcode": 0,
            "errmsg": "Success",
            "data": {
                "list": [
                    {
                        "term": 202601,
                        "name": "清华大学",
                        "classroom_id": 3210131,
                        "teacher": {"user_id": 21189519, "name": "清华大学"},
                        "course": {
                            "id": 1381421,
                            "name": "2026秋季学期积极分子学习班",
                            "university_id": 2598,
                            "platform": 3
                        }
                    }
                ]
            }
        }"#;
        let courses = parse_courses_list(body).expect("live courses should parse");
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].classroom_id, 3210131);
        assert_eq!(courses[0].course_name, "2026秋季学期积极分子学习班");
        assert_eq!(courses[0].term.as_deref(), Some("202601"));
        assert_eq!(courses[0].university_id, Some(2598));
    }

    #[test]
    fn parse_mooc_chapters_fixture_flattens_direct_and_section_leaves() {
        // Real captured payload from /mooc-api/v1/lms/learn/course/chapter for 积极分子 (3210131)
        let body = r#"{
            "success": true,
            "data": {
                "course_id": 1381421,
                "course_name": "2026秋季学期积极分子学习班",
                "course_chapter": [
                    {
                        "id": 379448,
                        "name": "未分类教学活动",
                        "order": -1,
                        "section_leaf_list": [
                            {
                                "id": 6230521,
                                "name": "2026秋季学期积极分子学习班（上午场）",
                                "leaf_type": 8,
                                "start_time": 1797121003000,
                                "score_deadline": 1798646399000,
                                "is_locked": false,
                                "leafinfo_id": 6233204
                            }
                        ]
                    },
                    {
                        "id": 379355,
                        "name": "如何撰写《思想汇报》——严鸢飞",
                        "order": 1,
                        "section_leaf_list": [
                            {
                                "id": 1092752,
                                "name": "第一节  为什么要写《思想汇报》",
                                "order": 1,
                                "leaf_list": [
                                    {
                                        "id": 6215164,
                                        "name": "Video",
                                        "leaf_type": 0,
                                        "start_time": 1796313600000,
                                        "score_deadline": 1798646399000,
                                        "is_locked": false,
                                        "leafinfo_id": 6217847
                                    }
                                ]
                            }
                        ]
                    }
                ]
            }
        }"#;
        let items = parse_mooc_chapters(body, 3210131).expect("mooc chapters should parse");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, 6230521);
        assert_eq!(items[0].kind, YuketangActivityKind::Replay);
        assert_eq!(items[0].title, "2026秋季学期积极分子学习班（上午场）");
        assert_eq!(items[0].status, None);

        assert_eq!(items[1].id, 6215164);
        assert_eq!(items[1].kind, YuketangActivityKind::Replay);
        assert_eq!(items[1].title, "第一节  为什么要写《思想汇报》 · 视频");
        assert_eq!(
            items[1].status.as_deref(),
            Some("如何撰写《思想汇报》——严鸢飞")
        );
        assert_eq!(
            items[1].deadline,
            DateTime::from_timestamp_millis(1_798_646_399_000)
        );
    }
}
