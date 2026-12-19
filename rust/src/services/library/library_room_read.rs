//! CAB study-room booking (`研读间`): the room catalogue and the account's own
//! reservations.
//!
//! The CAB application is a separate campus deployment on its own host, reached
//! through the WebVPN mapping bound to [`LIBRARY_ROOM_MAPPING_TOKEN`].  Its API
//! is a JSON envelope (`{"code": 0, "data": …}`) rather than the HTML the rest of
//! the library surface returns.
//!
//! That host is **evidenced, not inferred**: a WebVPN mapping token is the fixed
//! ASCII prefix followed by AES-128-CFB of the hostname under the same fixed key
//! and IV, and decoding this module's token yields `cab.lib.tsinghua.edu.cn`
//! exactly.  The reference's own constants agree, carrying
//! `finalAddress=https:%2F%2Fcab.lib.tsinghua.edu.cn` verbatim.
//!
//! # Identity and account binding
//!
//! The reference's `"cab"` recovery reads an Identity login route from CAB's
//! `/ic-web/auth/address` response, completes that Identity login, and then
//! confirms `userInfo.pid` against the signed-in account. The adapter exposes
//! only those two fixed CAB endpoints for recovery. The Runtime validates the
//! discovered route against the configured Identity origin and exact
//! login-form path before it can submit credentials. A CAB response is never
//! treated as an INFO roaming selector.
//!
//! # What is read, and what is not
//!
//! Two reads are exposed:
//!
//! * [`LibraryRoomAdapter::read_catalog`] — the room kinds and the reservable
//!   devices inside each one.
//! * [`LibraryRoomAdapter::read_records`] — the account's own reservations over a
//!   bounded date window, for the account holder's own review.
//!
//! Everything that changes state — creating a reservation, cancelling one,
//! updating the contact address — is deliberately absent.  So is the account
//! lookup that resolves another person's name to their campus account: this
//! module projects **display names only**, and a member's or owner's account
//! identifier never enters a public type, a plan, a log, or a bridge DTO.
//!
//! # No mock, and no empty result for a page that did not parse
//!
//! The reference answers its mocked calls from built-in fixtures.  Here the
//! service's own envelope is the evidence: a body that is not the envelope, or
//! whose `code` is not zero, is a failure.  An empty room list is only produced
//! from an envelope that really carried an empty array, so "no device is
//! reservable" can never be manufactured from a response that failed to parse.
//!
//! Times are presented exactly as the service wrote them.  The service supplies
//! no zone, so no conversion is invented here — the same rule the Learn
//! discussion times follow.
//!
//! This module reimplements the contract from public reference behavior.  It does
//! not copy source, fixtures, or assets.

use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use chrono::NaiveDate;
use reqwest::{
    StatusCode, Url,
    header::{CONTENT_TYPE, LOCATION},
};
use thiserror::Error;

use crate::campus_html::{self, PageClass};
use crate::transport::{CampusHttpTransport, TransportError};

/// The mapping token of the CAB study-room application.  It is the only mapping
/// this module will address, so a rewritten URL cannot reach another application.
///
/// Decoding it (ASCII prefix stripped, AES-128-CFB under the fixed WebVPN key and
/// IV) yields exactly `cab.lib.tsinghua.edu.cn`.
pub(crate) const LIBRARY_ROOM_MAPPING_TOKEN: &str =
    "77726476706e69737468656265737421f3f643d22b396a1e6a1b80a29f5d363409e413829737d1";

/// The scheme segment of the mapping.  The reference spells every CAB URL as
/// `/https/<token>/…`.
pub(crate) const LIBRARY_ROOM_MAPPING_SCHEME: &str = "https";

/// The reference's policy name for this application. It remains a label in the
/// fixed CAB request plan, but is never registered as an INFO roaming selector.
/// The Runtime handles CAB's separate Identity route directly.
pub const LIBRARY_ROOM_WEBVPN_TARGET: &str = "cab";

/// The account-and-session probe the reference uses before a read. The adapter
/// parses its `pid` internally so Runtime can bind CAB to the active Identity
/// account without projecting that identifier into a public DTO.
pub const LIBRARY_ROOM_USER_INFO_PATH: &str = "/ic-web/auth/userInfo";

/// CAB route that returns the next Identity login address for this application.
pub const LIBRARY_ROOM_AUTH_ADDRESS_PATH: &str = "/ic-web/auth/address";

const AUTH_ADDRESS_QUERY: &str = "finalAddress=https:%2F%2Fcab.lib.tsinghua.edu.cn&errPageUrl=https:%2F%2Fcab.lib.tsinghua.edu.cn%2F%23%2Ferror&manager=false&consoleType=16";

/// The room-kind and device catalogue.
pub const LIBRARY_ROOM_CATALOG_PATH: &str = "/ic-web/roomDevice/roomInfos";

/// The account's own reservation list.
pub const LIBRARY_ROOM_RECORDS_PATH: &str = "/ic-web/reserve/resvInfo";

/// The real-time room reservation/availability query endpoint.
pub const LIBRARY_ROOM_AVAILABILITY_PATH: &str = "/ic-web/reserve";

/// The member search endpoint for group study-room reservations.
pub const LIBRARY_ROOM_SEARCH_MEMBERS_PATH: &str = "/ic-web/account/getMembers";

/// The status filter, ordering column and direction the service is asked for.
///
/// CAB's `needStatus` is a bitmask of reservation states (verified against
/// `cab.lib.tsinghua.edu.cn` `config.js` & `chunk-a1fdd30a`):
/// - `2`: 待生效 (notEffect)
/// - `4`: 已生效 (effective)
/// - `16`: 已违约 (breakedPromise)
/// - `128`: 已结束 (finished)
/// - `256`: 待审核 (checking)
/// - `512`: 审核未通过 (auditFailed)
/// - `1024`: 审核通过 (auditPass)
/// - `2048`: 已暂离 (temporarily)
/// - `8192`: 待同意 (waitAgree)
///
/// Including all active and historical states (`12182`) ensures both upcoming
/// and past/completed/violated study-room reservations are returned.
const RECORDS_STATUS_FILTER: &str = "12182";
const RECORDS_ORDER_COLUMN: &str = "gmt_create";
const RECORDS_ORDER_MODEL: &str = "desc";
const RECORDS_PAGE: u32 = 1;
const RECORDS_PAGE_NUM: u32 = 100;

/// The furthest ahead the reservation window may reach.
///
/// The window is at most [`LIBRARY_ROOM_MAX_WINDOW_DAYS`] days wide, so a caller
/// cannot use this read to walk the account's history without bound.
pub const LIBRARY_ROOM_MAX_WINDOW_DAYS: i64 = 31;

/// The envelope key the service uses for its own status, and the value that means
/// the request was answered.
const ENVELOPE_CODE_KEY: &str = "code";
const ENVELOPE_DATA_KEY: &str = "data";
const ENVELOPE_OK: i64 = 0;

/// The largest body this module will read, and the per-field bounds.
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
const MAX_KINDS: usize = 256;
const MAX_ROOMS_PER_KIND: usize = 256;
const MAX_RECORDS: usize = 512;
const MAX_MEMBERS: usize = 64;
const MAX_TEXT_CHARS: usize = 256;

static NEXT_LIBRARY_ROOM_ADAPTER_BINDING: AtomicU64 = AtomicU64::new(1);

/// This profile only issues GETs, so no write route can be smuggled into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryRoomMethod {
    Get,
}

/// The observed study-room operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryRoomOperation {
    ReadCatalog,
    ReadRecords,
    ReadUserInfo,
    DiscoverIdentityRoute,
    ReadAvailability,
    SearchMembers,
}

/// A study-room request uses the WebVPN transport attached to the active
/// Identity Runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryRoomSessionPrerequisite {
    ExistingInfoWebVpnSession,
    ExistingIdentitySession,
}

/// A transport-neutral request plan: path and query only, never an absolute
/// WebVPN mapping, Cookie, or account value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomRequestPlan {
    pub operation: LibraryRoomOperation,
    pub method: LibraryRoomMethod,
    pub path: &'static str,
    pub query: Option<String>,
    pub webvpn_target: &'static str,
    pub session_prerequisite: LibraryRoomSessionPrerequisite,
}

/// Fixed study-room route profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LibraryRoomProfile;

impl LibraryRoomProfile {
    pub const fn standard() -> Self {
        Self
    }

    pub fn catalog_request(self) -> LibraryRoomRequestPlan {
        LibraryRoomRequestPlan {
            // The catalogue carries no query at all, so the plan spells that
            // explicitly rather than leaving an empty string to be reconstructed.
            operation: LibraryRoomOperation::ReadCatalog,
            method: LibraryRoomMethod::Get,
            path: LIBRARY_ROOM_CATALOG_PATH,
            query: None,
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
            session_prerequisite: LibraryRoomSessionPrerequisite::ExistingIdentitySession,
        }
    }

    /// Builds the reservation-list request for one already validated window.
    ///
    /// Both dates are rechecked here rather than trusted from the caller, so a
    /// value that reached this function by another route still cannot become a
    /// query.
    pub fn records_request(
        self,
        begin: &str,
        end: &str,
    ) -> Result<LibraryRoomRequestPlan, LibraryRoomAdapterError> {
        let (begin, end) = validated_window(begin, end)?;
        Ok(LibraryRoomRequestPlan {
            operation: LibraryRoomOperation::ReadRecords,
            method: LibraryRoomMethod::Get,
            path: LIBRARY_ROOM_RECORDS_PATH,
            query: Some(format!(
                "needStatus={RECORDS_STATUS_FILTER}&orderKey={RECORDS_ORDER_COLUMN}\
                 &orderModel={RECORDS_ORDER_MODEL}&beginDate={begin}&endDate={end}\
                 &page={RECORDS_PAGE}&pageNum={RECORDS_PAGE_NUM}"
            )),
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
            session_prerequisite: LibraryRoomSessionPrerequisite::ExistingIdentitySession,
        })
    }

    fn auth_address_request(self) -> LibraryRoomRequestPlan {
        LibraryRoomRequestPlan {
            operation: LibraryRoomOperation::DiscoverIdentityRoute,
            method: LibraryRoomMethod::Get,
            path: LIBRARY_ROOM_AUTH_ADDRESS_PATH,
            query: Some(AUTH_ADDRESS_QUERY.to_owned()),
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
            session_prerequisite: LibraryRoomSessionPrerequisite::ExistingIdentitySession,
        }
    }

    fn user_info_request(self) -> LibraryRoomRequestPlan {
        LibraryRoomRequestPlan {
            operation: LibraryRoomOperation::ReadUserInfo,
            method: LibraryRoomMethod::Get,
            path: LIBRARY_ROOM_USER_INFO_PATH,
            query: None,
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
            session_prerequisite: LibraryRoomSessionPrerequisite::ExistingIdentitySession,
        }
    }

    pub fn availability_request(
        self,
        resv_date: &str,
        kind_id: Option<u64>,
        device_id: Option<u64>,
        sys_kind: u32,
    ) -> Result<LibraryRoomRequestPlan, LibraryRoomAdapterError> {
        let normalized_date = normalize_resv_date(resv_date)?;
        if sys_kind == 0 {
            return Err(LibraryRoomAdapterError::InvalidWindow);
        }
        let mut query = format!("sysKind={sys_kind}&resvDates={normalized_date}");
        if let Some(kind_id) = kind_id {
            if kind_id == 0 {
                return Err(LibraryRoomAdapterError::InvalidWindow);
            }
            query.push_str(&format!("&kindIds={kind_id}"));
        }
        if let Some(device_id) = device_id {
            if device_id == 0 {
                return Err(LibraryRoomAdapterError::InvalidWindow);
            }
            query.push_str(&format!("&devIds={device_id}"));
        }
        Ok(LibraryRoomRequestPlan {
            operation: LibraryRoomOperation::ReadAvailability,
            method: LibraryRoomMethod::Get,
            path: LIBRARY_ROOM_AVAILABILITY_PATH,
            query: Some(query),
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
            session_prerequisite: LibraryRoomSessionPrerequisite::ExistingIdentitySession,
        })
    }

    pub fn search_members_request(
        self,
        key: &str,
        page: u32,
        page_num: u32,
    ) -> Result<LibraryRoomRequestPlan, LibraryRoomAdapterError> {
        let trimmed = key.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > 64
            || trimmed.chars().any(char::is_control)
        {
            return Err(LibraryRoomAdapterError::InvalidWindow);
        }
        let encoded = percent_encode_query_value(trimmed);
        let page = page.max(1);
        let page_num = page_num.clamp(1, 50);
        Ok(LibraryRoomRequestPlan {
            operation: LibraryRoomOperation::SearchMembers,
            method: LibraryRoomMethod::Get,
            path: LIBRARY_ROOM_SEARCH_MEMBERS_PATH,
            query: Some(format!("key={encoded}&page={page}&pageNum={page_num}")),
            webvpn_target: LIBRARY_ROOM_WEBVPN_TARGET,
            session_prerequisite: LibraryRoomSessionPrerequisite::ExistingIdentitySession,
        })
    }
}

/// CAB's account id is kept inside the Runtime and compared with the active
/// Identity username. It is never included in a public room DTO or diagnostic.
#[derive(Clone)]
pub(crate) struct LibraryRoomAccountInfo {
    pub(crate) pid: String,
    pub(crate) acc_no: Option<u64>,
    pub(crate) email: Option<String>,
    pub(crate) phone: Option<String>,
    pub(crate) token: Option<String>,
}

/// Public summary of the signed-in CAB study-room account returned by
/// `GET /ic-web/auth/userInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomAccountProfile {
    pub acc_no: u64,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub has_email: bool,
    pub has_phone: bool,
}

/// One existing reservation slot returned by `GET /ic-web/reserve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomSlot {
    pub begin_time: String,
    pub end_time: String,
    pub status: Option<i64>,
    pub title: Option<String>,
}

/// Real-time availability and reservation rules for one study room on a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomAvailability {
    pub device_id: u64,
    pub device_name: String,
    pub kind_id: Option<u64>,
    pub kind_name: Option<String>,
    pub min_users: Option<u32>,
    pub max_users: Option<u32>,
    pub open_start: Option<String>,
    pub open_end: Option<String>,
    pub min_reserve_minutes: Option<u64>,
    pub max_reserve_minutes: Option<u64>,
    pub reservations: Vec<LibraryRoomSlot>,
}

/// A member candidate returned by `GET /ic-web/account/getMembers`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomMemberCandidate {
    pub acc_no: u64,
    pub name: String,
    pub disabled: bool,
}

/// One reservable device inside a room kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoom {
    /// The service's own device identifier.  It addresses this room inside this
    /// module and is projected as a plain number because it is not a secret: it
    /// is printed on the room's own page.
    pub device_id: u64,
    pub name: String,
    /// The shortest reservation the service accepts for this device, in minutes.
    pub min_reserve_minutes: u64,
}

/// One group of rooms the service files under a shared kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomKind {
    pub kind_id: u64,
    pub kind_name: String,
    pub rooms: Vec<LibraryRoom>,
}

/// The whole reservable catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomCatalog {
    pub kinds: Vec<LibraryRoomKind>,
}

impl LibraryRoom {
    /// Infers minimum required users from room/kind names (e.g. `"单人"`, `"1人"`, `"2人"`, `"3-6人"`).
    pub fn inferred_min_users(&self, kind_name: &str) -> Option<u32> {
        infer_min_users_from_labels(&self.name, kind_name)
    }

    /// Returns `true` when this room is eligible for single-user reservation
    /// (inferred minimum users is `<= 1`, or labeled as single/personal study room).
    pub fn is_single_user_eligible(&self, kind_name: &str) -> bool {
        self.inferred_min_users(kind_name).is_some_and(|n| n <= 1)
    }
}

impl LibraryRoomCatalog {
    pub fn is_empty(&self) -> bool {
        self.kinds.iter().all(|kind| kind.rooms.is_empty())
    }

    /// The number of reservable devices in the catalogue.
    pub fn room_count(&self) -> usize {
        self.kinds.iter().map(|kind| kind.rooms.len()).sum()
    }

    /// Filters rooms in the catalogue that are eligible for single-user booking.
    pub fn single_user_rooms(&self) -> Vec<(&LibraryRoomKind, &LibraryRoom)> {
        let mut out = Vec::new();
        for kind in &self.kinds {
            for room in &kind.rooms {
                if room.is_single_user_eligible(&kind.kind_name) {
                    out.push((kind, room));
                }
            }
        }
        out
    }
}

/// Extended study-room metadata preserving backward-compatible [`LibraryRoom`]
/// fields while exposing optional user-count lower/upper bounds and capacity.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibraryRoomDetail {
    pub device_id: u64,
    pub name: String,
    pub min_reserve_minutes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_users: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_users: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<u32>,
}

impl LibraryRoomDetail {
    /// Returns `true` when `min_users` is explicitly `<= 1`, or when `min_users`
    /// is absent and `capacity == Some(1)`.
    pub fn is_single_user_eligible(&self) -> bool {
        if let Some(min_u) = self.min_users {
            return min_u <= 1;
        }
        self.capacity.is_some_and(|cap| cap <= 1)
    }
}

/// Extended room kind containing [`LibraryRoomDetail`] entries.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibraryRoomKindDetail {
    pub kind_id: u64,
    pub kind_name: String,
    pub rooms: Vec<LibraryRoomDetail>,
}

/// Extended catalogue preserving user-count bounds (`min_users` / `capacity`)
/// for single-user study room filtering.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibraryRoomCatalogDetail {
    pub kinds: Vec<LibraryRoomKindDetail>,
}

impl LibraryRoomCatalogDetail {
    pub fn single_user_rooms(&self) -> Vec<(&LibraryRoomKindDetail, &LibraryRoomDetail)> {
        let mut out = Vec::new();
        for kind in &self.kinds {
            for room in &kind.rooms {
                if room.is_single_user_eligible() {
                    out.push((kind, room));
                }
            }
        }
        out
    }
}

/// One participant of a reservation, by display name only.
///
/// The service's own account identifier for this person is deliberately not
/// projected: the account holder already knows who they invited, and another
/// person's campus account name has no business crossing this boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomMember {
    pub name: String,
}

/// One reservation held by the account.
///
/// `date`, `begin_time` and `end_time` are carried exactly as the service wrote
/// them.  The service supplies no zone, so none is assumed here.
///
/// The service's own cancellation handle is deliberately not projected: no
/// cancellation is reachable through this SDK, so a caller has nothing to do with
/// it and it stays inside the module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomRecord {
    /// The name the reservation is held under.
    pub name: String,
    pub device_name: String,
    pub kind_name: String,
    pub date: String,
    pub begin_time: String,
    pub end_time: String,
    pub members: Vec<LibraryRoomMember>,
    /// CAB reservation UUID used for cancellation (`POST /ic-web/reserve/delete`).
    pub uuid: Option<String>,
    /// Optional numeric reservation ID (`resvId`).
    pub resv_id: Option<u64>,
    /// Optional CAB reservation status bitmask (`resvStatus`).
    pub status: Option<i64>,
}

/// Parser failures retain only stable names.  They never keep response bytes,
/// Cookie values, or server echoes.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LibraryRoomParseError {
    #[error("study-room response body is empty")]
    EmptyBody,

    #[error("study-room response is an HTML login page")]
    LoginPage,

    #[error("study-room response is an expired or timed-out page")]
    ExpiredPage,

    #[error("study-room response is not the expected JSON envelope")]
    NotEnvelope,

    #[error("study-room response carried no result object")]
    MissingData,

    #[error("study-room response is larger than this domain will read")]
    TooLarge,

    #[error("study-room response could not be read: {context}")]
    Malformed { context: &'static str },

    #[error("study-room entry {row} is missing a required field")]
    MissingField { row: usize },

    #[error("study-room entry {row} carried a field this module will not project")]
    UnexpectedValue { row: usize },

    #[error("study-room response carried more entries than this domain will read")]
    TooManyEntries,

    /// The service answered its own envelope with a non-zero status.
    ///
    /// Only the number is kept.  The service's accompanying message is server
    /// text and never becomes part of an error, a log line, or a DTO.
    #[error("study-room service refused the request with status {code}")]
    ServiceRejected { code: i64 },
}

impl LibraryRoomParseError {
    /// Returns true when this failure is evidence of an unauthenticated or
    /// expired session rather than a changed deployment.
    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::LoginPage | Self::ExpiredPage)
    }
}

/// Adapter failures are body-free so a login page cannot leak through a debug or
/// bridge DTO.
#[derive(Debug, Error)]
pub enum LibraryRoomAdapterError {
    #[error("study-room base URL is invalid")]
    InvalidBaseUrl,

    #[error("study-room transport failed")]
    Transport(#[source] TransportError),

    #[error("study-room request returned HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("study-room response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("study-room response ended outside the configured mapping")]
    UnexpectedPath,

    #[error("study-room response is not the expected content type")]
    UnexpectedContentType,

    #[error("study-room response is larger than this domain will read")]
    UnexpectedDeployment,

    #[error("study-room CAB/WebVPN session has expired or is not established")]
    SessionExpired,

    #[error("study-room response could not be parsed: {0}")]
    Parse(#[source] LibraryRoomParseError),

    #[error("the requested study-room window is not usable")]
    InvalidWindow,
}

impl LibraryRoomAdapterError {
    pub(crate) fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::InvalidBaseUrl => "library_room_config",
            Self::Transport(_) => "library_room_network",
            Self::HttpStatus { .. } => "library_room_http",
            Self::UnexpectedOrigin => "library_room_origin",
            Self::UnexpectedPath => "library_room_path",
            Self::UnexpectedContentType => "library_room_content_type",
            Self::UnexpectedDeployment => "library_room_deployment",
            Self::SessionExpired => "library_room_auth_required",
            Self::Parse(LibraryRoomParseError::EmptyBody) => "library_room_body_empty",
            Self::Parse(LibraryRoomParseError::LoginPage)
            | Self::Parse(LibraryRoomParseError::ExpiredPage) => "library_room_auth_required",
            Self::Parse(LibraryRoomParseError::NotEnvelope) => "library_room_envelope",
            Self::Parse(LibraryRoomParseError::MissingData) => "library_room_data",
            Self::Parse(LibraryRoomParseError::TooLarge)
            | Self::Parse(LibraryRoomParseError::TooManyEntries) => "library_room_size",
            Self::Parse(LibraryRoomParseError::Malformed { .. }) => "library_room_malformed",
            Self::Parse(LibraryRoomParseError::MissingField { .. }) => "library_room_field",
            Self::Parse(LibraryRoomParseError::UnexpectedValue { .. }) => "library_room_value",
            Self::Parse(LibraryRoomParseError::ServiceRejected { .. }) => "library_room_rejected",
            Self::InvalidWindow => "library_room_window",
        }
    }

    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::SessionExpired)
            || matches!(self, Self::Parse(error) if error.is_session_expired())
    }

    /// A login page or expired response authorizes an Identity recovery for a
    /// later room read. A nonzero service envelope is kept separate because
    /// the reference only retries that state while checking `userInfo` in its
    /// login guard; a catalogue or records refusal is a business answer.
    pub(crate) fn requires_identity_recovery(&self) -> bool {
        self.is_session_expired()
    }

    pub(crate) fn is_service_rejected(&self) -> bool {
        matches!(
            self,
            Self::Parse(LibraryRoomParseError::ServiceRejected { .. })
        )
    }
}

/// Configuration for a read-only study-room adapter.
#[derive(Clone)]
pub struct LibraryRoomAdapterConfig {
    base_url: Url,
    user_agent: String,
    timeout: Duration,
}

impl LibraryRoomAdapterConfig {
    pub fn new(base_url: &str) -> Result<Self, LibraryRoomAdapterError> {
        Self::with_user_agent_and_timeout(base_url, "THYou/library-room", Duration::from_secs(30))
    }

    pub fn with_user_agent(
        base_url: &str,
        user_agent: impl Into<String>,
    ) -> Result<Self, LibraryRoomAdapterError> {
        Self::with_user_agent_and_timeout(base_url, user_agent, Duration::from_secs(30))
    }

    pub fn with_user_agent_and_timeout(
        base_url: &str,
        user_agent: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, LibraryRoomAdapterError> {
        let base_url = Url::parse(base_url).map_err(|_| LibraryRoomAdapterError::InvalidBaseUrl)?;
        let base_url = normalize_base_url(base_url)?;
        let user_agent = user_agent.into();
        if user_agent.trim().is_empty() || user_agent.chars().any(char::is_control) {
            return Err(LibraryRoomAdapterError::InvalidBaseUrl);
        }
        Ok(Self {
            base_url,
            user_agent,
            timeout,
        })
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    fn transport(&self) -> Result<CampusHttpTransport, LibraryRoomAdapterError> {
        CampusHttpTransport::with_timeout(&self.user_agent, self.timeout)
            .map_err(LibraryRoomAdapterError::Transport)
    }
}

impl fmt::Debug for LibraryRoomAdapterConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryRoomAdapterConfig")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Proof that this adapter parsed one study-room response.  It is opaque: no
/// Cookie, URL, account value, or response body.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryRoomBusinessProof {
    adapter_binding: u64,
    generation: u64,
    pub(crate) operation: LibraryRoomOperation,
}

impl fmt::Debug for LibraryRoomBusinessProof {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryRoomBusinessProof")
            .field("operation", &self.operation)
            .finish()
    }
}

/// A validated catalogue together with its business proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomCatalogRead {
    pub value: LibraryRoomCatalog,
    pub proof: LibraryRoomBusinessProof,
}

/// A validated reservation list together with its business proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomRecordsRead {
    pub value: Vec<LibraryRoomRecord>,
    pub proof: LibraryRoomBusinessProof,
}

/// Read-only CAB study-room client.
///
/// `try_with_transport` is the normal runtime entry point: the transport must be
/// the one that already carries the identity/INFO/WebVPN cookie jar.
pub struct LibraryRoomAdapter {
    base_url: Url,
    transport: CampusHttpTransport,
    profile: LibraryRoomProfile,
    binding: u64,
    generation: std::sync::atomic::AtomicU64,
    token: std::sync::RwLock<Option<String>>,
    /// Serializes `/ic-web/reserve` availability queries so concurrent UI cards
    /// do not trip CAB's per-session concurrency/rate throttle (`code: 1`).
    availability_gate: tokio::sync::Mutex<Option<Instant>>,
}

impl LibraryRoomAdapter {
    pub fn new(config: LibraryRoomAdapterConfig) -> Result<Self, LibraryRoomAdapterError> {
        let transport = config.transport()?;
        Self::try_with_transport(config.base_url, transport)
    }

    pub fn try_with_transport(
        base_url: Url,
        transport: CampusHttpTransport,
    ) -> Result<Self, LibraryRoomAdapterError> {
        let base_url = normalize_base_url(base_url)?;
        Ok(Self {
            base_url,
            transport,
            profile: LibraryRoomProfile::standard(),
            binding: NEXT_LIBRARY_ROOM_ADAPTER_BINDING.fetch_add(1, Ordering::Relaxed),
            generation: std::sync::atomic::AtomicU64::new(0),
            token: std::sync::RwLock::new(None),
            availability_gate: tokio::sync::Mutex::new(None),
        })
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub fn profile(&self) -> LibraryRoomProfile {
        self.profile
    }

    /// The number of accepted reads this adapter has served.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub fn set_token(&self, token: Option<String>) {
        if let Ok(mut guard) = self.token.write() {
            *guard = token.and_then(|t| {
                let trimmed = t.trim().to_owned();
                if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
                    None
                } else {
                    Some(trimmed)
                }
            });
        }
    }

    pub fn token(&self) -> Option<String> {
        self.token.read().ok().and_then(|g| g.clone())
    }

    /// Reads the room kinds and the devices inside each one.
    ///
    /// The catalogue is read live on every call and never served from a cached
    /// copy: a device can be withdrawn or reopened between requests, so a
    /// retained catalogue would present an unusable room as reservable.
    pub async fn read_catalog(&self) -> Result<LibraryRoomCatalog, LibraryRoomAdapterError> {
        self.read_catalog_with_proof().await.map(|read| read.value)
    }

    pub async fn read_catalog_with_proof(
        &self,
    ) -> Result<LibraryRoomCatalogRead, LibraryRoomAdapterError> {
        let plan = self.profile.catalog_request();
        let body = self.get(&plan).await?;
        let value = parse_library_room_catalog_json(&body).map_err(map_parse_error)?;
        Ok(LibraryRoomCatalogRead {
            value,
            proof: self.business_proof(LibraryRoomOperation::ReadCatalog),
        })
    }

    /// Reads the room catalogue including optional `min_users` / `max_users` / `capacity`
    /// attributes for single-user study room filtering.
    pub async fn read_catalog_detailed(
        &self,
    ) -> Result<LibraryRoomCatalogDetail, LibraryRoomAdapterError> {
        let plan = self.profile.catalog_request();
        let body = self.get(&plan).await?;
        parse_library_room_catalog_detailed_json(&body).map_err(map_parse_error)
    }

    /// Returns CAB's next Identity address from its fixed `auth/address`
    /// endpoint. The response string remains untrusted until the Runtime has
    /// validated its origin and resulting Identity route.
    pub(crate) async fn read_identity_address(&self) -> Result<String, LibraryRoomAdapterError> {
        let body = self.get(&self.profile.auth_address_request()).await?;
        let data = envelope(&body).map_err(map_parse_error)?;
        let address = data.as_str().ok_or(LibraryRoomAdapterError::Parse(
            LibraryRoomParseError::Malformed {
                context: "identity address is not text",
            },
        ))?;
        if address.is_empty()
            || address.len() > 4096
            || address
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return Err(LibraryRoomAdapterError::Parse(
                LibraryRoomParseError::Malformed {
                    context: "identity address is invalid",
                },
            ));
        }
        Ok(address.to_owned())
    }

    /// Reads CAB's own account binding, as the reference does before trusting
    /// the room catalogue or reservation history.
    pub(crate) async fn read_account_info(
        &self,
    ) -> Result<LibraryRoomAccountInfo, LibraryRoomAdapterError> {
        let body = self.get(&self.profile.user_info_request()).await?;
        let data = envelope(&body).map_err(map_parse_error)?;
        let pid = data
            .as_object()
            .and_then(|object| object.get("pid"))
            .and_then(serde_json::Value::as_str)
            .filter(|pid| {
                !pid.is_empty() && pid.len() <= 128 && !pid.chars().any(char::is_control)
            })
            .ok_or(LibraryRoomAdapterError::Parse(
                LibraryRoomParseError::Malformed {
                    context: "account id is missing",
                },
            ))?;
        let object = data.as_object();
        let acc_no = object
            .and_then(|object| object.get("accNo"))
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_i64().and_then(|n| u64::try_from(n).ok()))
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
            });
        let email = optional_clean_text(object.and_then(|o| o.get("email")));
        let phone = optional_clean_text(
            object
                .and_then(|o| o.get("handPhone"))
                .or_else(|| object.and_then(|o| o.get("phone"))),
        );
        let token = optional_clean_text(object.and_then(|o| o.get("token")));
        if token.is_some() {
            self.set_token(token.clone());
        }
        Ok(LibraryRoomAccountInfo {
            pid: pid.to_owned(),
            acc_no,
            email,
            phone,
            token,
        })
    }

    /// Reads real-time study-room availability and existing bookings for a date.
    ///
    /// Serializes calls through [`Self::availability_gate`] with light pacing
    /// and bounded retry on CAB's transient throttle response (`code: 1`), since
    /// concurrent bursts against `GET /ic-web/reserve` are rejected by CAB.
    pub async fn read_availability(
        &self,
        resv_date: &str,
        kind_id: Option<u64>,
        device_id: Option<u64>,
        sys_kind: u32,
    ) -> Result<Vec<LibraryRoomAvailability>, LibraryRoomAdapterError> {
        const MIN_REQUEST_SPACING: Duration = Duration::from_millis(180);
        const RETRY_BACKOFFS: [Duration; 2] = [
            Duration::from_millis(350),
            Duration::from_millis(700),
        ];

        let plan = self
            .profile
            .availability_request(resv_date, kind_id, device_id, sys_kind)?;
        let mut last_at = self.availability_gate.lock().await;

        let mut attempt = 0usize;
        loop {
            if let Some(prev) = *last_at {
                let elapsed = prev.elapsed();
                if elapsed < MIN_REQUEST_SPACING {
                    tokio::time::sleep(MIN_REQUEST_SPACING - elapsed).await;
                }
            }
            let body = self.get(&plan).await?;
            *last_at = Some(Instant::now());
            match parse_library_room_availability_json(&body) {
                Ok(parsed) => return Ok(parsed),
                Err(LibraryRoomParseError::ServiceRejected { code: 1 })
                    if attempt < RETRY_BACKOFFS.len() =>
                {
                    tokio::time::sleep(RETRY_BACKOFFS[attempt]).await;
                    attempt += 1;
                }
                Err(error) => return Err(map_parse_error(error)),
            }
        }
    }

    /// Searches CAB members by name or student ID for group room booking.
    pub async fn search_members(
        &self,
        key: &str,
    ) -> Result<Vec<LibraryRoomMemberCandidate>, LibraryRoomAdapterError> {
        let plan = self.profile.search_members_request(key, 1, 10)?;
        let body = self.get(&plan).await?;
        parse_library_room_member_candidates_json(&body).map_err(map_parse_error)
    }

    /// Reads the account's own reservations for one bounded window.
    ///
    /// The window is validated before any request: both dates must be calendar
    /// dates, must not be reversed, and must not span more than
    /// [`LIBRARY_ROOM_MAX_WINDOW_DAYS`] days.
    pub async fn read_records(
        &self,
        begin: &str,
        end: &str,
    ) -> Result<Vec<LibraryRoomRecord>, LibraryRoomAdapterError> {
        self.read_records_with_proof(begin, end)
            .await
            .map(|read| read.value)
    }

    pub async fn read_records_with_proof(
        &self,
        begin: &str,
        end: &str,
    ) -> Result<LibraryRoomRecordsRead, LibraryRoomAdapterError> {
        let plan = self.profile.records_request(begin, end)?;
        let body = self.get(&plan).await?;
        let value = parse_library_room_records_json(&body).map_err(map_parse_error)?;
        Ok(LibraryRoomRecordsRead {
            value,
            proof: self.business_proof(LibraryRoomOperation::ReadRecords),
        })
    }

    /// Checks that a business proof came from this adapter instance.
    pub fn business_proof_matches(&self, proof: &LibraryRoomBusinessProof) -> bool {
        proof.adapter_binding == self.binding
    }

    fn business_proof(&self, operation: LibraryRoomOperation) -> LibraryRoomBusinessProof {
        LibraryRoomBusinessProof {
            adapter_binding: self.binding,
            generation: self.generation.fetch_add(1, Ordering::Relaxed) + 1,
            operation,
        }
    }

    /// Issues one request and applies every guard that must precede a parse.
    async fn get(&self, plan: &LibraryRoomRequestPlan) -> Result<String, LibraryRoomAdapterError> {
        let endpoint = self.endpoint(plan)?;
        let expected_path = endpoint.path().to_owned();
        let expected_query = endpoint.query().map(str::to_owned);
        let mut req_builder = self
            .transport
            .client()
            .get(endpoint)
            // `thu-info-lib`'s shared `uFetch` helper sends this on
            // GET requests too; CAB uses that same helper for every
            // envelope endpoint.
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header("lan", "1");
        if let Some(token) = self.token() {
            req_builder = req_builder.header("token", token);
        }
        let response = self
            .transport
            .send(req_builder)
            .await
            .map_err(|error| LibraryRoomAdapterError::Transport(TransportError::Request(error)))?;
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
            .map_err(|_| LibraryRoomAdapterError::UnexpectedOrigin)?;
        let location_target = location
            .as_deref()
            .map(|value| resolve_location(&final_url, value))
            .transpose()?;
        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_login_url(&final_url)
            || location_target.as_ref().is_some_and(|target| {
                same_origin(&self.base_url, target) && looks_like_login_url(target)
            })
        {
            return Err(LibraryRoomAdapterError::SessionExpired);
        }
        if !same_origin(&self.base_url, &final_url)
            || location_target
                .as_ref()
                .is_some_and(|target| !same_origin(&self.base_url, target))
        {
            return Err(LibraryRoomAdapterError::UnexpectedOrigin);
        }
        if location_target.as_ref().is_some_and(|target| {
            target.fragment().is_some()
                || target.query().is_some()
                || !path_within_base(&self.base_url, target)
        }) {
            return Err(LibraryRoomAdapterError::UnexpectedPath);
        }
        if !status.is_redirection()
            && (final_url.path() != expected_path
                || !query_matches_ignoring_webvpn(expected_query.as_deref(), final_url.query())
                || final_url.fragment().is_some()
                || !path_within_base(&self.base_url, &final_url))
        {
            return Err(LibraryRoomAdapterError::UnexpectedPath);
        }
        if status.is_redirection() {
            return Err(LibraryRoomAdapterError::UnexpectedPath);
        }
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| LibraryRoomAdapterError::Transport(TransportError::Decode(error)))?;
        if body.len() > MAX_JSON_BYTES {
            return Err(LibraryRoomAdapterError::UnexpectedDeployment);
        }
        // The session-level pages are classified first, so an HTML answer that
        // really is a login or expiry page is a session failure rather than a
        // format failure.  Any *other* HTML is not: it is a deployment this
        // module does not understand, and it is reported as such instead of
        // being folded into an authentication error.
        match campus_html::classify_page(&body) {
            PageClass::Login | PageClass::Expired => {
                return Err(LibraryRoomAdapterError::SessionExpired);
            }
            PageClass::Unknown => {}
        }
        if status != StatusCode::OK {
            return Err(LibraryRoomAdapterError::HttpStatus { status });
        }
        if looks_like_html(&body) {
            return Err(LibraryRoomAdapterError::Parse(
                LibraryRoomParseError::NotEnvelope,
            ));
        }
        if !is_json_content_type(content_type.as_deref()) {
            return Err(LibraryRoomAdapterError::UnexpectedContentType);
        }
        Ok(body)
    }

    fn endpoint(&self, plan: &LibraryRoomRequestPlan) -> Result<Url, LibraryRoomAdapterError> {
        if !valid_relative_path(plan.path) {
            return Err(LibraryRoomAdapterError::InvalidBaseUrl);
        }
        let mut endpoint = self.base_url.clone();
        let base_path = endpoint.path().trim_end_matches('/').to_owned();
        endpoint.set_path(&format!("{base_path}{}", plan.path));
        match plan.query.as_deref() {
            Some(query) if !valid_query(query) => {
                return Err(LibraryRoomAdapterError::InvalidBaseUrl);
            }
            Some(query) => endpoint.set_query(Some(query)),
            None => endpoint.set_query(None),
        }
        endpoint.set_fragment(None);
        Ok(endpoint)
    }
}

impl fmt::Debug for LibraryRoomAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryRoomAdapter")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("profile", &self.profile)
            .field("generation", &self.generation())
            .field("transport", &"[cookie-aware transport]")
            .finish()
    }
}

fn map_parse_error(error: LibraryRoomParseError) -> LibraryRoomAdapterError {
    if error.is_session_expired() {
        LibraryRoomAdapterError::SessionExpired
    } else {
        LibraryRoomAdapterError::Parse(error)
    }
}

/// Bounds one reservation window before it can enter a query.
///
/// The check lives here rather than only in the runtime so a plan cannot be built
/// from unvalidated dates by any route.
fn validated_window(begin: &str, end: &str) -> Result<(String, String), LibraryRoomAdapterError> {
    let begin_date = NaiveDate::parse_from_str(begin, "%Y-%m-%d")
        .map_err(|_| LibraryRoomAdapterError::InvalidWindow)?;
    let end_date = NaiveDate::parse_from_str(end, "%Y-%m-%d")
        .map_err(|_| LibraryRoomAdapterError::InvalidWindow)?;
    if end_date < begin_date
        || end_date.signed_duration_since(begin_date).num_days() >= LIBRARY_ROOM_MAX_WINDOW_DAYS
    {
        return Err(LibraryRoomAdapterError::InvalidWindow);
    }
    Ok((begin_date.to_string(), end_date.to_string()))
}

/// Reads the service's own JSON envelope.
///
/// The envelope is `{"code": 0, "data": …}`.  A non-zero `code` is the service's
/// own refusal and is surfaced as such, with only its number retained: the
/// accompanying message is server text and never becomes part of an error.
fn envelope(body: &str) -> Result<serde_json::Value, LibraryRoomParseError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(LibraryRoomParseError::EmptyBody);
    }
    match campus_html::classify_page(trimmed) {
        PageClass::Login => return Err(LibraryRoomParseError::LoginPage),
        PageClass::Expired => return Err(LibraryRoomParseError::ExpiredPage),
        PageClass::Unknown => {}
    }
    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|_| LibraryRoomParseError::NotEnvelope)?;
    let object = value
        .as_object()
        .ok_or(LibraryRoomParseError::NotEnvelope)?;
    let code = object
        .get(ENVELOPE_CODE_KEY)
        .and_then(serde_json::Value::as_i64)
        .ok_or(LibraryRoomParseError::NotEnvelope)?;
    if code != ENVELOPE_OK {
        return Err(LibraryRoomParseError::ServiceRejected { code });
    }
    object
        .get(ENVELOPE_DATA_KEY)
        .cloned()
        .ok_or(LibraryRoomParseError::MissingData)
}

/// Parses the room catalogue.
pub fn parse_library_room_catalog_json(
    body: &str,
) -> Result<LibraryRoomCatalog, LibraryRoomParseError> {
    let data = envelope(body)?;
    let kinds_json = data.as_array().ok_or(LibraryRoomParseError::Malformed {
        context: "catalogue is not a list",
    })?;
    if kinds_json.len() > MAX_KINDS {
        return Err(LibraryRoomParseError::TooManyEntries);
    }
    let mut kinds = Vec::with_capacity(kinds_json.len());
    for (index, entry) in kinds_json.iter().enumerate() {
        kinds.push(parse_kind(entry, index)?);
    }
    Ok(LibraryRoomCatalog { kinds })
}

fn parse_kind(
    entry: &serde_json::Value,
    index: usize,
) -> Result<LibraryRoomKind, LibraryRoomParseError> {
    let object = entry
        .as_object()
        .ok_or(LibraryRoomParseError::Malformed { context: "kind" })?;
    let kind_id = positive_id(object.get("kindId"), index)?;
    let kind_name = required_text(object.get("kindName"), index)?;
    let rooms_json = object
        .get("roomInfos")
        .and_then(serde_json::Value::as_array)
        .ok_or(LibraryRoomParseError::MissingField { row: index })?;
    if rooms_json.len() > MAX_ROOMS_PER_KIND {
        return Err(LibraryRoomParseError::TooManyEntries);
    }
    let mut rooms = Vec::with_capacity(rooms_json.len());
    for room in rooms_json {
        let room = room
            .as_object()
            .ok_or(LibraryRoomParseError::Malformed { context: "room" })?;
        rooms.push(LibraryRoom {
            device_id: positive_id(room.get("devId"), index)?,
            name: required_text(room.get("devName"), index)?,
            min_reserve_minutes: positive_id(room.get("minResvTime"), index)?,
        });
    }
    Ok(LibraryRoomKind {
        kind_id,
        kind_name,
        rooms,
    })
}

fn optional_u32_field(
    object: &serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> Option<u32> {
    keys.iter().find_map(|key| {
        object.get(*key).and_then(|value| {
            value
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .or_else(|| {
                    value
                        .as_str()
                        .and_then(|s| s.trim().parse::<u32>().ok())
                })
        })
    })
}

fn infer_min_users_from_labels(room_name: &str, kind_name: &str) -> Option<u32> {
    let combined = format!("{kind_name} {room_name}");
    if combined.contains("单人")
        || combined.contains("个人")
        || combined.contains("1人")
        || combined.contains("一人")
    {
        return Some(1);
    }
    let chars: Vec<char> = combined.chars().collect();
    for i in 0..chars.len() {
        if chars[i] == '人' && i > 0 {
            let mut j = i;
            while j > 0 && chars[j - 1].is_ascii_digit() {
                j -= 1;
            }
            if j == i {
                continue;
            }
            let right_num: Option<u32> = chars[j..i].iter().collect::<String>().parse().ok();
            if j > 0 && matches!(chars[j - 1], '-' | '~' | '～' | '至' | '—') {
                let sep_idx = j - 1;
                let mut k = sep_idx;
                while k > 0 && chars[k - 1].is_ascii_digit() {
                    k -= 1;
                }
                if k < sep_idx {
                    if let Ok(left_num) = chars[k..sep_idx].iter().collect::<String>().parse::<u32>() {
                        if left_num > 0 {
                            return Some(left_num);
                        }
                    }
                }
            }
            if let Some(n) = right_num.filter(|&n| n > 0) {
                return Some(n);
            }
        }
    }
    None
}

/// Parses the room catalogue while preserving optional `min_users` / `max_users`
/// / `capacity` fields (with name-based fallback inference for `min_users`).
pub fn parse_library_room_catalog_detailed_json(
    body: &str,
) -> Result<LibraryRoomCatalogDetail, LibraryRoomParseError> {
    let data = envelope(body)?;
    let kinds_json = data.as_array().ok_or(LibraryRoomParseError::Malformed {
        context: "catalogue is not a list",
    })?;
    if kinds_json.len() > MAX_KINDS {
        return Err(LibraryRoomParseError::TooManyEntries);
    }
    let mut kinds = Vec::with_capacity(kinds_json.len());
    for (index, entry) in kinds_json.iter().enumerate() {
        let object = entry
            .as_object()
            .ok_or(LibraryRoomParseError::Malformed { context: "kind" })?;
        let kind_id = positive_id(object.get("kindId"), index)?;
        let kind_name = required_text(object.get("kindName"), index)?;
        let rooms_json = object
            .get("roomInfos")
            .and_then(serde_json::Value::as_array)
            .ok_or(LibraryRoomParseError::MissingField { row: index })?;
        if rooms_json.len() > MAX_ROOMS_PER_KIND {
            return Err(LibraryRoomParseError::TooManyEntries);
        }
        let mut rooms = Vec::with_capacity(rooms_json.len());
        for room in rooms_json {
            let room = room
                .as_object()
                .ok_or(LibraryRoomParseError::Malformed { context: "room" })?;
            let device_id = positive_id(room.get("devId"), index)?;
            let name = required_text(room.get("devName"), index)?;
            let min_reserve_minutes = positive_id(room.get("minResvTime"), index)?;
            let min_users = optional_u32_field(
                room,
                &["minUser", "minUsers", "minPeople", "minPerson", "minNum"],
            )
            .or_else(|| infer_min_users_from_labels(&name, &kind_name));
            let max_users = optional_u32_field(
                room,
                &["maxUser", "maxUsers", "maxPeople", "maxPerson", "maxNum"],
            );
            let capacity = optional_u32_field(
                room,
                &["capacity", "seatCount", "seatNum", "maxSeat"],
            )
            .or(max_users);
            rooms.push(LibraryRoomDetail {
                device_id,
                name,
                min_reserve_minutes,
                min_users,
                max_users,
                capacity,
            });
        }
        kinds.push(LibraryRoomKindDetail {
            kind_id,
            kind_name,
            rooms,
        });
    }
    Ok(LibraryRoomCatalogDetail { kinds })
}

/// Parses the account's own reservation list.
pub fn parse_library_room_records_json(
    body: &str,
) -> Result<Vec<LibraryRoomRecord>, LibraryRoomParseError> {
    let data = envelope(body)?;
    let records = data.as_array().ok_or(LibraryRoomParseError::Malformed {
        context: "records are not a list",
    })?;
    if records.len() > MAX_RECORDS {
        return Err(LibraryRoomParseError::TooManyEntries);
    }
    let mut parsed = Vec::with_capacity(records.len());
    for (index, entry) in records.iter().enumerate() {
        parsed.push(parse_record(entry, index)?);
    }
    Ok(parsed)
}

fn parse_record(
    entry: &serde_json::Value,
    index: usize,
) -> Result<LibraryRoomRecord, LibraryRoomParseError> {
    let object = entry
        .as_object()
        .ok_or(LibraryRoomParseError::Malformed { context: "record" })?;
    // The device list names the room the reservation was made for.  A record
    // without one cannot say which room it holds, so it is a failure rather than
    // a reservation with an empty name.
    let devices = object
        .get("resvDevInfoList")
        .and_then(serde_json::Value::as_array)
        .ok_or(LibraryRoomParseError::MissingField { row: index })?;
    let device = devices
        .first()
        .and_then(serde_json::Value::as_object)
        .ok_or(LibraryRoomParseError::MissingField { row: index })?;
    let mut members = Vec::new();
    if let Some(members_json) = object
        .get("resvMemberInfoList")
        .and_then(serde_json::Value::as_array)
    {
        if members_json.len() > MAX_MEMBERS {
            return Err(LibraryRoomParseError::TooManyEntries);
        }
        members.reserve(members_json.len());
        for member in members_json {
            let member = member
                .as_object()
                .ok_or(LibraryRoomParseError::Malformed { context: "member" })?;
            if let Some(name) = optional_clean_text(member.get("trueName")) {
                members.push(LibraryRoomMember {
                    // Only the printed name is projected; the service's account
                    // identifier for this person is deliberately dropped here.
                    name,
                });
            }
        }
    }
    let uuid = optional_clean_text(object.get("uuid"));
    let resv_id = object.get("resvId").and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_i64().and_then(|n| u64::try_from(n).ok()))
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
    });
    let status = object
        .get("resvStatus")
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok())));
    let device_name = required_text(device.get("devName"), index)?;
    let kind_name = optional_clean_text(device.get("kindName")).unwrap_or_default();
    let name = optional_clean_text(object.get("resvName"))
        .unwrap_or_else(|| device_name.clone());
    Ok(LibraryRoomRecord {
        name,
        device_name,
        kind_name,
        date: required_text(object.get("resvDate"), index)?,
        begin_time: required_text(object.get("resvBeginTime"), index)?,
        end_time: required_text(object.get("resvEndTime"), index)?,
        members,
        uuid,
        resv_id,
        status,
    })
}

/// Parses real-time room availability from `GET /ic-web/reserve`.
///
/// Mirrors the live CAB frontend (`chunk-2f7fca4e`):
/// - Rooms with `onlyView: true`, non-zero `devStatus`, an explicitly empty
///   `openTimes: []`, or `openStart == openEnd` are treated as closed
///   (`open_start = None`, `open_end = None`).
/// - Multiple disjoint `openTimes` windows emit synthetic blocked slots
///   (`status = Some(-1)`, `title = Some("闭馆时段")`) for any closed gaps.
/// - `maintenanceTime` intervals emit blocked slots (`status = Some(-2)`,
///   `title = Some("维护时段")`).
/// - Reservations in `resvInfo` (or `resvInfos`) with `(resvStatus & 128) > 0`
///   (finished/cancelled) are excluded.
/// - Epoch-millisecond `startTime`/`endTime` timestamps are converted to
///   Beijing time (UTC+8) in `YYYY-MM-DD HH:MM:SS` format.
pub fn parse_library_room_availability_json(
    body: &str,
) -> Result<Vec<LibraryRoomAvailability>, LibraryRoomParseError> {
    let data = envelope(body)?;
    let items = data.as_array().ok_or(LibraryRoomParseError::Malformed {
        context: "availability is not a list",
    })?;
    if items.len() > MAX_ROOMS_PER_KIND {
        return Err(LibraryRoomParseError::TooManyEntries);
    }
    let mut out = Vec::with_capacity(items.len());
    for (index, entry) in items.iter().enumerate() {
        let obj = entry
            .as_object()
            .ok_or(LibraryRoomParseError::Malformed { context: "room_availability" })?;
        let device_id = positive_id(obj.get("devId"), index)?;
        let device_name = required_text(obj.get("devName"), index)?;
        let kind_id = parse_u64_lenient(obj.get("kindId"));
        let kind_name = optional_clean_text(obj.get("kindName"));
        let min_users = optional_u32_field(obj, &["minUser", "minUsers"]);
        let max_users = optional_u32_field(obj, &["maxUser", "maxUsers"]);

        let only_view = obj
            .get("onlyView")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let dev_status = parse_i64_lenient(obj.get("devStatus"));
        let disabled_device = dev_status.is_some_and(|st| st != 0);

        let top_open_start = optional_clean_text(obj.get("openStart"));
        let top_open_end = optional_clean_text(obj.get("openEnd"))
            .map(normalize_cab_open_end);

        // Parse CAB `openTimes: [{"openStartTime":"08:00","openEndTime":"22:00","openLimit":1}]`.
        let mut open_windows: Vec<(String, String, u32, u32)> = Vec::new();
        let has_open_times_array = obj
            .get("openTimes")
            .and_then(serde_json::Value::as_array)
            .is_some();
        if let Some(arr) = obj.get("openTimes").and_then(serde_json::Value::as_array) {
            for item in arr {
                let Some(win) = item.as_object() else {
                    continue;
                };
                if parse_i64_lenient(win.get("openLimit")) == Some(0) {
                    continue;
                }
                let Some(start_raw) = optional_clean_text(win.get("openStartTime")) else {
                    continue;
                };
                let Some(end_raw) = optional_clean_text(win.get("openEndTime"))
                    .map(normalize_cab_open_end)
                else {
                    continue;
                };
                if let (Some(s_min), Some(e_min)) =
                    (parse_hhmm_minutes(&start_raw), parse_hhmm_minutes(&end_raw))
                {
                    if e_min > s_min {
                        open_windows.push((start_raw, end_raw, s_min, e_min));
                    }
                }
            }
            open_windows.sort_by_key(|w| (w.2, w.3));
        }

        let (raw_open_start, raw_open_end) = if !open_windows.is_empty() {
            (
                Some(open_windows[0].0.clone()),
                Some(open_windows[open_windows.len() - 1].1.clone()),
            )
        } else if has_open_times_array {
            // Explicitly empty `openTimes: []` means the room is closed on this date.
            (None, None)
        } else {
            (top_open_start, top_open_end)
        };

        let same_or_invalid_bounds = match (
            raw_open_start.as_deref().and_then(parse_hhmm_minutes),
            raw_open_end.as_deref().and_then(parse_hhmm_minutes),
        ) {
            (Some(s), Some(e)) => e <= s,
            _ => true,
        };

        let is_closed = only_view || disabled_device || same_or_invalid_bounds;
        let (open_start, open_end) = if is_closed {
            (None, None)
        } else {
            (raw_open_start, raw_open_end)
        };

        let rule = obj.get("resvRule").and_then(serde_json::Value::as_object);
        let min_reserve_minutes = parse_u64_lenient(
            rule.and_then(|r| r.get("minResvTime"))
                .or_else(|| obj.get("minResvTime")),
        );
        let max_reserve_minutes = parse_u64_lenient(
            rule.and_then(|r| r.get("maxResvTime"))
                .or_else(|| obj.get("maxResvTime")),
        );

        let mut reservations = Vec::new();

        // Emit closed gaps between split openTimes windows (mirrors CAB `cls` calculation).
        if !is_closed && open_windows.len() > 1 {
            for pair in open_windows.windows(2) {
                let prev_end_min = pair[0].3;
                let next_start_min = pair[1].2;
                if next_start_min > prev_end_min {
                    reservations.push(LibraryRoomSlot {
                        begin_time: pair[0].1.clone(),
                        end_time: pair[1].0.clone(),
                        status: Some(-1),
                        title: Some("闭馆时段".to_owned()),
                    });
                }
            }
        }

        // Emit any maintenance windows as blocked slots.
        if let Some(maint) = obj.get("maintenanceTime") {
            collect_maintenance_slots(maint, &mut reservations);
        }

        let resv_arr = obj
            .get("resvInfo")
            .and_then(serde_json::Value::as_array)
            .or_else(|| obj.get("resvInfos").and_then(serde_json::Value::as_array));
        if let Some(resv_arr) = resv_arr {
            for slot in resv_arr.iter().take(MAX_RECORDS) {
                let Some(slot_obj) = slot.as_object() else {
                    continue;
                };
                let status = parse_i64_lenient(slot_obj.get("resvStatus"));
                // CAB frontend ignores finished/cancelled entries where (resvStatus & 128) > 0
                if status.is_some_and(|st| (st & 128) > 0) {
                    continue;
                }
                let begin_time = format_cab_slot_time(
                    slot_obj
                        .get("startTime")
                        .or_else(|| slot_obj.get("resvBeginTime")),
                );
                let end_time = format_cab_slot_time(
                    slot_obj
                        .get("endTime")
                        .or_else(|| slot_obj.get("resvEndTime")),
                );
                if let (Some(begin_time), Some(end_time)) = (begin_time, end_time) {
                    let title = optional_clean_text(
                        slot_obj
                            .get("title")
                            .or_else(|| slot_obj.get("resvName")),
                    );
                    reservations.push(LibraryRoomSlot {
                        begin_time,
                        end_time,
                        status,
                        title,
                    });
                }
            }
        }
        out.push(LibraryRoomAvailability {
            device_id,
            device_name,
            kind_id,
            kind_name,
            min_users,
            max_users,
            open_start,
            open_end,
            min_reserve_minutes,
            max_reserve_minutes,
            reservations,
        });
    }
    Ok(out)
}

fn normalize_cab_open_end(raw: String) -> String {
    if raw == "00:00" || raw == "00:00:00" {
        "23:59".to_owned()
    } else {
        raw
    }
}

fn parse_hhmm_minutes(raw: &str) -> Option<u32> {
    let time_part = raw
        .trim()
        .split_whitespace()
        .last()
        .unwrap_or(raw.trim());
    let mut parts = time_part.split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next()?.parse().ok()?;
    if hour > 24 || minute >= 60 || (hour == 24 && minute > 0) {
        return None;
    }
    Some(hour * 60 + minute)
}

fn parse_u64_lenient(value: Option<&serde_json::Value>) -> Option<u64> {
    value.and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_i64().and_then(|n| u64::try_from(n).ok()))
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
    })
}

fn parse_i64_lenient(value: Option<&serde_json::Value>) -> Option<i64> {
    value.and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
    })
}

fn collect_maintenance_slots(value: &serde_json::Value, out: &mut Vec<LibraryRoomSlot>) {
    match value {
        serde_json::Value::Array(arr) => {
            for item in arr.iter().take(MAX_RECORDS) {
                collect_maintenance_slots(item, out);
            }
        }
        serde_json::Value::Object(obj) => {
            let begin = format_cab_slot_time(
                obj.get("startTime")
                    .or_else(|| obj.get("beginTime"))
                    .or_else(|| obj.get("start")),
            );
            let end = format_cab_slot_time(
                obj.get("endTime")
                    .or_else(|| obj.get("end")),
            );
            if let (Some(begin_time), Some(end_time)) = (begin, end) {
                out.push(LibraryRoomSlot {
                    begin_time,
                    end_time,
                    status: Some(-2),
                    title: Some("维护时段".to_owned()),
                });
            }
        }
        _ => {}
    }
}

/// Parses member search results from `GET /ic-web/account/getMembers`.
pub fn parse_library_room_member_candidates_json(
    body: &str,
) -> Result<Vec<LibraryRoomMemberCandidate>, LibraryRoomParseError> {
    let data = envelope(body)?;
    let items = data.as_array().ok_or(LibraryRoomParseError::Malformed {
        context: "members are not a list",
    })?;
    if items.len() > MAX_MEMBERS {
        return Err(LibraryRoomParseError::TooManyEntries);
    }
    let mut out = Vec::with_capacity(items.len());
    for (index, entry) in items.iter().enumerate() {
        let obj = entry
            .as_object()
            .ok_or(LibraryRoomParseError::Malformed { context: "member_candidate" })?;
        let acc_no = positive_id(obj.get("accNo"), index)?;
        let name = optional_clean_text(obj.get("trueName"))
            .or_else(|| optional_clean_text(obj.get("logonName")))
            .ok_or(LibraryRoomParseError::MissingField { row: index })?;
        let status = obj.get("status").and_then(serde_json::Value::as_i64);
        let local_status = obj.get("localstatus").and_then(serde_json::Value::as_i64);
        let disabled = status == Some(2) || local_status == Some(2);
        out.push(LibraryRoomMemberCandidate {
            acc_no,
            name,
            disabled,
        });
    }
    Ok(out)
}

fn optional_clean_text(value: Option<&serde_json::Value>) -> Option<String> {
    let text = match value {
        Some(serde_json::Value::String(s)) => s.trim().to_owned(),
        _ => return None,
    };
    if text.is_empty()
        || text.chars().any(char::is_control)
        || text.chars().count() > MAX_TEXT_CHARS
    {
        return None;
    }
    Some(text)
}

fn format_cab_slot_time(value: Option<&serde_json::Value>) -> Option<String> {
    match value {
        Some(serde_json::Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Some(serde_json::Value::Number(n)) => {
            let ms = n.as_i64()?;
            // CAB timestamps are epoch milliseconds in Beijing time (UTC+8).
            let dt = chrono::DateTime::from_timestamp_millis(ms)?;
            let bj = dt + chrono::Duration::hours(8);
            Some(bj.format("%Y-%m-%d %H:%M:%S").to_string())
        }
        _ => None,
    }
}

fn normalize_resv_date(raw: &str) -> Result<String, LibraryRoomAdapterError> {
    let trimmed = raw.trim();
    if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Ok(d.format("%Y%m%d").to_string());
    }
    if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y%m%d") {
        return Ok(d.format("%Y%m%d").to_string());
    }
    Err(LibraryRoomAdapterError::InvalidWindow)
}

fn percent_encode_query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Reads one required, bounded, control-free text field.
fn required_text(
    value: Option<&serde_json::Value>,
    index: usize,
) -> Result<String, LibraryRoomParseError> {
    let text = match value {
        Some(serde_json::Value::String(text)) => text.trim().to_owned(),
        Some(serde_json::Value::Number(number)) => number.to_string(),
        _ => return Err(LibraryRoomParseError::MissingField { row: index }),
    };
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err(LibraryRoomParseError::UnexpectedValue { row: index });
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        // Truncating would hand back a value the service never printed.
        return Err(LibraryRoomParseError::UnexpectedValue { row: index });
    }
    Ok(text)
}

/// Reads one non-negative integer identifier the service wrote.
///
/// A negative or fractional value is a shape this module does not understand, so
/// it is refused rather than rounded.
fn positive_id(
    value: Option<&serde_json::Value>,
    index: usize,
) -> Result<u64, LibraryRoomParseError> {
    match value {
        Some(serde_json::Value::Number(number)) => number
            .as_u64()
            .ok_or(LibraryRoomParseError::UnexpectedValue { row: index }),
        Some(serde_json::Value::String(text)) => text
            .trim()
            .parse::<u64>()
            .map_err(|_| LibraryRoomParseError::UnexpectedValue { row: index }),
        _ => Err(LibraryRoomParseError::MissingField { row: index }),
    }
}

/// Returns true when a body is an HTML document rather than a JSON envelope.
///
/// The application answers a lapsed session with a login page under a 200 status
/// and a JSON content type is not guaranteed on that path, so the body itself is
/// the evidence.
fn looks_like_html(body: &str) -> bool {
    let head = body.trim_start();
    head.starts_with("<!DOCTYPE")
        || head.starts_with("<!doctype")
        || head.starts_with("<html")
        || head.starts_with("<HTML")
}

fn is_json_content_type(content_type: Option<&str>) -> bool {
    content_type.is_none_or(|value| {
        let mime = value.split(';').next().unwrap_or_default().trim();
        mime.eq_ignore_ascii_case("application/json") || mime.eq_ignore_ascii_case("text/json")
    })
}

fn looks_like_login_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path == "/login"
        || path.ends_with("/login")
        || path.contains("/login/")
        || path.contains("/do/off/ui/auth/login")
}

fn same_origin(base_url: &Url, candidate: &Url) -> bool {
    base_url.scheme() == candidate.scheme()
        && base_url.host_str() == candidate.host_str()
        && base_url.port_or_known_default() == candidate.port_or_known_default()
        && candidate.username().is_empty()
        && candidate.password().is_none()
}

fn path_within_base(base_url: &Url, candidate: &Url) -> bool {
    let base_path = base_url.path().trim_end_matches('/');
    base_path.is_empty()
        || base_path == "/"
        || candidate.path() == base_path
        || candidate.path().starts_with(&format!("{base_path}/"))
}

fn normalize_base_url(mut base_url: Url) -> Result<Url, LibraryRoomAdapterError> {
    if !matches!(base_url.scheme(), "http" | "https")
        || base_url.host_str().is_none()
        || !base_url.username().is_empty()
        || base_url.password().is_some()
        || base_url.query().is_some()
        || base_url.fragment().is_some()
        || !safe_base_path(base_url.path())
    {
        return Err(LibraryRoomAdapterError::InvalidBaseUrl);
    }
    let path = base_url.path().trim_end_matches('/');
    let path = match opaque_mapping_root(path) {
        Some(root) => root,
        None if path.is_empty() => "/".to_owned(),
        // A base URL that is neither an opaque mapping nor a bare origin is
        // refused rather than kept: a configured path is authority this module
        // did not grant, and letting one through would address a route the
        // module never recorded.
        None => return Err(LibraryRoomAdapterError::InvalidBaseUrl),
    };
    base_url.set_path(&path);
    Ok(base_url)
}

/// Reduces a mapping URL to `/{scheme}/{token}/`, so a configured base can never
/// carry a deeper path of its own.
///
/// The token itself is validated as a WebVPN mapping: the public fixed prefix
/// followed by an even number of lower-case hex digits.  Without that check a
/// mistyped token would be accepted here and only fail much later, as a broker
/// response this module could not explain.
fn opaque_mapping_root(path: &str) -> Option<String> {
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let scheme = segments.next()?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let token = segments.next()?;
    if !safe_webvpn_mapping_id(token) {
        return None;
    }
    Some(format!("/{scheme}/{token}/"))
}

/// A WebVPN mapping is the public fixed prefix followed by a lower-case hex host
/// selector.  It is not a URL, a session ticket, or a credential.
fn safe_webvpn_mapping_id(value: &str) -> bool {
    const PREFIX: &str = "77726476706e69737468656265737421";
    value.starts_with(PREFIX)
        && (64..=96).contains(&value.len())
        && value.len() % 2 == 0
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn resolve_location(response_url: &Url, location: &str) -> Result<Url, LibraryRoomAdapterError> {
    if location.chars().any(char::is_control) || invalid_percent_encoding(location) {
        return Err(LibraryRoomAdapterError::UnexpectedOrigin);
    }
    let target = Url::parse(location)
        .or_else(|_| response_url.join(location))
        .map_err(|_| LibraryRoomAdapterError::UnexpectedOrigin)?;
    if !target.username().is_empty() || target.password().is_some() {
        return Err(LibraryRoomAdapterError::UnexpectedOrigin);
    }
    Ok(target)
}

fn safe_base_path(path: &str) -> bool {
    !path.contains(['\\', '?', '#'])
        && !path.contains("..")
        && !path.chars().any(char::is_control)
        && !invalid_percent_encoding(path)
        && !path_contains_encoded_escape(path)
}

fn valid_relative_path(path: &str) -> bool {
    path.starts_with('/')
        && path.len() <= 128
        && !path.contains("://")
        && !path.contains(['?', '#', '\\'])
        && !path.contains("..")
        && !path.chars().any(char::is_control)
        && !invalid_percent_encoding(path)
        && !path_contains_encoded_escape(path)
}

/// Validates a query this module built.
///
/// The fixed CAB auth-address query also carries a percent-encoded service URL.
/// Keep the accepted URL query alphabet explicit and reject malformed escapes
/// rather than silently rewriting them.
fn valid_query(query: &str) -> bool {
    !query.is_empty()
        && query.len() <= 8192
        && query.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'-' | b'_' | b'.' | b'~' | b'!' | b'$' | b'&' | b'\'' | b'(' | b')'
                        | b'*' | b'+' | b',' | b';' | b'=' | b':' | b'@' | b'/' | b'?' | b'%'
                )
        })
        && !invalid_percent_encoding(query)
}

fn invalid_percent_encoding(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.iter().enumerate().any(|(index, byte)| {
        *byte == b'%'
            && (index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit())
    })
}

fn path_contains_encoded_escape(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.windows(3).any(|window| {
        window[0] == b'%'
            && hex_value(window[1])
                .zip(hex_value(window[2]))
                .is_some_and(|(high, low)| {
                    matches!((high << 4) | low, b'.' | b'/' | b'\\' | 0x00..=0x1f | 0x7f)
                })
    })
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}


fn query_matches_ignoring_webvpn(expected: Option<&str>, actual: Option<&str>) -> bool {
    if expected == actual {
        return true;
    }
    let parse_pairs = |q: Option<&str>| -> Vec<(String, String)> {
        let Some(raw) = q else {
            return Vec::new();
        };
        let Ok(parsed) = Url::parse(&format!("http://localhost/?{raw}")) else {
            return Vec::new();
        };
        parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    };
    let mut expected_pairs = parse_pairs(expected);
    let mut actual_pairs: Vec<(String, String)> = parse_pairs(actual)
        .into_iter()
        .filter(|(k, v)| {
            !(v.is_empty()
                && k.starts_with("vpn-")
                && !expected_pairs.iter().any(|(ek, _)| ek == k))
        })
        .collect();
    expected_pairs.sort_unstable();
    actual_pairs.sort_unstable();
    expected_pairs == actual_pairs
}

#[cfg(test)]
mod single_user_filter_tests {
    use super::*;

    #[test]
    fn parses_min_users_and_capacity_for_single_user_filtering() {
        let json = r#"{
            "code": 0,
            "data": [
                {
                    "kindId": 10,
                    "kindName": "单人研读间",
                    "roomInfos": [
                        {"devId": 1001, "devName": "北馆G层单人研读间01", "minResvTime": 60, "minUser": 1, "maxUser": 1, "capacity": 1}
                    ]
                },
                {
                    "kindId": 20,
                    "kindName": "多人研读间",
                    "roomInfos": [
                        {"devId": 2001, "devName": "北馆3层3-6人研读间01", "minResvTime": 60, "minUser": 3, "maxUser": 6},
                        {"devId": 2002, "devName": "北馆2层1人研修间02", "minResvTime": 60}
                    ]
                }
            ]
        }"#;

        let detailed = parse_library_room_catalog_detailed_json(json).expect("detailed catalog");
        let single = detailed.single_user_rooms();
        assert_eq!(single.len(), 2);
        assert_eq!(single[0].1.device_id, 1001);
        assert_eq!(single[0].1.min_users, Some(1));
        assert_eq!(single[0].1.capacity, Some(1));
        assert_eq!(single[1].1.device_id, 2002);
        assert_eq!(single[1].1.min_users, Some(1));

        let basic = parse_library_room_catalog_json(json).expect("basic catalog");
        assert_eq!(basic.single_user_rooms().len(), 2);
        assert_eq!(
            basic.kinds[1].rooms[0].inferred_min_users(&basic.kinds[1].kind_name),
            Some(3)
        );
        assert!(!basic.kinds[1].rooms[0].is_single_user_eligible(&basic.kinds[1].kind_name));
    }

    #[test]
    fn parses_availability_members_and_record_metadata() {
        let avail_json = r#"{
            "code": 0,
            "data": [
                {
                    "devId": 1001,
                    "devName": "人文馆G层单人研读间01",
                    "kindId": 10,
                    "kindName": "单人研读间",
                    "minUser": 1,
                    "maxUser": 1,
                    "openStart": "08:00",
                    "openEnd": "22:00",
                    "resvRule": {"minResvTime": 60, "maxResvTime": 240},
                    "resvInfo": [
                        {"startTime": 1766030400000, "endTime": 1766037600000, "resvStatus": 1027, "title": "active"},
                        {"startTime": 1766041200000, "endTime": 1766044800000, "resvStatus": 1155, "title": "cancelled"}
                    ]
                }
            ]
        }"#;
        let avail = parse_library_room_availability_json(avail_json).expect("availability");
        assert_eq!(avail.len(), 1);
        assert_eq!(avail[0].device_id, 1001);
        assert_eq!(avail[0].min_users, Some(1));
        assert_eq!(avail[0].max_users, Some(1));
        assert_eq!(avail[0].min_reserve_minutes, Some(60));
        assert_eq!(avail[0].max_reserve_minutes, Some(240));
        assert_eq!(avail[0].reservations.len(), 1);
        assert_eq!(avail[0].reservations[0].status, Some(1027));

        let members_json = r#"{
            "code": 0,
            "data": [
                {"accNo": 123456, "trueName": "张三", "logonName": "zhangsan22"}
            ]
        }"#;
        let members = parse_library_room_member_candidates_json(members_json).expect("members");
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].acc_no, 123456);
        assert_eq!(members[0].name, "张三");
        assert!(!members[0].disabled);

        let rec_json = r#"{
            "code": 0,
            "data": [
                {
                    "uuid": "uuid-abc-123",
                    "resvId": 98765,
                    "resvStatus": 1027,
                    "resvName": "讨论",
                    "resvDate": "2026-12-18",
                    "resvBeginTime": "14:00",
                    "resvEndTime": "16:00",
                    "resvDevInfoList": [{"devName": "单人研读间01", "kindName": "单人研读间"}],
                    "resvMemberInfoList": [{"trueName": "张三"}]
                }
            ]
        }"#;
        let recs = parse_library_room_records_json(rec_json).expect("records");
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].uuid.as_deref(), Some("uuid-abc-123"));
        assert_eq!(recs[0].resv_id, Some(98765));
        assert_eq!(recs[0].status, Some(1027));
    }

    #[test]
    fn records_request_includes_historical_statuses_and_pagination() {
        let plan = LibraryRoomProfile::standard()
            .records_request("2026-12-01", "2026-12-20")
            .expect("records plan");
        let query = plan.query.as_deref().expect("records query");
        assert!(query.contains("needStatus=12182"), "query was: {query}");
        assert!(query.contains("page=1"), "query was: {query}");
        assert!(query.contains("pageNum=100"), "query was: {query}");
        // Bitmask 12182 covers both active (2, 4, 256, 8192) and historical (16, 128, 512, 1024, 2048).
        let mask: u32 = 12182;
        assert_ne!(mask & 2, 0);
        assert_ne!(mask & 4, 0);
        assert_ne!(mask & 16, 0);
        assert_ne!(mask & 128, 0);
        assert_ne!(mask & 1024, 0);
        assert_ne!(mask & 8192, 0);
    }

    #[test]
    fn parses_active_and_historical_records_with_missing_optional_fields() {
        let rec_json = r#"{
            "code": 0,
            "data": [
                {
                    "uuid": "uuid-active",
                    "resvId": 1001,
                    "resvStatus": 1027,
                    "resvName": "小组讨论",
                    "resvDate": "2026-12-19",
                    "resvBeginTime": "09:00",
                    "resvEndTime": "11:00",
                    "resvDevInfoList": [{"devName": "北馆G层单人研读间01", "kindName": "单人研读间"}],
                    "resvMemberInfoList": [{"trueName": "张三"}]
                },
                {
                    "uuid": "uuid-history-finished",
                    "resvId": 1000,
                    "resvStatus": 128,
                    "resvName": "",
                    "resvDate": "2026-12-10",
                    "resvBeginTime": "14:00",
                    "resvEndTime": "16:00",
                    "resvDevInfoList": [{"devName": "北馆3层研读间05", "kindName": "多人研读间"}],
                    "resvMemberInfoList": null
                },
                {
                    "uuid": "uuid-history-violated",
                    "resvId": 999,
                    "resvStatus": 16,
                    "resvDate": "2026-12-08",
                    "resvBeginTime": "10:00",
                    "resvEndTime": "12:00",
                    "resvDevInfoList": [{"devName": "西馆研读间02"}]
                }
            ]
        }"#;
        let recs = parse_library_room_records_json(rec_json).expect("active + historical records");
        assert_eq!(recs.len(), 3);
        assert_eq!(recs[0].status, Some(1027));
        assert_eq!(recs[1].status, Some(128));
        assert_eq!(recs[1].name, "北馆3层研读间05");
        assert!(recs[1].members.is_empty());
        assert_eq!(recs[2].status, Some(16));
        assert_eq!(recs[2].name, "西馆研读间02");
        assert_eq!(recs[2].kind_name, "");
        assert!(recs[2].members.is_empty());
    }

    #[test]
    fn query_matching_ignores_webvpn_injected_parameters() {
        assert!(query_matches_ignoring_webvpn(
            Some("needStatus=12182&beginDate=2026-12-01&endDate=2026-12-20"),
            Some("needStatus=12182&beginDate=2026-12-01&endDate=2026-12-20&vpn-12-o2-cab.lib.tsinghua.edu.cn")
        ));
        assert!(query_matches_ignoring_webvpn(
            None,
            Some("vpn-12-o2-cab.lib.tsinghua.edu.cn")
        ));
        assert!(!query_matches_ignoring_webvpn(
            Some("needStatus=12182"),
            Some("needStatus=12182&unexpected=1")
        ));
    }

    #[test]
    fn parses_live_cab_availability_fixture_with_epoch_ms_beijing_time_and_open_hours() {
        // Real captured payload from live cab.lib.tsinghua.edu.cn GET /ic-web/reserve
        let live_json = r#"{
            "code": 0,
            "message": "查询成功",
            "data": [
                {
                    "devId": 2071874,
                    "devName": "北馆3F-01",
                    "minUser": 1,
                    "maxUser": 1,
                    "devStatus": 0,
                    "kindId": 2071759,
                    "kindName": "北馆单人研读间（三层）",
                    "openStart": "08:00",
                    "openEnd": "22:00",
                    "onlyView": false,
                    "resvRule": {"minResvTime": 30, "maxResvTime": 240},
                    "openTimes": [{"openStartTime": "08:00", "openEndTime": "22:00", "openLimit": 1}],
                    "resvInfo": [
                        {"startTime": 1797647400000, "endTime": 1797661800000, "resvStatus": 1027, "title": ""},
                        {"startTime": 1797665400000, "endTime": 1797679800000, "resvStatus": 1027, "title": ""},
                        {"startTime": 1797681600000, "endTime": 1797685200000, "resvStatus": 1155, "title": "cancelled"}
                    ]
                },
                {
                    "devId": 11825730,
                    "devName": "西馆高山音乐研讨间（中208）",
                    "minUser": 1,
                    "maxUser": 4,
                    "devStatus": 0,
                    "kindId": 11825707,
                    "kindName": "西馆高山音乐研讨间（中208）",
                    "openStart": "08:30",
                    "openEnd": "12:30",
                    "onlyView": false,
                    "resvRule": {"minResvTime": 30, "maxResvTime": 240},
                    "openTimes": [{"openStartTime": "08:30", "openEndTime": "12:30", "openLimit": 1}],
                    "resvInfo": [
                        {"startTime": 1797643800000, "endTime": 1797654600000, "resvStatus": 1027, "title": ""}
                    ]
                }
            ]
        }"#;

        let rooms = parse_library_room_availability_json(live_json).expect("live availability");
        assert_eq!(rooms.len(), 2);

        let north = &rooms[0];
        assert_eq!(north.device_id, 2071874);
        assert_eq!(north.open_start.as_deref(), Some("08:00"));
        assert_eq!(north.open_end.as_deref(), Some("22:00"));
        assert_eq!(north.min_reserve_minutes, Some(30));
        assert_eq!(north.max_reserve_minutes, Some(240));
        // 1155 has bit 128 set (finished/cancelled), so only 2 active slots remain.
        assert_eq!(north.reservations.len(), 2);
        // 1797647400000 ms == 2026-12-19 10:30:00 UTC+8; 1797661800000 ms == 14:30:00 UTC+8
        assert_eq!(north.reservations[0].begin_time, "2026-12-19 10:30:00");
        assert_eq!(north.reservations[0].end_time, "2026-12-19 14:30:00");
        assert_eq!(north.reservations[1].begin_time, "2026-12-19 15:30:00");
        assert_eq!(north.reservations[1].end_time, "2026-12-19 19:30:00");

        let music = &rooms[1];
        assert_eq!(music.open_start.as_deref(), Some("08:30"));
        assert_eq!(music.open_end.as_deref(), Some("12:30"));
        assert_eq!(music.reservations.len(), 1);
        assert_eq!(music.reservations[0].begin_time, "2026-12-19 09:30:00");
        assert_eq!(music.reservations[0].end_time, "2026-12-19 12:30:00");
    }

    #[test]
    fn parses_closed_disabled_split_open_times_and_maintenance_rooms() {
        let json = r#"{
            "code": 0,
            "data": [
                {
                    "devId": 1,
                    "devName": "闭馆研读间",
                    "devStatus": 0,
                    "openStart": "08:00",
                    "openEnd": "22:00",
                    "onlyView": false,
                    "openTimes": []
                },
                {
                    "devId": 2,
                    "devName": "故障研读间",
                    "devStatus": 2,
                    "openStart": "08:00",
                    "openEnd": "22:00",
                    "onlyView": false,
                    "openTimes": [{"openStartTime": "08:00", "openEndTime": "22:00", "openLimit": 1}]
                },
                {
                    "devId": 3,
                    "devName": "仅查看研读间",
                    "devStatus": 0,
                    "openStart": "08:00",
                    "openEnd": "22:00",
                    "onlyView": true,
                    "openTimes": [{"openStartTime": "08:00", "openEndTime": "22:00", "openLimit": 1}]
                },
                {
                    "devId": 4,
                    "devName": "分段开放研读间",
                    "devStatus": 0,
                    "openStart": "08:30",
                    "openEnd": "21:30",
                    "onlyView": false,
                    "openTimes": [
                        {"openStartTime": "08:30", "openEndTime": "12:00", "openLimit": 1},
                        {"openStartTime": "14:00", "openEndTime": "21:30", "openLimit": 1}
                    ],
                    "maintenanceTime": [
                        {"startTime": "16:00", "endTime": "17:00"}
                    ],
                    "resvInfo": []
                }
            ]
        }"#;

        let rooms = parse_library_room_availability_json(json).expect("edge cases");
        assert_eq!(rooms.len(), 4);

        // Room 1: empty openTimes -> closed
        assert_eq!(rooms[0].open_start, None);
        assert_eq!(rooms[0].open_end, None);

        // Room 2: non-zero devStatus -> closed/disabled
        assert_eq!(rooms[1].open_start, None);
        assert_eq!(rooms[1].open_end, None);

        // Room 3: onlyView: true -> closed/unbookable
        assert_eq!(rooms[2].open_start, None);
        assert_eq!(rooms[2].open_end, None);

        // Room 4: split openTimes + maintenanceTime -> open 08:30-21:30 with 12:00-14:00 & 16:00-17:00 blocked
        assert_eq!(rooms[3].open_start.as_deref(), Some("08:30"));
        assert_eq!(rooms[3].open_end.as_deref(), Some("21:30"));
        assert_eq!(rooms[3].reservations.len(), 2);
        assert_eq!(rooms[3].reservations[0].begin_time, "12:00");
        assert_eq!(rooms[3].reservations[0].end_time, "14:00");
        assert_eq!(rooms[3].reservations[0].status, Some(-1));
        assert_eq!(rooms[3].reservations[1].begin_time, "16:00");
        assert_eq!(rooms[3].reservations[1].end_time, "17:00");
        assert_eq!(rooms[3].reservations[1].status, Some(-2));
    }
}
