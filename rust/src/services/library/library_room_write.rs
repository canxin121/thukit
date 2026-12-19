//! Write operations for Tsinghua Library CAB study-room reservations (`研读间`).
//!
//! This module pairs with [`crate::library_room_read`], sharing the same
//! `cab.lib.tsinghua.edu.cn` host and WebVPN mapping
//! (`/https/<LIBRARY_ROOM_MAPPING_TOKEN>/...`) as well as its JSON envelope
//! contract (`{"code": 0, "data": ...}`).
//!
//! Every mutating request is dispatched exactly once via
//! [`CampusHttpTransport::execute_once_exclusive`] so an unconfirmed booking or
//! cancellation is never replayed or followed across redirects.

use std::{collections::HashSet, fmt};

use chrono::NaiveDateTime;
use reqwest::{
    StatusCode, Url,
    header::{CONTENT_TYPE, LOCATION},
};
use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::{
    campus_html::{self, PageClass},
    library_room_read::{
        LIBRARY_ROOM_MAPPING_SCHEME, LIBRARY_ROOM_MAPPING_TOKEN, LIBRARY_ROOM_WEBVPN_TARGET,
        LibraryRoomAdapterConfig,
    },
    transport::{CampusHttpTransport, TransportError},
};

/// CAB study-room reservation creation endpoint (`POST` JSON).
pub const LIBRARY_ROOM_BOOK_PATH: &str = "/ic-web/reserve";

/// CAB study-room reservation cancellation endpoint (`POST` JSON).
pub const LIBRARY_ROOM_CANCEL_PATH: &str = "/ic-web/reserve/delete";

/// CAB account contact update endpoint (`POST` JSON: `{"email": "..."}` / `{"handPhone": "..."}`).
pub const LIBRARY_ROOM_UPDATE_ACCOUNT_PATH: &str = "/ic-web/account/update";

/// Default IC-Web `sysKind` for study rooms (`研读间`).
pub const LIBRARY_ROOM_DEFAULT_SYS_KIND: u32 = 1;

const ENVELOPE_CODE_KEY: &str = "code";
const ENVELOPE_DATA_KEY: &str = "data";
const ENVELOPE_OK: i64 = 0;

const MAX_WRITE_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_BOOK_MEMBERS: usize = 64;
const MAX_TOPIC_CHARS: usize = 128;
const MAX_MEMO_CHARS: usize = 256;
const MAX_CAPTCHA_CHARS: usize = 32;
const MAX_UUID_CHARS: usize = 128;
const MIN_DURATION_MINUTES: i64 = 15;
const MAX_DURATION_MINUTES: i64 = 24 * 60;

/// Supported CAB study-room write operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryRoomWriteOperation {
    BookRoom,
    CancelReservation,
    UpdateContact,
}

/// Transport-neutral plan describing one CAB write request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomWritePlan {
    pub operation: LibraryRoomWriteOperation,
    pub path: &'static str,
    pub webvpn_target: &'static str,
}

/// Errors returned by CAB study-room write operations.
///
/// Never embeds raw response bodies, Cookies, or server error prose.
#[derive(Debug, Error)]
pub enum LibraryRoomWriteError {
    #[error("study-room write base URL is invalid")]
    InvalidBaseUrl,

    #[error("study-room write input validation failed: {field}")]
    InvalidInput { field: &'static str },

    #[error("study-room write transport failed")]
    Transport(#[source] TransportError),

    #[error("study-room write returned HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("study-room write response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("study-room write response ended outside the configured mapping")]
    UnexpectedPath,

    #[error("study-room write response is not JSON")]
    UnexpectedContentType,

    #[error("study-room CAB/WebVPN session has expired or is not established")]
    SessionExpired,

    #[error("{}", format_service_rejected(*code, message.as_deref()))]
    ServiceRejected {
        code: i64,
        message: Option<String>,
    },

    #[error("study-room write outcome could not be confirmed")]
    Unconfirmed,
}

fn format_service_rejected(code: i64, message: Option<&str>) -> String {
    match message.map(str::trim).filter(|m| !m.is_empty()) {
        Some(msg) => format!("study-room service rejected write with code {code}: {msg}"),
        None => format!("study-room service rejected write with code {code}"),
    }
}

impl LibraryRoomWriteError {
    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::SessionExpired)
    }
}

/// Parameters for booking a CAB study room (`POST /ic-web/reserve`).
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryRoomBookRequest {
    /// Device identifier (`devId` from the room catalog), sent as `resvDev: [device_id]`.
    pub device_id: u64,
    /// Applicant's IC-Web numeric account number (`appAccNo`).
    pub applicant_acc_no: u64,
    /// Participating member account numbers (`resvMember`).
    /// If empty, defaults to `[applicant_acc_no]`.
    pub member_acc_nos: Vec<u64>,
    /// Start timestamp in `YYYY-MM-DD HH:MM:SS` format (`resvBeginTime`).
    pub begin_time: String,
    /// End timestamp in `YYYY-MM-DD HH:MM:SS` format (`resvEndTime`).
    pub end_time: String,
    /// Reservation title / theme (`testName`).
    pub topic: String,
    /// Optional reservation memo (`memo`).
    pub memo: Option<String>,
    /// Optional captcha value (`captcha`).
    pub captcha: Option<String>,
    /// IC-Web `sysKind` (defaults to [`LIBRARY_ROOM_DEFAULT_SYS_KIND`]).
    pub sys_kind: u32,
    /// IC-Web `memberKind` (typically `1` for individual, `2` for group).
    pub member_kind: u32,
    /// IC-Web `resvProperty` (typically `0`).
    pub resv_property: u32,
}

impl LibraryRoomBookRequest {
    /// Creates a booking request with standard CAB study-room defaults.
    pub fn new(
        device_id: u64,
        applicant_acc_no: u64,
        begin_time: impl Into<String>,
        end_time: impl Into<String>,
        topic: impl Into<String>,
    ) -> Self {
        Self {
            device_id,
            applicant_acc_no,
            member_acc_nos: vec![applicant_acc_no],
            begin_time: begin_time.into(),
            end_time: end_time.into(),
            topic: topic.into(),
            memo: None,
            captcha: None,
            sys_kind: LIBRARY_ROOM_DEFAULT_SYS_KIND,
            member_kind: 1,
            resv_property: 0,
        }
    }
}

impl fmt::Debug for LibraryRoomBookRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LibraryRoomBookRequest")
            .field("device_id", &self.device_id)
            .field("member_count", &self.member_acc_nos.len())
            .field("begin_time", &self.begin_time)
            .field("end_time", &self.end_time)
            .field("topic_len", &self.topic.len())
            .field("has_memo", &self.memo.is_some())
            .field("has_captcha", &self.captcha.is_some())
            .field("sys_kind", &self.sys_kind)
            .field("member_kind", &self.member_kind)
            .finish()
    }
}

/// Parameters for cancelling a CAB study-room reservation (`POST /ic-web/reserve/delete`).
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryRoomCancelRequest {
    /// Reservation UUID returned by CAB (`uuid`).
    pub uuid: String,
    /// Optional numeric reservation ID (`resvId`), included when provided.
    pub resv_id: Option<u64>,
}

impl LibraryRoomCancelRequest {
    pub fn new(uuid: impl Into<String>) -> Self {
        Self {
            uuid: uuid.into(),
            resv_id: None,
        }
    }

    pub fn with_resv_id(mut self, resv_id: u64) -> Self {
        self.resv_id = Some(resv_id);
        self
    }
}

impl fmt::Debug for LibraryRoomCancelRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LibraryRoomCancelRequest")
            .field("uuid_len", &self.uuid.len())
            .field("has_resv_id", &self.resv_id.is_some())
            .finish()
    }
}

/// Confirmed outcome of booking a CAB study room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomBookReceipt {
    pub uuid: Option<String>,
    pub resv_id: Option<u64>,
}

/// Confirmed outcome of cancelling a CAB study-room reservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomCancelReceipt {
    pub uuid: String,
}

/// Parameters for updating the signed-in CAB account's email or phone (`POST /ic-web/account/update`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomUpdateContactRequest {
    pub email: Option<String>,
    pub phone: Option<String>,
}

/// Write adapter for Tsinghua Library CAB study-room booking & cancellation.
pub struct LibraryRoomWriteAdapter {
    base_url: Url,
    transport: CampusHttpTransport,
    token: Option<String>,
}

impl fmt::Debug for LibraryRoomWriteAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LibraryRoomWriteAdapter")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("transport", &"[cookie-aware transport]")
            .finish()
    }
}

impl LibraryRoomWriteAdapter {
    /// Constructs a write adapter bound to an existing cookie-aware
    /// [`CampusHttpTransport`] and validated [`LibraryRoomAdapterConfig`].
    pub fn try_with_transport(
        config: LibraryRoomAdapterConfig,
        transport: CampusHttpTransport,
    ) -> Result<Self, LibraryRoomWriteError> {
        let base_url = config.base_url().clone();
        if !matches!(base_url.scheme(), "http" | "https") || base_url.host_str().is_none() {
            return Err(LibraryRoomWriteError::InvalidBaseUrl);
        }
        Ok(Self {
            base_url,
            transport,
            token: None,
        })
    }

    /// Helper that builds the standard WebVPN base URL for `cab.lib.tsinghua.edu.cn`
    /// under a given WebVPN origin (e.g. `https://webvpn.tsinghua.edu.cn`).
    pub fn webvpn_base_url(webvpn_origin: &str) -> Result<Url, LibraryRoomWriteError> {
        let mut url =
            Url::parse(webvpn_origin).map_err(|_| LibraryRoomWriteError::InvalidBaseUrl)?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(LibraryRoomWriteError::InvalidBaseUrl);
        }
        url.set_path(&format!(
            "/{LIBRARY_ROOM_MAPPING_SCHEME}/{LIBRARY_ROOM_MAPPING_TOKEN}"
        ));
        url.set_query(None);
        url.set_fragment(None);
        Ok(url)
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub fn with_token(mut self, token: Option<String>) -> Self {
        self.token = token.and_then(|t| {
            let trimmed = t.trim().to_owned();
            if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
                None
            } else {
                Some(trimmed)
            }
        });
        self
    }

    /// Books a study room on CAB (`POST /ic-web/reserve`).
    pub async fn book_room(
        &self,
        request: &LibraryRoomBookRequest,
    ) -> Result<LibraryRoomBookReceipt, LibraryRoomWriteError> {
        let http_request = self.build_book_room_request(request)?;
        let body = self.post_exclusive(http_request).await?;
        parse_book_room_response(&body)
    }

    /// Cancels an existing study-room reservation on CAB (`POST /ic-web/reserve/delete`).
    pub async fn cancel_room_reservation(
        &self,
        request: &LibraryRoomCancelRequest,
    ) -> Result<LibraryRoomCancelReceipt, LibraryRoomWriteError> {
        let http_request = self.build_cancel_room_request(request)?;
        let body = self.post_exclusive(http_request).await?;
        parse_cancel_room_response(&body, &request.uuid)
    }

    /// Updates the signed-in CAB account's email and/or phone (`POST /ic-web/account/update`).
    pub async fn update_contact(
        &self,
        request: &LibraryRoomUpdateContactRequest,
    ) -> Result<(), LibraryRoomWriteError> {
        let http_request = self.build_update_contact_request(request)?;
        let body = self.post_exclusive(http_request).await?;
        let _ = parse_cab_envelope(&body)?;
        Ok(())
    }

    /// Builds the `POST /ic-web/reserve` request after strict input validation.
    pub fn build_book_room_request(
        &self,
        request: &LibraryRoomBookRequest,
    ) -> Result<reqwest::Request, LibraryRoomWriteError> {
        let payload = build_book_room_payload(request)?;
        let plan = LibraryRoomWritePlan {
            operation: LibraryRoomWriteOperation::BookRoom,
            path: LIBRARY_ROOM_BOOK_PATH,
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
        };
        let endpoint = self.endpoint(&plan)?;
        let mut builder = self
            .transport
            .client()
            .post(endpoint)
            .header(CONTENT_TYPE, "application/json")
            .header("lan", "1");
        if let Some(token) = self.token.as_deref() {
            builder = builder.header("token", token);
        }
        builder
            .json(&payload)
            .build()
            .map_err(|error| LibraryRoomWriteError::Transport(TransportError::Request(error)))
    }

    /// Builds the `POST /ic-web/reserve/delete` request after strict input validation.
    pub fn build_cancel_room_request(
        &self,
        request: &LibraryRoomCancelRequest,
    ) -> Result<reqwest::Request, LibraryRoomWriteError> {
        let payload = build_cancel_room_payload(request)?;
        let plan = LibraryRoomWritePlan {
            operation: LibraryRoomWriteOperation::CancelReservation,
            path: LIBRARY_ROOM_CANCEL_PATH,
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
        };
        let endpoint = self.endpoint(&plan)?;
        let mut builder = self
            .transport
            .client()
            .post(endpoint)
            .header(CONTENT_TYPE, "application/json")
            .header("lan", "1");
        if let Some(token) = self.token.as_deref() {
            builder = builder.header("token", token);
        }
        builder
            .json(&payload)
            .build()
            .map_err(|error| LibraryRoomWriteError::Transport(TransportError::Request(error)))
    }

    /// Builds the `POST /ic-web/account/update` request after strict input validation.
    pub fn build_update_contact_request(
        &self,
        request: &LibraryRoomUpdateContactRequest,
    ) -> Result<reqwest::Request, LibraryRoomWriteError> {
        let payload = build_update_contact_payload(request)?;
        let plan = LibraryRoomWritePlan {
            operation: LibraryRoomWriteOperation::UpdateContact,
            path: LIBRARY_ROOM_UPDATE_ACCOUNT_PATH,
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
        };
        let endpoint = self.endpoint(&plan)?;
        let mut builder = self
            .transport
            .client()
            .post(endpoint)
            .header(CONTENT_TYPE, "application/json")
            .header("lan", "1");
        if let Some(token) = self.token.as_deref() {
            builder = builder.header("token", token);
        }
        builder
            .json(&payload)
            .build()
            .map_err(|error| LibraryRoomWriteError::Transport(TransportError::Request(error)))
    }

    fn endpoint(&self, plan: &LibraryRoomWritePlan) -> Result<Url, LibraryRoomWriteError> {
        if !plan.path.starts_with('/') || plan.path.contains("..") || plan.path.contains(['?', '#'])
        {
            return Err(LibraryRoomWriteError::InvalidBaseUrl);
        }
        let mut endpoint = self.base_url.clone();
        let base_path = endpoint.path().trim_end_matches('/').to_owned();
        endpoint.set_path(&format!("{base_path}{}", plan.path));
        endpoint.set_query(None);
        endpoint.set_fragment(None);
        Ok(endpoint)
    }

    async fn post_exclusive(
        &self,
        request: reqwest::Request,
    ) -> Result<String, LibraryRoomWriteError> {
        let expected_path = request.url().path().to_owned();
        let response = self
            .transport
            .execute_once_exclusive(self.transport.client(), request)
            .await
            .map_err(|error| LibraryRoomWriteError::Transport(TransportError::Request(error)))?;

        let status = response.status();
        let final_url = response.url().clone();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| LibraryRoomWriteError::UnexpectedOrigin)?;

        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_login_url(&final_url)
        {
            return Err(LibraryRoomWriteError::SessionExpired);
        }
        if !same_origin(&self.base_url, &final_url) {
            return Err(LibraryRoomWriteError::UnexpectedOrigin);
        }
        if let Some(loc) = location.as_deref() {
            let target = Url::parse(loc)
                .or_else(|_| final_url.join(loc))
                .map_err(|_| LibraryRoomWriteError::UnexpectedOrigin)?;
            if same_origin(&self.base_url, &target) && looks_like_login_url(&target) {
                return Err(LibraryRoomWriteError::SessionExpired);
            }
            return Err(LibraryRoomWriteError::UnexpectedPath);
        }
        if final_url.path() != expected_path
            || !write_query_is_empty_ignoring_webvpn(final_url.query())
        {
            return Err(LibraryRoomWriteError::UnexpectedPath);
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_WRITE_RESPONSE_BYTES as u64)
        {
            return Err(LibraryRoomWriteError::Unconfirmed);
        }

        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| LibraryRoomWriteError::Transport(TransportError::Request(error)))?;
        if body.len() > MAX_WRITE_RESPONSE_BYTES {
            return Err(LibraryRoomWriteError::Unconfirmed);
        }

        match campus_html::classify_page(&body) {
            PageClass::Login | PageClass::Expired => {
                return Err(LibraryRoomWriteError::SessionExpired);
            }
            PageClass::Unknown => {}
        }

        if status != StatusCode::OK {
            return Err(LibraryRoomWriteError::HttpStatus { status });
        }
        if !is_json_content_type(content_type.as_deref()) {
            return Err(LibraryRoomWriteError::UnexpectedContentType);
        }

        Ok(body)
    }
}

/// Validates and builds the JSON payload for `POST /ic-web/reserve`.
pub fn build_book_room_payload(
    request: &LibraryRoomBookRequest,
) -> Result<Value, LibraryRoomWriteError> {
    if request.device_id == 0 {
        return Err(LibraryRoomWriteError::InvalidInput { field: "device_id" });
    }
    if request.applicant_acc_no == 0 {
        return Err(LibraryRoomWriteError::InvalidInput {
            field: "applicant_acc_no",
        });
    }
    if request.sys_kind == 0 {
        return Err(LibraryRoomWriteError::InvalidInput { field: "sys_kind" });
    }
    if request.member_kind == 0 {
        return Err(LibraryRoomWriteError::InvalidInput {
            field: "member_kind",
        });
    }

    let members = validate_members(request.applicant_acc_no, &request.member_acc_nos)?;
    let (begin, end) = validate_reservation_times(&request.begin_time, &request.end_time)?;
    validate_topic(&request.topic)?;
    if let Some(memo) = request.memo.as_deref() {
        validate_optional_text(memo, MAX_MEMO_CHARS, "memo")?;
    }
    if let Some(captcha) = request.captcha.as_deref() {
        validate_optional_text(captcha, MAX_CAPTCHA_CHARS, "captcha")?;
    }

    Ok(json!({
        "sysKind": request.sys_kind,
        "appAccNo": request.applicant_acc_no,
        "memberKind": request.member_kind,
        "resvMember": members,
        "resvBeginTime": begin,
        "resvEndTime": end,
        "testName": request.topic.trim(),
        "resvKind": 2,
        "appUrl": "",
        "captcha": request.captcha.as_deref().unwrap_or(""),
        "resvProperty": request.resv_property,
        "resvDev": [request.device_id],
        "memo": request.memo.as_deref().unwrap_or(""),
        "addServices": [],
    }))
}

/// Validates and builds the JSON payload for `POST /ic-web/reserve/delete`.
pub fn build_cancel_room_payload(
    request: &LibraryRoomCancelRequest,
) -> Result<Value, LibraryRoomWriteError> {
    validate_uuid(&request.uuid)?;
    if request.resv_id == Some(0) {
        return Err(LibraryRoomWriteError::InvalidInput { field: "resv_id" });
    }
    let mut map = Map::new();
    map.insert("uuid".to_owned(), Value::String(request.uuid.clone()));
    if let Some(resv_id) = request.resv_id {
        map.insert("resvId".to_owned(), Value::from(resv_id));
    }
    Ok(Value::Object(map))
}

/// Validates and builds the JSON payload for `POST /ic-web/account/update`.
pub fn build_update_contact_payload(
    request: &LibraryRoomUpdateContactRequest,
) -> Result<Value, LibraryRoomWriteError> {
    let mut map = Map::new();
    if let Some(email) = request.email.as_deref() {
        let trimmed = email.trim();
        if trimmed.is_empty()
            || trimmed.len() > 128
            || trimmed.chars().any(char::is_control)
            || !trimmed.contains('@')
            || !trimmed.split('@').nth(1).is_some_and(|d| d.contains('.'))
        {
            return Err(LibraryRoomWriteError::InvalidInput { field: "email" });
        }
        map.insert("email".to_owned(), Value::String(trimmed.to_owned()));
    }
    if let Some(phone) = request.phone.as_deref() {
        let trimmed = phone.trim();
        if trimmed.is_empty()
            || trimmed.len() > 32
            || trimmed.chars().any(char::is_control)
        {
            return Err(LibraryRoomWriteError::InvalidInput { field: "phone" });
        }
        map.insert("handPhone".to_owned(), Value::String(trimmed.to_owned()));
    }
    if map.is_empty() {
        return Err(LibraryRoomWriteError::InvalidInput { field: "contact" });
    }
    Ok(Value::Object(map))
}

/// Parses the JSON envelope returned by `POST /ic-web/reserve`.
pub fn parse_book_room_response(body: &str) -> Result<LibraryRoomBookReceipt, LibraryRoomWriteError> {
    let data = parse_cab_envelope(body)?;
    let (uuid, resv_id) = match data {
        Some(Value::Object(obj)) => {
            let uuid = obj
                .get("uuid")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
                .map(|s| s.trim().to_owned());
            let resv_id = obj
                .get("resvId")
                .and_then(Value::as_u64)
                .filter(|id| *id > 0);
            (uuid, resv_id)
        }
        Some(Value::String(s)) if !s.trim().is_empty() && !s.chars().any(char::is_control) => {
            (Some(s.trim().to_owned()), None)
        }
        _ => (None, None),
    };
    Ok(LibraryRoomBookReceipt { uuid, resv_id })
}

/// Parses the JSON envelope returned by `POST /ic-web/reserve/delete`.
pub fn parse_cancel_room_response(
    body: &str,
    uuid: &str,
) -> Result<LibraryRoomCancelReceipt, LibraryRoomWriteError> {
    validate_uuid(uuid)?;
    let _ = parse_cab_envelope(body)?;
    Ok(LibraryRoomCancelReceipt {
        uuid: uuid.to_owned(),
    })
}

fn parse_cab_envelope(body: &str) -> Result<Option<Value>, LibraryRoomWriteError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(LibraryRoomWriteError::Unconfirmed);
    }
    match campus_html::classify_page(trimmed) {
        PageClass::Login | PageClass::Expired => return Err(LibraryRoomWriteError::SessionExpired),
        PageClass::Unknown => {}
    }
    let value: Value =
        serde_json::from_str(trimmed).map_err(|_| LibraryRoomWriteError::Unconfirmed)?;
    let object = value.as_object().ok_or(LibraryRoomWriteError::Unconfirmed)?;
    let code = object
        .get(ENVELOPE_CODE_KEY)
        .and_then(Value::as_i64)
        .ok_or(LibraryRoomWriteError::Unconfirmed)?;
    if code != ENVELOPE_OK {
        let message = object
            .get("message")
            .or_else(|| object.get("msg"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.chars()
                    .filter(|c| !c.is_control())
                    .take(256)
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty());
        return Err(LibraryRoomWriteError::ServiceRejected { code, message });
    }
    Ok(object.get(ENVELOPE_DATA_KEY).cloned())
}

fn validate_members(
    applicant_acc_no: u64,
    members: &[u64],
) -> Result<Vec<u64>, LibraryRoomWriteError> {
    if members.len() > MAX_BOOK_MEMBERS {
        return Err(LibraryRoomWriteError::InvalidInput {
            field: "member_acc_nos",
        });
    }
    if members.is_empty() {
        return Ok(vec![applicant_acc_no]);
    }
    let mut seen = HashSet::with_capacity(members.len());
    for &acc_no in members {
        if acc_no == 0 || !seen.insert(acc_no) {
            return Err(LibraryRoomWriteError::InvalidInput {
                field: "member_acc_nos",
            });
        }
    }
    Ok(members.to_vec())
}

fn validate_reservation_times(
    begin: &str,
    end: &str,
) -> Result<(String, String), LibraryRoomWriteError> {
    if begin.chars().any(char::is_control) {
        return Err(LibraryRoomWriteError::InvalidInput {
            field: "begin_time",
        });
    }
    if end.chars().any(char::is_control) {
        return Err(LibraryRoomWriteError::InvalidInput { field: "end_time" });
    }
    let begin_dt = NaiveDateTime::parse_from_str(begin, "%Y-%m-%d %H:%M:%S").map_err(|_| {
        LibraryRoomWriteError::InvalidInput {
            field: "begin_time",
        }
    })?;
    let end_dt = NaiveDateTime::parse_from_str(end, "%Y-%m-%d %H:%M:%S").map_err(|_| {
        LibraryRoomWriteError::InvalidInput { field: "end_time" }
    })?;
    if end_dt <= begin_dt || begin_dt.date() != end_dt.date() {
        return Err(LibraryRoomWriteError::InvalidInput { field: "end_time" });
    }
    let duration_minutes = end_dt.signed_duration_since(begin_dt).num_minutes();
    if !(MIN_DURATION_MINUTES..=MAX_DURATION_MINUTES).contains(&duration_minutes) {
        return Err(LibraryRoomWriteError::InvalidInput { field: "end_time" });
    }
    Ok((
        begin_dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        end_dt.format("%Y-%m-%d %H:%M:%S").to_string(),
    ))
}

fn validate_topic(topic: &str) -> Result<(), LibraryRoomWriteError> {
    if topic.trim().is_empty()
        || topic.chars().count() > MAX_TOPIC_CHARS
        || topic.chars().any(char::is_control)
    {
        return Err(LibraryRoomWriteError::InvalidInput { field: "topic" });
    }
    Ok(())
}

fn validate_optional_text(
    value: &str,
    max_chars: usize,
    field: &'static str,
) -> Result<(), LibraryRoomWriteError> {
    if value.chars().count() > max_chars || value.chars().any(char::is_control) {
        return Err(LibraryRoomWriteError::InvalidInput { field });
    }
    Ok(())
}

fn validate_uuid(uuid: &str) -> Result<(), LibraryRoomWriteError> {
    if uuid.is_empty()
        || uuid.len() > MAX_UUID_CHARS
        || !uuid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(LibraryRoomWriteError::InvalidInput { field: "uuid" });
    }
    Ok(())
}

fn same_origin(left: &Url, right: &Url) -> bool {
    left.scheme().eq_ignore_ascii_case(right.scheme())
        && left.host_str().map(str::to_ascii_lowercase)
            == right.host_str().map(str::to_ascii_lowercase)
        && left.port_or_known_default() == right.port_or_known_default()
}

fn looks_like_login_url(url: &Url) -> bool {
    let lower_path = url.path().to_ascii_lowercase();
    lower_path.contains("/login")
        || lower_path.contains("/auth/")
        || url
            .host_str()
            .is_some_and(|host| host.eq_ignore_ascii_case("id.tsinghua.edu.cn"))
}

fn is_json_content_type(value: Option<&str>) -> bool {
    value.is_some_and(|header| {
        let media = header.split(';').next().unwrap_or("").trim();
        media.eq_ignore_ascii_case("application/json")
            || media.to_ascii_lowercase().ends_with("+json")
    })
}

fn write_query_is_empty_ignoring_webvpn(query: Option<&str>) -> bool {
    let Some(raw) = query else {
        return true;
    };
    let Ok(parsed) = Url::parse(&format!("http://localhost/?{raw}")) else {
        return false;
    };
    parsed
        .query_pairs()
        .all(|(k, v)| v.is_empty() && k.starts_with("vpn-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn webvpn_adapter() -> LibraryRoomWriteAdapter {
        let base = LibraryRoomWriteAdapter::webvpn_base_url("https://webvpn.tsinghua.edu.cn")
            .expect("webvpn base url");
        let config = LibraryRoomAdapterConfig::new(base.as_str()).expect("config");
        let transport = CampusHttpTransport::new("THYou/test").expect("transport");
        LibraryRoomWriteAdapter::try_with_transport(config, transport).expect("adapter")
    }

    #[test]
    fn build_book_room_request_preserves_webvpn_mapping_and_json_body() {
        let adapter = webvpn_adapter();
        let mut req = LibraryRoomBookRequest::new(
            100456789,
            123456,
            "2026-12-12 14:00:00",
            "2026-12-12 16:00:00",
            "小组讨论",
        );
        req.member_acc_nos = vec![123456, 234567];
        req.member_kind = 2;

        let http = adapter
            .build_book_room_request(&req)
            .expect("request should build");

        assert_eq!(http.method(), reqwest::Method::POST);
        assert_eq!(
            http.url().as_str(),
            format!(
                "https://webvpn.tsinghua.edu.cn/{LIBRARY_ROOM_MAPPING_SCHEME}/{LIBRARY_ROOM_MAPPING_TOKEN}/ic-web/reserve"
            )
        );
        let body: Value = serde_json::from_slice(
            http.body().and_then(|b| b.as_bytes()).expect("json body"),
        )
        .expect("valid json");
        assert_eq!(body["sysKind"], 1);
        assert_eq!(body["appAccNo"], 123456);
        assert_eq!(body["memberKind"], 2);
        assert_eq!(body["resvMember"], json!([123456, 234567]));
        assert_eq!(body["resvDev"], json!([100456789]));
        assert_eq!(body["resvBeginTime"], "2026-12-12 14:00:00");
        assert_eq!(body["resvEndTime"], "2026-12-12 16:00:00");
        assert_eq!(body["testName"], "小组讨论");
    }

    #[test]
    fn book_room_validation_rejects_invalid_times_ids_and_duplicates() {
        let mut bad_time = LibraryRoomBookRequest::new(
            10,
            20,
            "2026-12-12 16:00:00",
            "2026-12-12 14:00:00",
            "Study",
        );
        assert!(matches!(
            build_book_room_payload(&bad_time),
            Err(LibraryRoomWriteError::InvalidInput { field: "end_time" })
        ));

        bad_time.begin_time = "2026-12-12 14:00:00".to_owned();
        bad_time.end_time = "2026-12-12 14:10:00".to_owned();
        assert!(matches!(
            build_book_room_payload(&bad_time),
            Err(LibraryRoomWriteError::InvalidInput { field: "end_time" })
        ));

        let mut dup_members = LibraryRoomBookRequest::new(
            10,
            20,
            "2026-12-12 14:00:00",
            "2026-12-12 16:00:00",
            "Study",
        );
        dup_members.member_acc_nos = vec![20, 20];
        assert!(matches!(
            build_book_room_payload(&dup_members),
            Err(LibraryRoomWriteError::InvalidInput {
                field: "member_acc_nos"
            })
        ));

        let bad_dev = LibraryRoomBookRequest::new(
            0,
            20,
            "2026-12-12 14:00:00",
            "2026-12-12 16:00:00",
            "Study",
        );
        assert!(matches!(
            build_book_room_payload(&bad_dev),
            Err(LibraryRoomWriteError::InvalidInput { field: "device_id" })
        ));
    }

    #[test]
    fn build_cancel_room_request_validates_uuid_and_builds_json() {
        let adapter = webvpn_adapter();
        let req = LibraryRoomCancelRequest::new("resv-uuid-1234").with_resv_id(9988);
        let http = adapter
            .build_cancel_room_request(&req)
            .expect("cancel request");

        assert_eq!(http.method(), reqwest::Method::POST);
        assert_eq!(
            http.url().as_str(),
            format!(
                "https://webvpn.tsinghua.edu.cn/{LIBRARY_ROOM_MAPPING_SCHEME}/{LIBRARY_ROOM_MAPPING_TOKEN}/ic-web/reserve/delete"
            )
        );
        let body: Value = serde_json::from_slice(
            http.body().and_then(|b| b.as_bytes()).expect("json body"),
        )
        .expect("valid json");
        assert_eq!(body["uuid"], "resv-uuid-1234");
        assert_eq!(body["resvId"], 9988);

        let bad = LibraryRoomCancelRequest::new("../bad/uuid");
        assert!(matches!(
            adapter.build_cancel_room_request(&bad),
            Err(LibraryRoomWriteError::InvalidInput { field: "uuid" })
        ));
    }

    #[test]
    fn parse_responses_handle_ok_rejected_and_malformed() {
        assert_eq!(
            parse_book_room_response(
                r#"{"code":0,"message":"ok","data":{"uuid":"u-42","resvId":777}}"#
            )
            .expect("booked"),
            LibraryRoomBookReceipt {
                uuid: Some("u-42".to_owned()),
                resv_id: Some(777),
            }
        );
        let rejected = parse_book_room_response(r#"{"code":40001,"message":"冲突"}"#)
            .expect_err("expected service rejection");
        assert!(matches!(
            &rejected,
            LibraryRoomWriteError::ServiceRejected {
                code: 40001,
                message: Some(msg),
            } if msg == "冲突"
        ));
        assert_eq!(
            rejected.to_string(),
            "study-room service rejected write with code 40001: 冲突"
        );

        let rejected_msg_key = parse_book_room_response(r#"{"code":20001,"msg":"每人每天限约一次"}"#)
            .expect_err("expected service rejection from msg field");
        assert!(matches!(
            &rejected_msg_key,
            LibraryRoomWriteError::ServiceRejected {
                code: 20001,
                message: Some(msg),
            } if msg == "每人每天限约一次"
        ));
        assert_eq!(
            rejected_msg_key.to_string(),
            "study-room service rejected write with code 20001: 每人每天限约一次"
        );

        let rejected_no_msg = parse_book_room_response(r#"{"code":20002,"message":"   "}"#)
            .expect_err("expected service rejection without message");
        assert!(matches!(
            &rejected_no_msg,
            LibraryRoomWriteError::ServiceRejected {
                code: 20002,
                message: None,
            }
        ));
        assert_eq!(
            rejected_no_msg.to_string(),
            "study-room service rejected write with code 20002"
        );
        assert!(matches!(
            parse_cancel_room_response(r#"{"code":0,"message":"ok","data":null}"#, "u-42"),
            Ok(LibraryRoomCancelReceipt { uuid }) if uuid == "u-42"
        ));
        assert!(matches!(
            parse_cancel_room_response("not json", "u-42"),
            Err(LibraryRoomWriteError::Unconfirmed)
        ));
    }

    #[test]
    fn book_payload_includes_cab_fields_and_update_contact_validates() {
        let req = LibraryRoomBookRequest {
            device_id: 1001,
            applicant_acc_no: 4242,
            member_acc_nos: vec![4242],
            begin_time: "2026-12-18 14:00:00".to_owned(),
            end_time: "2026-12-18 16:00:00".to_owned(),
            topic: "研讨".to_owned(),
            memo: None,
            captcha: None,
            sys_kind: 1,
            member_kind: 1,
            resv_property: 0,
        };
        let payload = build_book_room_payload(&req).expect("book payload");
        assert_eq!(payload["sysKind"], 1);
        assert_eq!(payload["resvKind"], 2);
        assert_eq!(payload["appUrl"], "");
        assert_eq!(payload["addServices"], serde_json::json!([]));

        let contact = LibraryRoomUpdateContactRequest {
            email: Some("student@mails.tsinghua.edu.cn".to_owned()),
            phone: Some("13800138000".to_owned()),
        };
        let cpayload = build_update_contact_payload(&contact).expect("contact payload");
        assert_eq!(cpayload["email"], "student@mails.tsinghua.edu.cn");
        assert_eq!(cpayload["handPhone"], "13800138000");

        let bad = LibraryRoomUpdateContactRequest {
            email: Some("not-an-email".to_owned()),
            phone: None,
        };
        assert!(matches!(
            build_update_contact_payload(&bad),
            Err(LibraryRoomWriteError::InvalidInput { field: "email" })
        ));
    }
}
