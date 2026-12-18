//! Cookie-aware, read-only execution for the library seat service.
//!
//! The module contains the complete Rust boundary for the three read stages
//! used by the application: area discovery, opening windows, and seat
//! availability. `LibraryReadAdapter` executes the observed GET routes through
//! a caller-owned `CampusHttpTransport`, so an INFO/WebVPN handoff and every
//! library request share one Cookie jar. The parsers keep the server's JSON
//! envelope strict while treating a valid empty list as a successful result.
//!
//! The wire behavior comes from the local campus-services audit and the pinned
//! open-source reference. Only route and response-shape behavior is used; no
//! source, fixture, or asset is copied from the referenced projects.

use std::{fmt, time::Duration};

use reqwest::{StatusCode, Url, header::CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, CampusTextResponse, TransportError};

pub const LIBRARY_AREA_TREE_PATH: &str = "/api.php/areas/1/tree/1";
pub const LIBRARY_AREAS_PATH_PREFIX: &str = "/api.php/areas/";
pub const LIBRARY_DAY_SEGMENTS_PATH_PREFIX: &str = "/api.php/areadays/";
pub const LIBRARY_SEAT_AVAILABILITY_PATH: &str = "/api.php/spaces_old";
/// The independent campus-app endpoint used by the public library clients to
/// report the power-socket state associated with seats.  It is intentionally
/// kept separate from the seat inventory route: the two responses have
/// different origins, shapes, and failure semantics.
pub const LIBRARY_SOCKET_STATUS_ORIGIN: &str = "https://app.cs.tsinghua.edu.cn/";
pub const LIBRARY_SOCKET_STATUS_HOST: &str = "app.cs.tsinghua.edu.cn";
pub const LIBRARY_SOCKET_STATUS_PATH: &str = "/api/socket";
/// Target service reached through the INFO/WebVPN roaming handoff. The
/// WebVPN mapping host and path remain opaque to this module.
pub const LIBRARY_WEBVPN_TARGET_HOST: &str = "seat.lib.tsinghua.edu.cn";
pub const LIBRARY_HOME_PATH: &str = "/home/web/f_second";

/// Every plan is executed through the caller's already-established INFO
/// WebVPN transport. This marker is deliberately the only session detail
/// present in a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySessionPrerequisite {
    ExistingInfoWebVpnSession,
}

/// The only HTTP method available from this read-only profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryReadMethod {
    Get,
}

/// The operation represented by a library read request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryReadOperation {
    AreaTree,
    AreaChildren,
    AreaForDay,
    DaySegments,
    SeatAvailability,
    SocketStatus,
}

/// A transport-neutral GET plan.
///
/// The path is always relative to the caller's INFO/WebVPN origin. Query
/// values contain only area, segment, date, and time selectors. Cookies,
/// tickets, access tokens, and absolute URLs have no representation here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryReadRequestPlan {
    pub operation: LibraryReadOperation,
    pub method: LibraryReadMethod,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub session_prerequisite: LibrarySessionPrerequisite,
}

impl LibraryReadRequestPlan {
    pub fn query_parameters(&self) -> &[(String, String)] {
        &self.query
    }

    pub fn is_relative_path(&self) -> bool {
        self.path.starts_with('/') && !self.path.contains("://")
    }
}

/// Request validation errors for the read-only profile.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LibraryRequestError {
    #[error("{field} identifier must be greater than zero")]
    InvalidIdentifier { field: &'static str },

    #[error("day must use a valid YYYY-MM-DD value: {value:?}")]
    InvalidDay { value: String },

    #[error("{field} must use HH:MM or HH:MM:SS: {value:?}")]
    InvalidTime { field: &'static str, value: String },

    #[error("start_time must be earlier than end_time")]
    InvalidTimeRange,

    #[error("cancellation identifier is not one this client will send")]
    InvalidCancellationId,
}

/// Fixed route profile for the observed library seat read endpoints.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LibraryReadProfile;

impl LibraryReadProfile {
    pub const fn new() -> Self {
        Self
    }

    pub fn area_tree_request(&self) -> LibraryReadRequestPlan {
        self.plan(
            LibraryReadOperation::AreaTree,
            LIBRARY_AREA_TREE_PATH.to_owned(),
            Vec::new(),
        )
    }

    pub fn area_children_request(
        &self,
        area_id: u64,
    ) -> Result<LibraryReadRequestPlan, LibraryRequestError> {
        let area_id = checked_identifier(area_id, "area_id")?;
        Ok(self.plan(
            LibraryReadOperation::AreaChildren,
            format!("{LIBRARY_AREAS_PATH_PREFIX}{area_id}"),
            Vec::new(),
        ))
    }

    pub fn area_for_day_request(
        &self,
        area_id: u64,
        day: &str,
    ) -> Result<LibraryReadRequestPlan, LibraryRequestError> {
        let area_id = checked_identifier(area_id, "area_id")?;
        let day = normalize_day_for_request(day)?;
        Ok(self.plan(
            LibraryReadOperation::AreaForDay,
            format!("{LIBRARY_AREAS_PATH_PREFIX}{area_id}/date/{day}"),
            Vec::new(),
        ))
    }

    pub fn day_segments_request(
        &self,
        section_id: u64,
    ) -> Result<LibraryReadRequestPlan, LibraryRequestError> {
        let section_id = checked_identifier(section_id, "section_id")?;
        Ok(self.plan(
            LibraryReadOperation::DaySegments,
            format!("{LIBRARY_DAY_SEGMENTS_PATH_PREFIX}{section_id}"),
            Vec::new(),
        ))
    }

    pub fn seat_availability_request(
        &self,
        area_id: u64,
        segment_id: u64,
        day: &str,
        start_time: &str,
        end_time: &str,
    ) -> Result<LibraryReadRequestPlan, LibraryRequestError> {
        let area_id = checked_identifier(area_id, "area_id")?;
        let segment_id = checked_identifier(segment_id, "segment_id")?;
        let day = normalize_day_for_request(day)?;
        let start_time = normalize_time_for_request(start_time, "start_time")?;
        let end_time = normalize_time_for_request(end_time, "end_time")?;
        if start_time >= end_time {
            return Err(LibraryRequestError::InvalidTimeRange);
        }

        Ok(self.plan(
            LibraryReadOperation::SeatAvailability,
            LIBRARY_SEAT_AVAILABILITY_PATH.to_owned(),
            vec![
                ("area".to_owned(), area_id.to_string()),
                ("segment".to_owned(), segment_id.to_string()),
                ("day".to_owned(), day),
                ("startTime".to_owned(), start_time),
                ("endTime".to_owned(), end_time),
            ],
        ))
    }

    /// Builds the independent socket-state GET observed in the public
    /// library clients.  The response is not a seat inventory response and
    /// must be parsed by [`parse_socket_status`] separately.
    pub fn socket_status_request(
        &self,
        section_id: u64,
    ) -> Result<LibraryReadRequestPlan, LibraryRequestError> {
        let section_id = checked_identifier(section_id, "section_id")?;
        Ok(self.plan(
            LibraryReadOperation::SocketStatus,
            LIBRARY_SOCKET_STATUS_PATH.to_owned(),
            vec![("sectionid".to_owned(), section_id.to_string())],
        ))
    }

    fn plan(
        &self,
        operation: LibraryReadOperation,
        path: String,
        query: Vec<(String, String)>,
    ) -> LibraryReadRequestPlan {
        LibraryReadRequestPlan {
            operation,
            method: LibraryReadMethod::Get,
            path,
            query,
            session_prerequisite: LibrarySessionPrerequisite::ExistingInfoWebVpnSession,
        }
    }
}

/// A normalized area tree or area-child response.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryAreaTree {
    pub areas: Vec<LibraryArea>,
}

/// A normalized area node. Optional fields remain optional because the
/// observed top-level and child responses do not expose identical metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryArea {
    pub id: u64,
    pub name: String,
    pub name_merge: Option<String>,
    pub english_name: Option<String>,
    pub english_name_merge: Option<String>,
    pub is_valid: Option<bool>,
    pub total_count: Option<u64>,
    pub unavailable_space: Option<u64>,
    pub available_count: Option<u64>,
    pub point_x: Option<f64>,
    pub point_y: Option<f64>,
    pub child_areas: Vec<LibraryArea>,
}

/// One observed availability window for a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDaySegment {
    pub day: String,
    pub start_time: String,
    pub end_time: String,
    pub id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDaySegments {
    pub segments: Vec<LibraryDaySegment>,
}

/// A seat record from spaces_old.
///
/// Status and area_type are retained as opaque integer fields. The reference
/// behavior uses status 1 when deriving validity and keeps area_type for
/// internal use; this foundation does not invent a richer meaning. Socket
/// status is a separate endpoint and is merged only by the explicit combined
/// adapter method below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySeat {
    pub id: u64,
    pub name: String,
    pub status: i64,
    pub area_type: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySeatAvailability {
    pub seats: Vec<LibrarySeat>,
}

/// The socket service exposes these three status strings.  An absent socket
/// record is represented by the absence of a record in the returned list;
/// callers must not infer a status from the seat inventory's numeric status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LibrarySocketState {
    Available,
    Unavailable,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySocketStatusRecord {
    pub seat_id: u64,
    pub status: LibrarySocketState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySocketStatuses {
    pub records: Vec<LibrarySocketStatusRecord>,
}

/// JSON-safe DTOs returned by [`LibraryReadAdapter`].  They intentionally
/// contain only library records.  The WebVPN URL, cookies, tickets, and any
/// other session material remain inside the adapter and its transport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryAreaDto {
    pub id: u64,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_merge: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub english_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub english_name_merge: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_valid: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable_space: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_y: Option<f64>,
    pub child_areas: Vec<LibraryAreaDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryAreaTreeDto {
    pub areas: Vec<LibraryAreaDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryDaySegmentDto {
    pub day: String,
    pub start_time: String,
    pub end_time: String,
    pub id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryDaySegmentsDto {
    pub segments: Vec<LibraryDaySegmentDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LibrarySeatDto {
    pub id: u64,
    pub name: String,
    pub status: i64,
    pub area_type: i64,
    /// The public clients use status 1 as the seat-validity signal.  The raw
    /// status is retained as well because the upstream service has other
    /// status values whose meaning is deployment-specific.
    pub is_valid: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LibrarySeatAvailabilityDto {
    pub seats: Vec<LibrarySeatDto>,
}

/// One seat after the inventory response and the independent socket response
/// have been joined by `seatId`.
///
/// A missing socket record is represented by [`LibrarySocketState::Unknown`].
/// This makes a valid empty socket array observable to callers without
/// pretending that the seat has an available or unavailable socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LibrarySeatWithSocketDto {
    pub id: u64,
    pub name: String,
    pub status: i64,
    pub area_type: i64,
    pub is_valid: bool,
    pub socket_status: LibrarySocketState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LibrarySeatAvailabilityWithSocketDto {
    pub seats: Vec<LibrarySeatWithSocketDto>,
}

/// Join only records returned for this section's actual seat inventory.
/// An absent or unreported socket is never evidence of a broken socket.
pub(crate) fn join_seats_with_socket_status(
    seats: LibrarySeatAvailabilityDto,
    sockets: Option<&LibrarySocketStatusesDto>,
) -> LibrarySeatAvailabilityWithSocketDto {
    LibrarySeatAvailabilityWithSocketDto {
        seats: seats
            .seats
            .into_iter()
            .map(|seat| {
                let socket_status = sockets
                    .and_then(|statuses| {
                        statuses
                            .records
                            .iter()
                            .find(|record| record.seat_id == seat.id)
                    })
                    .map_or(LibrarySocketState::Unknown, |record| record.status);
                LibrarySeatWithSocketDto {
                    id: seat.id,
                    name: seat.name,
                    status: seat.status,
                    area_type: seat.area_type,
                    is_valid: seat.is_valid,
                    socket_status,
                }
            })
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LibrarySocketStatusRecordDto {
    pub seat_id: u64,
    pub status: LibrarySocketState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LibrarySocketStatusesDto {
    pub records: Vec<LibrarySocketStatusRecordDto>,
}

/// Errors raised while executing a read-only library request through an
/// already authenticated INFO/WebVPN transport.
///
/// Response bodies are deliberately absent from every error variant.  A
/// successful response is parsed immediately and a failed response is only
/// classified by status or by the login-page detector.
#[derive(Debug, Error)]
pub enum LibraryAdapterError {
    #[error("library WebVPN base URL is invalid")]
    InvalidBaseUrl,

    #[error("library request is invalid: {0}")]
    Request(#[from] LibraryRequestError),

    // The source is retained for typed matching and Debug redaction, but its
    // Display implementation is intentionally not interpolated: reqwest may
    // include the opaque WebVPN URL in a request error.
    #[error("library transport failed")]
    Transport(#[source] TransportError),

    #[error("library HTTP request returned {status}")]
    HttpStatus { status: StatusCode },

    #[error("library response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("library response ended outside the configured WebVPN mapping")]
    UnexpectedPath,

    #[error("library seat and socket readers do not share the same session context")]
    ForeignSocketContext,

    #[error("library INFO/WebVPN session has expired or is not established")]
    SessionExpired,

    #[error("library WebVPN target or deployment returned an unexpected HTML page")]
    UnexpectedDeployment,

    #[error("library response could not be parsed: {0}")]
    Parse(#[source] LibraryReadParseError),

    #[error("library write is not one this client will dispatch")]
    WriteOperation,

    // The write parsers live in the sibling `library_write` module, but their
    // failures are classified here so a caller reads one error type and one set
    // of diagnostic codes whichever library operation it asked for.
    #[error("library write response could not be parsed: {0}")]
    WriteParse(#[source] crate::library_write::LibraryWriteParseError),
}

impl LibraryAdapterError {
    pub(crate) fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::InvalidBaseUrl => "library_config",
            Self::Request(_) => "library_request",
            Self::Transport(_) => "library_network",
            Self::HttpStatus { .. } => "library_http",
            Self::UnexpectedOrigin => "library_origin",
            Self::UnexpectedPath => "library_path",
            Self::ForeignSocketContext => "library_foreign_context",
            Self::SessionExpired => "library_auth_required",
            Self::UnexpectedDeployment => "library_html",
            Self::WriteOperation => "library_write_request",
            Self::WriteParse(error) => match error {
                crate::library_write::LibraryWriteParseError::LoginHtml
                | crate::library_write::LibraryWriteParseError::ExpiredHtml => {
                    "library_auth_required"
                }
                crate::library_write::LibraryWriteParseError::UnexpectedHtml => "library_html",
                crate::library_write::LibraryWriteParseError::MissingAccessToken
                | crate::library_write::LibraryWriteParseError::InvalidAccessToken => {
                    "library_booking_token"
                }
                crate::library_write::LibraryWriteParseError::MissingTable
                | crate::library_write::LibraryWriteParseError::InvalidRecord { .. } => {
                    "library_booking_records"
                }
                crate::library_write::LibraryWriteParseError::TooLarge
                | crate::library_write::LibraryWriteParseError::TooManyRecords => {
                    "library_booking_records_limit"
                }
                crate::library_write::LibraryWriteParseError::EmptyBody => "library_parse",
            },
            Self::Parse(error) => match error {
                LibraryReadParseError::LoginHtml => "library_auth_required",
                LibraryReadParseError::FailureEnvelope => "library_business_failure",
                LibraryReadParseError::MissingData { .. }
                | LibraryReadParseError::InvalidEnvelope { .. } => "library_data_envelope",
                LibraryReadParseError::InvalidCollection { .. } => "library_collection",
                LibraryReadParseError::InvalidRecord {
                    collection: LibraryRecordKind::DaySegment,
                    field,
                    ..
                } => match field.as_str() {
                    "day" => "library_segment_day",
                    "startTime" | "startTime.date" => "library_segment_start",
                    "endTime" | "endTime.date" => "library_segment_end",
                    "id" => "library_segment_id",
                    _ => "library_segment_record",
                },
                LibraryReadParseError::ConflictingIdentifier { .. } => "library_conflicting_ids",
                // An invalid area record names the field that failed, the same
                // way a day segment already does.  Without this, every one of
                // the ten optional and required area fields, plus the record
                // wrapper itself, collapsed into one code and an acceptance
                // run could only report "some area record was rejected" — the
                // reader then had to guess which field the service changed.
                LibraryReadParseError::InvalidRecord {
                    collection: LibraryRecordKind::Area,
                    field,
                    ..
                } => match field.as_str() {
                    "id" => "library_record_id",
                    "name" => "library_record_name",
                    "childArea" => "library_record_children",
                    "TotalCount" | "UnavailableSpace" => "library_record_counts",
                    _ => "library_record",
                },
                LibraryReadParseError::InvalidRecord { .. } => "library_record",
                _ => "library_parse",
            },
        }
    }
    /// Returns whether the caller should discard the library proof and ask
    /// the session layer to establish it again.
    pub fn is_session_expired(&self) -> bool {
        matches!(
            self,
            Self::SessionExpired | Self::Parse(LibraryReadParseError::LoginHtml)
        ) || matches!(
            self,
            Self::WriteParse(
                crate::library_write::LibraryWriteParseError::LoginHtml
                    | crate::library_write::LibraryWriteParseError::ExpiredHtml
            )
        )
    }

    /// Returns whether retry policy may treat this error as temporary.
    ///
    /// The error itself remains typed as [`LibraryAdapterError::HttpStatus`]
    /// or [`LibraryAdapterError::Transport`], so callers that need the exact
    /// status or transport source do not lose that evidence. Parsing,
    /// origin, path, deployment, and configuration failures are never
    /// retryable through this classification.
    pub fn is_temporary_network(&self) -> bool {
        match self {
            Self::HttpStatus { status } => {
                *status == StatusCode::REQUEST_TIMEOUT
                    || *status == StatusCode::TOO_MANY_REQUESTS
                    || status.is_server_error()
            }
            Self::Transport(TransportError::Request(error)) => {
                error.is_timeout() || error.is_connect()
            }
            Self::Transport(TransportError::Decode(_)) => true,
            _ => false,
        }
    }
}

/// Configuration for [`LibraryReadAdapter`].
///
/// `base_url` is the opaque directory returned by the INFO/WebVPN handoff,
/// for example a WebVPN mapped directory ending in `/`.  The adapter only
/// appends the relative library paths from [`LibraryReadProfile`]; it never
/// constructs or inspects a WebVPN mapping token.
#[derive(Clone)]
pub struct LibraryAdapterConfig {
    base_url: Url,
    user_agent: String,
    timeout: Duration,
}

impl LibraryAdapterConfig {
    pub fn new(base_url: &str) -> Result<Self, LibraryAdapterError> {
        Self::with_user_agent_and_timeout(base_url, "THYou/library", Duration::from_secs(20))
    }

    pub fn with_user_agent(
        base_url: &str,
        user_agent: impl Into<String>,
    ) -> Result<Self, LibraryAdapterError> {
        Self::with_user_agent_and_timeout(base_url, user_agent, Duration::from_secs(20))
    }

    pub fn with_user_agent_and_timeout(
        base_url: &str,
        user_agent: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, LibraryAdapterError> {
        let parsed = Url::parse(base_url).map_err(|_| LibraryAdapterError::InvalidBaseUrl)?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(LibraryAdapterError::InvalidBaseUrl);
        }

        let user_agent = user_agent.into();
        if user_agent.trim().is_empty() || user_agent.chars().any(char::is_control) {
            return Err(LibraryAdapterError::InvalidBaseUrl);
        }

        let base_url = normalize_library_base_url(parsed)?;
        Ok(Self {
            base_url,
            user_agent,
            timeout,
        })
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    fn transport(&self) -> Result<CampusHttpTransport, LibraryAdapterError> {
        CampusHttpTransport::with_timeout(&self.user_agent, self.timeout)
            .map_err(LibraryAdapterError::Transport)
    }
}

impl fmt::Debug for LibraryAdapterConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryAdapterConfig")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("user_agent", &self.user_agent)
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Read-only library client that reuses the caller's Cookie-aware transport.
///
/// The authenticated runtime must construct this adapter with
/// [`LibraryReadAdapter::try_with_transport`], passing the transport that
/// performed the INFO/WebVPN handoff. `CampusHttpTransport::clone` shares its
/// underlying Cookie jar, so the adapter never creates a second account
/// session. `new` is retained for callers that already have an independently
/// authenticated library transport; it does not perform INFO login itself.
pub struct LibraryReadAdapter {
    base_url: Url,
    transport: CampusHttpTransport,
    profile: LibraryReadProfile,
}

impl LibraryReadAdapter {
    pub fn new(config: LibraryAdapterConfig) -> Result<Self, LibraryAdapterError> {
        let transport = config.transport()?;
        Self::try_with_transport(config.base_url, transport)
    }

    fn with_transport(base_url: Url, transport: CampusHttpTransport) -> Self {
        Self {
            base_url,
            transport,
            profile: LibraryReadProfile::new(),
        }
    }

    /// Builds an adapter from the URL returned by INFO roaming.  Public
    /// clients commonly receive the library home page URL; normalize that
    /// known page suffix back to the opaque WebVPN mapping directory before
    /// appending the API routes.
    pub fn try_with_transport(
        base_url: Url,
        transport: CampusHttpTransport,
    ) -> Result<Self, LibraryAdapterError> {
        let base_url = validate_library_base_url(base_url)?;
        let base_url = normalize_library_base_url(base_url)?;
        Ok(Self::with_transport(base_url, transport))
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub(crate) fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn profile(&self) -> LibraryReadProfile {
        self.profile
    }

    /// Creates the socket-status reader from this adapter's transport.  The
    /// returned adapter therefore shares the INFO/WebVPN Cookie jar instead
    /// of silently creating a second unauthenticated client.  Production
    /// callers should use [`Self::app_socket_status_adapter`]; the URL-taking
    /// form is useful when INFO supplies an opaque WebVPN mapping or when a
    /// contract fixture provides a local origin.
    pub fn socket_status_adapter(
        &self,
        base_url: Url,
    ) -> Result<LibrarySocketStatusAdapter, LibraryAdapterError> {
        LibrarySocketStatusAdapter::try_with_transport(base_url, self.transport.clone())
    }

    /// Creates a socket-status reader for the independently hosted campus
    /// app endpoint while retaining this adapter's Cookie-aware transport.
    pub fn app_socket_status_adapter(
        &self,
    ) -> Result<LibrarySocketStatusAdapter, LibraryAdapterError> {
        let base_url = Url::parse(LIBRARY_SOCKET_STATUS_ORIGIN)
            .map_err(|_| LibraryAdapterError::InvalidBaseUrl)?;
        self.socket_status_adapter(base_url)
    }

    /// Creates the booking and cancellation writer from this adapter's own
    /// mapping and transport.
    ///
    /// The writer therefore shares the INFO/WebVPN Cookie jar that the seat
    /// reads used, which is the contract the booking route needs: its form is
    /// only accepted for the account that established the session, and the
    /// runtime derives the account's own user id from that same proof.
    pub fn write_adapter(
        &self,
    ) -> Result<crate::library_write::LibraryWriteAdapter, LibraryAdapterError> {
        crate::library_write::LibraryWriteAdapter::try_with_transport(
            self.base_url.clone(),
            self.transport.clone(),
        )
    }

    /// Creates the socket-state writer for the independently hosted campus app
    /// endpoint while retaining this adapter's Cookie-aware transport.
    ///
    /// This is the write counterpart of [`Self::app_socket_status_adapter`] and
    /// deliberately not a form of [`Self::write_adapter`]: the socket route is on
    /// another origin and its request carries no library booking token, so it must
    /// never be built from the seat-inventory mapping.
    pub fn app_socket_write_adapter(
        &self,
    ) -> Result<crate::library_write::LibrarySocketWriteAdapter, LibraryAdapterError> {
        crate::library_write::LibrarySocketWriteAdapter::for_app_service(self.transport.clone())
    }

    pub async fn read_area_tree(&self) -> Result<LibraryAreaTreeDto, LibraryAdapterError> {
        let plan = self.profile.area_tree_request();
        let body = self.execute(&plan).await?;
        parse_area_tree(&body)
            .map(map_area_tree)
            .map_err(Self::map_parse_error)
    }

    pub async fn read_area_children(
        &self,
        area_id: u64,
    ) -> Result<LibraryAreaTreeDto, LibraryAdapterError> {
        let plan = self.profile.area_children_request(area_id)?;
        let body = self.execute(&plan).await?;
        parse_area_children(&body)
            .map(map_area_tree)
            .map_err(Self::map_parse_error)
    }

    pub async fn read_area_for_day(
        &self,
        area_id: u64,
        day: &str,
    ) -> Result<LibraryAreaTreeDto, LibraryAdapterError> {
        let plan = self.profile.area_for_day_request(area_id, day)?;
        let body = self.execute(&plan).await?;
        parse_area_for_day(&body)
            .map(map_area_tree)
            .map_err(Self::map_parse_error)
    }

    pub async fn read_day_segments(
        &self,
        section_id: u64,
    ) -> Result<LibraryDaySegmentsDto, LibraryAdapterError> {
        let plan = self.profile.day_segments_request(section_id)?;
        let body = self.execute(&plan).await?;
        parse_day_segments(&body)
            .map(map_day_segments)
            .map_err(Self::map_parse_error)
    }

    pub async fn read_seat_availability(
        &self,
        area_id: u64,
        segment_id: u64,
        day: &str,
        start_time: &str,
        end_time: &str,
    ) -> Result<LibrarySeatAvailabilityDto, LibraryAdapterError> {
        let plan = self
            .profile
            .seat_availability_request(area_id, segment_id, day, start_time, end_time)?;
        let body = self.execute(&plan).await?;
        parse_seat_availability(&body)
            .map(map_seat_availability)
            .map_err(Self::map_parse_error)
    }

    /// Reads the seat inventory and the independent socket status list, then
    /// joins the two verified responses by the seat id.
    ///
    /// The observed public client uses the same selected section id for the
    /// seat query's `area` parameter and the socket query's `sectionid`
    /// parameter. The explicit socket adapter is accepted by reference so a
    /// contract test can provide a local origin; production callers should
    /// obtain it from [`Self::app_socket_status_adapter`]. Both adapters must
    /// be constructed from the same [`CampusHttpTransport`] (or its clone),
    /// which is what preserves the INFO/WebVPN Cookie jar.
    pub async fn read_seat_availability_with_socket(
        &self,
        area_id: u64,
        segment_id: u64,
        day: &str,
        start_time: &str,
        end_time: &str,
        socket: &LibrarySocketStatusAdapter,
    ) -> Result<LibrarySeatAvailabilityWithSocketDto, LibraryAdapterError> {
        // These responses must belong to one caller-owned runtime, as the
        // constructor contract requires. Do not dispatch either request if
        // an independently created Cookie context is supplied for the join.
        if !std::sync::Arc::ptr_eq(self.transport.cookie_jar(), socket.transport.cookie_jar()) {
            return Err(LibraryAdapterError::ForeignSocketContext);
        }
        let seats = self
            .read_seat_availability(area_id, segment_id, day, start_time, end_time)
            .await?;
        let sockets = socket.read_section_status(area_id).await?;

        Ok(join_seats_with_socket_status(seats, Some(&sockets)))
    }

    /// Convenience form of [`Self::read_seat_availability_with_socket`] for
    /// the observed direct campus-app socket origin.
    pub async fn read_seat_availability_with_app_socket(
        &self,
        area_id: u64,
        segment_id: u64,
        day: &str,
        start_time: &str,
        end_time: &str,
    ) -> Result<LibrarySeatAvailabilityWithSocketDto, LibraryAdapterError> {
        let socket = self.app_socket_status_adapter()?;
        self.read_seat_availability_with_socket(
            area_id, segment_id, day, start_time, end_time, &socket,
        )
        .await
    }

    async fn execute(&self, plan: &LibraryReadRequestPlan) -> Result<String, LibraryAdapterError> {
        match self.execute_at(&self.base_url, plan).await {
            Ok(body) => Ok(body),
            Err(webvpn_err)
                if self
                    .base_url
                    .host_str()
                    .is_some_and(|h| h.eq_ignore_ascii_case("webvpn.tsinghua.edu.cn")) =>
            {
                // All five seat-inventory read endpoints on `seat.lib.tsinghua.edu.cn`
                // are publicly readable JSON routes. When the WebVPN proxy returns an
                // error or unexpected redirect, fall back to direct HTTPS origin.
                if let Ok(direct_base) = Url::parse("https://seat.lib.tsinghua.edu.cn/") {
                    if let Ok(body) = self.execute_at(&direct_base, plan).await {
                        return Ok(body);
                    }
                }
                Err(webvpn_err)
            }
            Err(err) => Err(err),
        }
    }

    async fn execute_at(
        &self,
        base_url: &Url,
        plan: &LibraryReadRequestPlan,
    ) -> Result<String, LibraryAdapterError> {
        let endpoint = Self::endpoint_for(base_url, &plan.path)?;
        let expected_path = endpoint.path().to_owned();
        let response = self
            .transport
            .send(
                self.transport
                    .client()
                    .get(endpoint)
                    .query(&plan.query)
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded"),
            )
            .await
            .map_err(|error| LibraryAdapterError::Transport(TransportError::Request(error)))?;
        let status = response.status();
        let final_url = response.url().clone();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        // The shared campus transport deliberately refuses redirects to a
        // different origin. Keep the Location value only long enough to
        // classify a blocked redirect to the identity login page; never put
        // that potentially opaque URL into an error or DTO.
        let login_redirect_location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| LibraryAdapterError::Transport(TransportError::Decode(error)))?;
        let response = CampusTextResponse {
            status,
            final_url,
            content_type,
            redirect_location: login_redirect_location.clone(),
            body,
        };

        // A WebVPN login page is frequently returned with HTTP 200 after a
        // redirect. Check the final URL and body before treating status as a
        // normal server error. HTTP 401 is also an unambiguous session signal
        // even when the deployment returns a plain-text body.
        let blocked_login_redirect = login_redirect_location
            .as_deref()
            .is_some_and(|location| looks_like_login_location(&response.final_url, location));
        let cross_origin_response = !same_origin(base_url, &response.final_url)
            || login_redirect_location.as_deref().is_some_and(|location| {
                redirect_leaves_origin(base_url, &response.final_url, location)
            });
        let location_outside_mapping = login_redirect_location
            .as_deref()
            .and_then(|location| resolve_location(&response.final_url, location))
            .is_some_and(|location| {
                same_origin(base_url, &location) && !path_within_base(base_url, &location)
            });
        if response.status == StatusCode::UNAUTHORIZED
            || response.status == StatusCode::FORBIDDEN
            || is_library_login_response(&response)
            || blocked_login_redirect
        {
            return Err(LibraryAdapterError::SessionExpired);
        }
        if cross_origin_response {
            return Err(LibraryAdapterError::UnexpectedOrigin);
        }
        // These endpoints are read-only JSON GET routes. The public reference
        // accepts 200 for every one of the five calls; accepting another 2xx
        // here would let a 201/204 proxy response bypass the route contract.
        if response.status != StatusCode::OK {
            return Err(LibraryAdapterError::HttpStatus {
                status: response.status,
            });
        }
        // The WebVPN mapping is shared by several applications. A response
        // from another route under that mapping can still contain a
        // `data.list` envelope, so the mapping prefix alone is not a proof
        // that this library operation ran.
        if response.final_url.path() != expected_path
            || !query_matches(plan.query_parameters(), &response.final_url)
        {
            return Err(LibraryAdapterError::UnexpectedPath);
        }
        if !path_within_base(base_url, &response.final_url) || location_outside_mapping {
            return Err(LibraryAdapterError::UnexpectedPath);
        }
        if looks_like_html(&response.body) {
            return Err(LibraryAdapterError::UnexpectedDeployment);
        }
        Ok(response.body)
    }

    fn endpoint_for(base_url: &Url, relative_path: &str) -> Result<Url, LibraryAdapterError> {
        if !relative_path.starts_with('/')
            || relative_path.contains("://")
            || relative_path.contains(['?', '#'])
            || relative_path.contains("..")
            || relative_path.chars().any(char::is_control)
        {
            return Err(LibraryAdapterError::InvalidBaseUrl);
        }
        let mut endpoint = base_url.clone();
        let base_path = endpoint.path().trim_end_matches('/');
        let path = format!("{base_path}{relative_path}");
        endpoint.set_path(&path);
        endpoint.set_query(None);
        endpoint.set_fragment(None);
        Ok(endpoint)
    }

    fn map_parse_error(error: LibraryReadParseError) -> LibraryAdapterError {
        match error {
            LibraryReadParseError::LoginHtml => LibraryAdapterError::SessionExpired,
            LibraryReadParseError::UnexpectedHtml => LibraryAdapterError::UnexpectedDeployment,
            other => LibraryAdapterError::Parse(other),
        }
    }
}

impl fmt::Debug for LibraryReadAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryReadAdapter")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("profile", &self.profile)
            .finish()
    }
}

/// Read-only adapter for the independent socket-status endpoint.
///
/// The socket service is hosted by `app.cs.tsinghua.edu.cn` in the observed
/// deployment, while the seat inventory is reached through a library
/// WebVPN mapping.  Keeping this adapter separate prevents a valid
/// `data.list` response from the inventory service from being mistaken for a
/// socket response.  The adapter accepts an opaque base URL so a caller can
/// supply an INFO/WebVPN mapping without exposing its mapping token to a
/// request plan; the production convenience constructor uses the observed
/// direct origin.
pub struct LibrarySocketStatusAdapter {
    base_url: Url,
    transport: CampusHttpTransport,
    profile: LibraryReadProfile,
}

impl LibrarySocketStatusAdapter {
    /// Builds a reader against the observed direct campus-app origin.
    pub fn for_app_service(transport: CampusHttpTransport) -> Result<Self, LibraryAdapterError> {
        let base_url = Url::parse(LIBRARY_SOCKET_STATUS_ORIGIN)
            .map_err(|_| LibraryAdapterError::InvalidBaseUrl)?;
        Self::try_with_transport(base_url, transport)
    }

    /// Builds a reader with a caller-provided origin or opaque WebVPN
    /// mapping, while retaining the caller's Cookie jar.
    pub fn try_with_transport(
        base_url: Url,
        transport: CampusHttpTransport,
    ) -> Result<Self, LibraryAdapterError> {
        let base_url = normalize_socket_base_url(validate_socket_base_url(base_url)?)?;
        Ok(Self {
            base_url,
            transport,
            profile: LibraryReadProfile::new(),
        })
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub fn profile(&self) -> LibraryReadProfile {
        self.profile
    }

    pub async fn read_section_status(
        &self,
        section_id: u64,
    ) -> Result<LibrarySocketStatusesDto, LibraryAdapterError> {
        let plan = self.profile.socket_status_request(section_id)?;
        let body = self.execute(&plan).await?;
        parse_socket_status(&body)
            .map(map_socket_status)
            .map_err(LibraryReadAdapter::map_parse_error)
    }

    async fn execute(&self, plan: &LibraryReadRequestPlan) -> Result<String, LibraryAdapterError> {
        let endpoint = self.endpoint(&plan.path)?;
        let expected_path = endpoint.path().to_owned();
        let response = self
            .transport
            .send(
                self.transport
                    .client()
                    .get(endpoint)
                    .query(&plan.query)
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded"),
            )
            .await
            .map_err(|error| LibraryAdapterError::Transport(TransportError::Request(error)))?;
        let status = response.status();
        let final_url = response.url().clone();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let redirect_location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| LibraryAdapterError::Transport(TransportError::Decode(error)))?;
        let response = CampusTextResponse {
            status,
            final_url,
            content_type,
            redirect_location: redirect_location.clone(),
            body,
        };

        let blocked_login_redirect = redirect_location
            .as_deref()
            .is_some_and(|location| looks_like_login_location(&response.final_url, location));
        let cross_origin_response = !same_origin(&self.base_url, &response.final_url)
            || redirect_location.as_deref().is_some_and(|location| {
                redirect_leaves_origin(&self.base_url, &response.final_url, location)
            });
        let redirect_outside_contract = redirect_location
            .as_deref()
            .and_then(|location| resolve_location(&response.final_url, location))
            .is_some_and(|location| {
                same_origin(&self.base_url, &location)
                    && (location.path() != expected_path
                        || !query_matches(plan.query_parameters(), &location))
            });

        if response.status == StatusCode::UNAUTHORIZED
            || response.status == StatusCode::FORBIDDEN
            || is_library_login_response(&response)
            || blocked_login_redirect
        {
            return Err(LibraryAdapterError::SessionExpired);
        }
        if cross_origin_response {
            return Err(LibraryAdapterError::UnexpectedOrigin);
        }
        if response.status != StatusCode::OK {
            return Err(LibraryAdapterError::HttpStatus {
                status: response.status,
            });
        }
        if response.final_url.path() != expected_path
            || !query_matches(plan.query_parameters(), &response.final_url)
            || redirect_outside_contract
            || !path_within_base(&self.base_url, &response.final_url)
        {
            return Err(LibraryAdapterError::UnexpectedPath);
        }
        if looks_like_html(&response.body) {
            return Err(LibraryAdapterError::UnexpectedDeployment);
        }
        Ok(response.body)
    }

    fn endpoint(&self, relative_path: &str) -> Result<Url, LibraryAdapterError> {
        if !relative_path.starts_with('/')
            || relative_path.contains("://")
            || relative_path.contains(['?', '#'])
            || relative_path.contains("..")
            || relative_path.chars().any(char::is_control)
        {
            return Err(LibraryAdapterError::InvalidBaseUrl);
        }
        let mut endpoint = self.base_url.clone();
        let base_path = endpoint.path().trim_end_matches('/');
        let path = format!("{base_path}{relative_path}");
        endpoint.set_path(&path);
        endpoint.set_query(None);
        endpoint.set_fragment(None);
        Ok(endpoint)
    }
}

impl fmt::Debug for LibrarySocketStatusAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibrarySocketStatusAdapter")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("profile", &self.profile)
            .finish()
    }
}

fn map_area_tree(tree: LibraryAreaTree) -> LibraryAreaTreeDto {
    LibraryAreaTreeDto {
        areas: tree.areas.into_iter().map(map_area).collect(),
    }
}

fn map_area(area: LibraryArea) -> LibraryAreaDto {
    LibraryAreaDto {
        id: area.id,
        name: area.name,
        name_merge: area.name_merge,
        english_name: area.english_name,
        english_name_merge: area.english_name_merge,
        is_valid: area.is_valid,
        total_count: area.total_count,
        unavailable_space: area.unavailable_space,
        available_count: area.available_count,
        point_x: area.point_x,
        point_y: area.point_y,
        child_areas: area.child_areas.into_iter().map(map_area).collect(),
    }
}

fn map_day_segments(segments: LibraryDaySegments) -> LibraryDaySegmentsDto {
    LibraryDaySegmentsDto {
        segments: segments
            .segments
            .into_iter()
            .map(|segment| LibraryDaySegmentDto {
                day: segment.day,
                start_time: segment.start_time,
                end_time: segment.end_time,
                id: segment.id,
            })
            .collect(),
    }
}

fn map_seat_availability(availability: LibrarySeatAvailability) -> LibrarySeatAvailabilityDto {
    LibrarySeatAvailabilityDto {
        seats: availability
            .seats
            .into_iter()
            .map(|seat| LibrarySeatDto {
                id: seat.id,
                name: seat.name,
                status: seat.status,
                area_type: seat.area_type,
                is_valid: seat.status == 1,
            })
            .collect(),
    }
}

fn map_socket_status(statuses: LibrarySocketStatuses) -> LibrarySocketStatusesDto {
    LibrarySocketStatusesDto {
        records: statuses
            .records
            .into_iter()
            .map(|record| LibrarySocketStatusRecordDto {
                seat_id: record.seat_id,
                status: record.status,
            })
            .collect(),
    }
}

pub(crate) fn validate_library_base_url(base_url: Url) -> Result<Url, LibraryAdapterError> {
    if !matches!(base_url.scheme(), "http" | "https")
        || base_url.host_str().is_none()
        || !base_url.username().is_empty()
        || base_url.password().is_some()
        || base_url.query().is_some()
        || base_url.fragment().is_some()
        || !safe_base_path(base_url.path())
    {
        return Err(LibraryAdapterError::InvalidBaseUrl);
    }
    Ok(base_url)
}

pub(crate) fn validate_socket_base_url(base_url: Url) -> Result<Url, LibraryAdapterError> {
    if !matches!(base_url.scheme(), "http" | "https")
        || base_url.host_str().is_none()
        || !base_url.username().is_empty()
        || base_url.password().is_some()
        || base_url.query().is_some()
        || base_url.fragment().is_some()
        || !safe_base_path(base_url.path())
    {
        return Err(LibraryAdapterError::InvalidBaseUrl);
    }
    Ok(base_url)
}

fn safe_base_path(path: &str) -> bool {
    !path.contains(['\\', '?', '#'])
        && !path.contains("..")
        && !path.chars().any(char::is_control)
        && !invalid_percent_encoding(path)
        && !path_contains_encoded_escape(path)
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

pub(crate) fn normalize_library_base_url(mut base_url: Url) -> Result<Url, LibraryAdapterError> {
    let path = base_url.path().trim_end_matches('/');
    if let Some(root) = path.strip_suffix(LIBRARY_HOME_PATH) {
        let normalized = if root.is_empty() {
            "/".to_owned()
        } else {
            format!("{root}/")
        };
        base_url.set_path(&normalized);
    }
    Ok(base_url)
}

pub(crate) fn normalize_socket_base_url(mut base_url: Url) -> Result<Url, LibraryAdapterError> {
    let path = base_url.path().trim_end_matches('/');
    let normalized = if path.is_empty() {
        "/".to_owned()
    } else {
        path.to_owned()
    };
    base_url.set_path(&normalized);
    base_url.set_query(None);
    base_url.set_fragment(None);
    Ok(base_url)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryRecordKind {
    Area,
    DaySegment,
    Seat,
    SocketStatus,
}

impl fmt::Display for LibraryRecordKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Area => "area",
            Self::DaySegment => "day segment",
            Self::Seat => "seat",
            Self::SocketStatus => "socket status",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryRecordIssue {
    NotObject,
    MissingField,
    WrongType { expected: &'static str },
    EmptyValue,
    InvalidValue,
}

/// Errors are classified before a response crosses into a higher layer.
///
/// No variant stores the response body. This avoids retaining an HTML login
/// page, a server echo, or any other untrusted response in an error DTO.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LibraryReadParseError {
    #[error("library response is an HTML login page")]
    LoginHtml,

    #[error("library response is an unrecognized HTML page")]
    UnexpectedHtml,

    #[error("library response body is empty")]
    EmptyBody,

    #[error("library response is malformed JSON: {message}")]
    MalformedJson { message: String },

    #[error("library response root must be an object")]
    InvalidRoot,

    #[error("library response contains an explicit failure envelope")]
    FailureEnvelope,

    #[error("library response is missing {field}")]
    MissingData { field: &'static str },

    #[error("library response field {field} must be an object")]
    InvalidEnvelope { field: &'static str },

    #[error("library {collection} list has an invalid shape; expected {expected}")]
    InvalidCollection {
        collection: LibraryRecordKind,
        expected: &'static str,
    },

    #[error("library {collection} record {index} is invalid in {field}: {issue:?}")]
    InvalidRecord {
        collection: LibraryRecordKind,
        index: usize,
        field: String,
        issue: LibraryRecordIssue,
    },

    #[error("library {collection} record {index} conflicts with a previous identifier")]
    ConflictingIdentifier {
        collection: LibraryRecordKind,
        index: usize,
    },
}

/// Parses the root library response from `/api.php/areas/1/tree/1`.
///
/// The root list endpoint returns `data.list` as an array of libraries. The
/// floor and date-section endpoints use a different shape and are parsed by
/// [`parse_area_children`] and [`parse_area_for_day`]. Keeping these parsers
/// separate prevents a valid envelope from the wrong route from becoming a
/// false success.
pub fn parse_area_tree(body: &str) -> Result<LibraryAreaTree, LibraryReadParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        let list = decode_data_list(body)?;
        let values = list
            .as_array()
            .ok_or(LibraryReadParseError::InvalidCollection {
                collection: LibraryRecordKind::Area,
                expected: "data.list to be an array",
            })?;
        let areas = parse_area_values(values)?;

        Ok(LibraryAreaTree { areas })
    })
}

/// Parses the floor list from `/api.php/areas/{library_id}`.
///
/// The service wraps this response as `data.list.childArea`. The returned
/// records are floors, while their optional nested `childArea` values remain
/// available because the upstream service uses the same area record shape at
/// every level.
pub fn parse_area_children(body: &str) -> Result<LibraryAreaTree, LibraryReadParseError> {
    parse_child_area_tree(body)
}

/// Parses the date-specific section list from
/// `/api.php/areas/{floor_id}/date/{YYYY-MM-DD}`.
///
/// This has the same wire envelope as the floor endpoint, but it is kept as a
/// named parser so the request route and its response shape stay explicit at
/// the adapter boundary.
pub fn parse_area_for_day(body: &str) -> Result<LibraryAreaTree, LibraryReadParseError> {
    parse_child_area_tree(body)
}

fn parse_child_area_tree(body: &str) -> Result<LibraryAreaTree, LibraryReadParseError> {
    let list = decode_data_list(body)?;
    let object = list
        .as_object()
        .ok_or(LibraryReadParseError::InvalidCollection {
            collection: LibraryRecordKind::Area,
            expected: "data.list to be an object with childArea",
        })?;
    let child_area = object
        .get("childArea")
        .ok_or(LibraryReadParseError::MissingData {
            field: "data.list.childArea",
        })?;
    let child_area = child_area
        .as_array()
        .ok_or(LibraryReadParseError::InvalidCollection {
            collection: LibraryRecordKind::Area,
            expected: "data.list.childArea to be an array",
        })?;
    let areas = parse_area_values(child_area)?;

    Ok(LibraryAreaTree { areas })
}

/// Parses the observed day-segment list under data.list.
pub fn parse_day_segments(body: &str) -> Result<LibraryDaySegments, LibraryReadParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        let list = decode_data_list(body)?;
        let values = list
            .as_array()
            .ok_or(LibraryReadParseError::InvalidCollection {
                collection: LibraryRecordKind::DaySegment,
                expected: "data.list to be an array",
            })?;

        let segments = values
            .iter()
            .enumerate()
            .map(|(index, value)| parse_day_segment(value, index))
            .collect::<Result<Vec<_>, _>>()?;

        let segments =
            unique_library_records(segments, LibraryRecordKind::DaySegment, |segment| {
                (segment.day.clone(), segment.id)
            })?;
        Ok(LibraryDaySegments { segments })
    })
}

/// Parses the observed seat list under data.list.
pub fn parse_seat_availability(
    body: &str,
) -> Result<LibrarySeatAvailability, LibraryReadParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        let list = decode_data_list(body)?;
        let values = list
            .as_array()
            .ok_or(LibraryReadParseError::InvalidCollection {
                collection: LibraryRecordKind::Seat,
                expected: "data.list to be an array",
            })?;

        let seats = values
            .iter()
            .enumerate()
            .map(|(index, value)| parse_seat(value, index))
            .collect::<Result<Vec<_>, _>>()?;

        let seats = unique_library_records(seats, LibraryRecordKind::Seat, |seat| seat.id)?;
        Ok(LibrarySeatAvailability { seats })
    })
}

/// Parses the direct socket endpoint response.
///
/// Unlike the seat inventory routes, the observed socket endpoint returns a
/// top-level JSON array.  Keeping that distinction explicit is important:
/// `{"data":{"list":[]}}` is not a successful socket response, and a
/// business-error object must not become an empty status list.
pub fn parse_socket_status(body: &str) -> Result<LibrarySocketStatuses, LibraryReadParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        let body = strip_utf8_bom(body);
        if looks_like_login_html(body) {
            return Err(LibraryReadParseError::LoginHtml);
        }
        if looks_like_html(body) {
            return Err(LibraryReadParseError::UnexpectedHtml);
        }
        if body.trim().is_empty() {
            return Err(LibraryReadParseError::EmptyBody);
        }

        let root: Value =
            serde_json::from_str(body).map_err(|error| LibraryReadParseError::MalformedJson {
                message: error.to_string(),
            })?;
        let values = match root {
            Value::Array(values) => values,
            Value::Object(object) if has_socket_failure_marker(&object) => {
                return Err(LibraryReadParseError::FailureEnvelope);
            }
            _ => {
                return Err(LibraryReadParseError::InvalidCollection {
                    collection: LibraryRecordKind::SocketStatus,
                    expected: "response root to be an array",
                });
            }
        };

        let records = values
            .iter()
            .enumerate()
            .map(|(index, value)| parse_socket_status_record(value, index))
            .collect::<Result<Vec<_>, _>>()?;
        let records = unique_library_records(records, LibraryRecordKind::SocketStatus, |record| {
            record.seat_id
        })?;
        Ok(LibrarySocketStatuses { records })
    })
}

fn parse_socket_status_record(
    value: &Value,
    index: usize,
) -> Result<LibrarySocketStatusRecord, LibraryReadParseError> {
    let object = value.as_object().ok_or_else(|| {
        invalid_record(
            LibraryRecordKind::SocketStatus,
            index,
            "<record>",
            LibraryRecordIssue::NotObject,
        )
    })?;
    let seat_id = required_u64(
        object,
        "seatId",
        LibraryRecordKind::SocketStatus,
        index,
        true,
    )?;
    let status_text = required_text(object, "status", LibraryRecordKind::SocketStatus, index)?;
    let status = match status_text.as_str() {
        "available" => LibrarySocketState::Available,
        "unavailable" => LibrarySocketState::Unavailable,
        "unknown" => LibrarySocketState::Unknown,
        _ => {
            return Err(invalid_record(
                LibraryRecordKind::SocketStatus,
                index,
                "status",
                LibraryRecordIssue::InvalidValue,
            ));
        }
    };

    Ok(LibrarySocketStatusRecord { seat_id, status })
}

fn decode_data_list(body: &str) -> Result<Value, LibraryReadParseError> {
    let body = strip_utf8_bom(body);
    if looks_like_login_html(body) {
        return Err(LibraryReadParseError::LoginHtml);
    }
    if looks_like_html(body) {
        return Err(LibraryReadParseError::UnexpectedHtml);
    }
    if body.trim().is_empty() {
        return Err(LibraryReadParseError::EmptyBody);
    }

    let root: Value =
        serde_json::from_str(body).map_err(|error| LibraryReadParseError::MalformedJson {
            message: error.to_string(),
        })?;
    let root = root.as_object().ok_or(LibraryReadParseError::InvalidRoot)?;
    if has_explicit_failure_marker(root) {
        return Err(LibraryReadParseError::FailureEnvelope);
    }
    let data = root
        .get("data")
        .ok_or(LibraryReadParseError::MissingData { field: "data" })?;
    let data = data
        .as_object()
        .ok_or(LibraryReadParseError::InvalidEnvelope { field: "data" })?;
    let list = data
        .get("list")
        .ok_or(LibraryReadParseError::MissingData { field: "data.list" })?;

    Ok(list.clone())
}

fn has_socket_failure_marker(root: &Map<String, Value>) -> bool {
    has_explicit_failure_marker(root)
        || root.get("error").is_some_and(is_error_marker)
        || root
            .get("message")
            .and_then(Value::as_str)
            .is_some_and(is_failure_text)
}

/// The library service normally exposes only `data.list`. If a deployment or
/// proxy adds a conventional failure marker alongside that field, do not let
/// an empty list turn that failure into a successful empty result. A boolean
/// `result: false` is included because several campus JSON envelopes use
/// `result` instead of `success`; numeric `status: 0` remains untouched
/// because the campus services use zero for success in some legacy envelopes.
fn has_explicit_failure_marker(root: &Map<String, Value>) -> bool {
    if root.get("success").and_then(Value::as_bool) == Some(false)
        || root.get("result").and_then(Value::as_bool) == Some(false)
        || root.get("status").and_then(Value::as_bool) == Some(false)
        || root
            .get("unavailable")
            .is_some_and(is_positive_failure_flag)
    {
        return true;
    }

    for field in [
        "result",
        "status",
        "message",
        "msg",
        "error",
        "errorMessage",
    ] {
        if root
            .get(field)
            .and_then(Value::as_str)
            .is_some_and(is_failure_text)
        {
            return true;
        }
    }

    if root.get("error").is_some_and(is_error_marker) {
        return true;
    }

    if ["code", "status"]
        .iter()
        .filter_map(|field| root.get(*field))
        .filter_map(parse_i64)
        .any(|code| code < 0 || (400..=599).contains(&code))
    {
        return true;
    }

    // Some gateways preserve the service failure envelope below `data` while
    // still adding an empty `list` for compatibility. Inspect only the
    // envelope markers in that nested object; a normal `{list: []}` remains a
    // valid empty result.
    root.get("data")
        .and_then(Value::as_object)
        .is_some_and(has_nested_failure_marker)
}

fn has_nested_failure_marker(data: &Map<String, Value>) -> bool {
    data.get("success").and_then(Value::as_bool) == Some(false)
        || data.get("result").and_then(Value::as_bool) == Some(false)
        || data.get("status").and_then(Value::as_bool) == Some(false)
        || data
            .get("unavailable")
            .is_some_and(is_positive_failure_flag)
        || [
            "result",
            "status",
            "message",
            "msg",
            "error",
            "errorMessage",
        ]
        .iter()
        .filter_map(|field| data.get(*field))
        .filter_map(Value::as_str)
        .any(is_failure_text)
        || data.get("error").is_some_and(is_error_marker)
        || ["code", "status"]
            .iter()
            .filter_map(|field| data.get(*field))
            .filter_map(parse_i64)
            .any(|code| code < 0 || (400..=599).contains(&code))
}

fn is_positive_failure_flag(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_i64().is_some_and(|value| value != 0),
        Value::String(value) => {
            let value = value.trim();
            value == "1" || value.eq_ignore_ascii_case("true") || is_failure_text(value)
        }
        _ => false,
    }
}

fn is_error_marker(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_i64().is_none_or(|value| value != 0),
        Value::String(value) => !value.trim().is_empty(),
        Value::Array(values) => !values.is_empty(),
        Value::Object(_) => true,
    }
}

fn is_failure_text(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    matches!(
        value.as_str(),
        "error"
            | "fail"
            | "failed"
            | "failure"
            | "forbidden"
            | "invalid"
            | "unauthorized"
            | "unavailable"
            | "not found"
            | "timeout"
            | "错误"
            | "失败"
            | "无权限"
            | "不可用"
            | "拒绝"
            | "异常"
            | "超时"
    ) || value.starts_with("error ")
        || value.starts_with("error:")
        || value.starts_with("fail ")
        || value.starts_with("fail:")
        || value.starts_with("failed ")
        || value.starts_with("failed:")
        || value.starts_with("failure ")
        || value.starts_with("failure:")
        || value.starts_with("forbidden ")
        || value.starts_with("unauthorized ")
        || value.starts_with("unavailable ")
        || value.starts_with("timeout ")
        || value.contains("失败")
        || value.contains("错误")
        || value.contains("无权限")
        || value.contains("不可用")
        || value.contains("拒绝")
        || value.contains("异常")
        || value.contains("超时")
        || value.contains("failed")
        || value.contains("unavailable")
        || value.contains("not found")
}

fn parse_area_values(values: &[Value]) -> Result<Vec<LibraryArea>, LibraryReadParseError> {
    let areas = values
        .iter()
        .enumerate()
        .map(|(index, value)| parse_area(value, index))
        .collect::<Result<Vec<_>, _>>()?;
    unique_library_records(areas, LibraryRecordKind::Area, |area| area.id)
}

/// Keep the first identical normalized copy, but never silently choose one
/// of two conflicting records. Keys are scoped by the collection: area IDs
/// are checked among siblings and segment IDs within the same day, not
/// across all dates or hierarchy levels.
fn unique_library_records<T, K>(
    records: Vec<T>,
    collection: LibraryRecordKind,
    key: impl Fn(&T) -> K,
) -> Result<Vec<T>, LibraryReadParseError>
where
    T: PartialEq,
    K: Ord,
{
    let mut positions = std::collections::BTreeMap::new();
    let mut unique: Vec<T> = Vec::new();
    for (index, record) in records.into_iter().enumerate() {
        let id = key(&record);
        if let Some(previous) = positions.get(&id).copied() {
            if unique[previous] != record {
                return Err(LibraryReadParseError::ConflictingIdentifier { collection, index });
            }
        } else {
            positions.insert(id, unique.len());
            unique.push(record);
        }
    }
    Ok(unique)
}

fn parse_area(value: &Value, index: usize) -> Result<LibraryArea, LibraryReadParseError> {
    let object = value.as_object().ok_or_else(|| {
        invalid_record(
            LibraryRecordKind::Area,
            index,
            "<record>",
            LibraryRecordIssue::NotObject,
        )
    })?;

    let id = required_u64(object, "id", LibraryRecordKind::Area, index, true)?;
    let name = required_text(object, "name", LibraryRecordKind::Area, index)?;
    let name_merge = optional_text(object, "nameMerge", LibraryRecordKind::Area, index)?;
    let english_name = optional_text(object, "enname", LibraryRecordKind::Area, index)?;
    let english_name_merge = optional_text(object, "ennameMerge", LibraryRecordKind::Area, index)?;
    let is_valid = optional_bool(object, "isValid", LibraryRecordKind::Area, index)?;
    let total_count = optional_u64(object, "TotalCount", LibraryRecordKind::Area, index)?;
    let unavailable_space =
        optional_u64(object, "UnavailableSpace", LibraryRecordKind::Area, index)?;
    let point_x = optional_f64(object, "point_x2", LibraryRecordKind::Area, index)?;
    let point_y = optional_f64(object, "point_y2", LibraryRecordKind::Area, index)?;

    // The reference subtracts the two published counts blindly, so a section
    // the service reports with more unavailable seats than seats in total
    // still reaches its callers (as a negative number that its own floor
    // aggregation then adds up).  That combination is observed live, and it is
    // not a failure of the envelope: the list is well formed and this node is
    // one record inside it.  Refusing the whole directory here turned a
    // readable section list into a hard `library_record` failure.
    //
    // This engine does not repeat the subtraction into an unsigned field, and
    // it does not invent a zero either: "the two counts contradict each other"
    // leaves the number of free seats genuinely unknown, which is the same
    // state an absent count already uses.  A caller that needs a number must
    // read `total_count` and `unavailable_space` themselves.
    let available_count = match (total_count, unavailable_space) {
        (Some(total), Some(unavailable)) => total.checked_sub(unavailable),
        _ => None,
    };

    let (child_field, child_val) = match object.get("childArea") {
        Some(v) => ("childArea", Some(v)),
        None => ("_child", object.get("_child")),
    };
    let child_areas = match child_val {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(values)) => parse_area_values(values)?,
        Some(_) => {
            return Err(invalid_record(
                LibraryRecordKind::Area,
                index,
                child_field,
                LibraryRecordIssue::WrongType { expected: "array" },
            ));
        }
    };

    Ok(LibraryArea {
        id,
        name,
        name_merge,
        english_name,
        english_name_merge,
        is_valid,
        total_count,
        unavailable_space,
        available_count,
        point_x,
        point_y,
        child_areas,
    })
}

fn parse_day_segment(
    value: &Value,
    index: usize,
) -> Result<LibraryDaySegment, LibraryReadParseError> {
    let object = value.as_object().ok_or_else(|| {
        invalid_record(
            LibraryRecordKind::DaySegment,
            index,
            "<record>",
            LibraryRecordIssue::NotObject,
        )
    })?;

    let day_value = required_value(object, "day", LibraryRecordKind::DaySegment, index)?;
    let day = required_day(day_value, LibraryRecordKind::DaySegment, index, "day")?;
    let start_time = required_time(
        object,
        "startTime",
        LibraryRecordKind::DaySegment,
        index,
        &day,
    )?;
    let end_time = required_time(
        object,
        "endTime",
        LibraryRecordKind::DaySegment,
        index,
        &day,
    )?;
    if start_time >= end_time {
        return Err(invalid_record(
            LibraryRecordKind::DaySegment,
            index,
            "endTime",
            LibraryRecordIssue::InvalidValue,
        ));
    }
    let id = required_u64(object, "id", LibraryRecordKind::DaySegment, index, true)?;

    Ok(LibraryDaySegment {
        day,
        start_time,
        end_time,
        id,
    })
}

fn parse_seat(value: &Value, index: usize) -> Result<LibrarySeat, LibraryReadParseError> {
    let object = value.as_object().ok_or_else(|| {
        invalid_record(
            LibraryRecordKind::Seat,
            index,
            "<record>",
            LibraryRecordIssue::NotObject,
        )
    })?;

    let id = required_u64(object, "id", LibraryRecordKind::Seat, index, true)?;
    let name = required_text(object, "name", LibraryRecordKind::Seat, index)?;
    let status = required_i64(object, "status", LibraryRecordKind::Seat, index)?;
    let area_type = required_i64(object, "area_type", LibraryRecordKind::Seat, index)?;

    Ok(LibrarySeat {
        id,
        name,
        status,
        area_type,
    })
}

fn required_value<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
) -> Result<&'a Value, LibraryReadParseError> {
    object
        .get(field)
        .ok_or_else(|| invalid_record(collection, index, field, LibraryRecordIssue::MissingField))
}

fn required_text(
    object: &Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
) -> Result<String, LibraryReadParseError> {
    let value = required_value(object, field, collection, index)?;
    let value = value.as_str().ok_or_else(|| {
        invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::WrongType { expected: "string" },
        )
    })?;
    normalize_required_text(value)
        .ok_or_else(|| invalid_record(collection, index, field, LibraryRecordIssue::EmptyValue))
}

fn optional_text(
    object: &Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
) -> Result<Option<String>, LibraryReadParseError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let value = value.as_str().ok_or_else(|| {
        invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::WrongType { expected: "string" },
        )
    })?;
    Ok(normalize_required_text(value))
}

fn required_u64(
    object: &Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
    require_nonzero: bool,
) -> Result<u64, LibraryReadParseError> {
    let value = required_value(object, field, collection, index)?;
    let parsed = parse_u64(value).ok_or_else(|| {
        invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::WrongType {
                expected: "non-negative integer",
            },
        )
    })?;
    if require_nonzero && parsed == 0 {
        return Err(invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::InvalidValue,
        ));
    }
    Ok(parsed)
}

fn required_i64(
    object: &Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
) -> Result<i64, LibraryReadParseError> {
    let value = required_value(object, field, collection, index)?;
    parse_i64(value).ok_or_else(|| {
        invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::WrongType {
                expected: "integer",
            },
        )
    })
}

fn optional_u64(
    object: &Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
) -> Result<Option<u64>, LibraryReadParseError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    parse_u64(value).map(Some).ok_or_else(|| {
        invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::WrongType {
                expected: "non-negative integer",
            },
        )
    })
}

fn optional_f64(
    object: &Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
) -> Result<Option<f64>, LibraryReadParseError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    parse_f64(value).map(Some).ok_or_else(|| {
        invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::WrongType { expected: "number" },
        )
    })
}

fn optional_bool(
    object: &Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
) -> Result<Option<bool>, LibraryReadParseError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    parse_bool(value).map(Some).ok_or_else(|| {
        invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::WrongType {
                expected: "boolean or 0/1",
            },
        )
    })
}

fn required_day(
    value: &Value,
    collection: LibraryRecordKind,
    index: usize,
    field: &'static str,
) -> Result<String, LibraryReadParseError> {
    let value = value.as_str().ok_or_else(|| {
        invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::WrongType {
                expected: "YYYY-MM-DD string",
            },
        )
    })?;
    normalize_day(value)
        .ok_or_else(|| invalid_record(collection, index, field, LibraryRecordIssue::InvalidValue))
}

fn required_time(
    object: &Map<String, Value>,
    field: &'static str,
    collection: LibraryRecordKind,
    index: usize,
    expected_day: &str,
) -> Result<String, LibraryReadParseError> {
    let value = required_value(object, field, collection, index)?;
    let raw = match value {
        Value::String(value) => value.as_str(),
        Value::Object(object) => {
            let date = object.get("date").ok_or_else(|| {
                invalid_record(
                    collection,
                    index,
                    format!("{field}.date"),
                    LibraryRecordIssue::MissingField,
                )
            })?;
            date.as_str().ok_or_else(|| {
                invalid_record(
                    collection,
                    index,
                    format!("{field}.date"),
                    LibraryRecordIssue::WrongType { expected: "string" },
                )
            })?
        }
        _ => {
            return Err(invalid_record(
                collection,
                index,
                field,
                LibraryRecordIssue::WrongType {
                    expected: "string or object with date",
                },
            ));
        }
    };
    let raw = raw.trim();
    if value.is_string()
        && matches!(raw.as_bytes().get(10), Some(b' ' | b'T'))
        && raw.get(..10) != Some(expected_day)
    {
        return Err(invalid_record(
            collection,
            index,
            field,
            LibraryRecordIssue::InvalidValue,
        ));
    }
    let candidate = normalize_wire_time(raw);
    normalize_time(candidate.as_deref().unwrap_or_default())
        .ok_or_else(|| invalid_record(collection, index, field, LibraryRecordIssue::InvalidValue))
}

fn parse_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(value) => value.trim().parse().ok(),
        _ => None,
    }
}

fn parse_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(value) => value.trim().parse().ok(),
        _ => None,
    }
}

fn parse_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64().filter(|value| value.is_finite()),
        Value::String(value) => value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite()),
        _ => None,
    }
}

fn parse_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(value) => Some(*value),
        Value::Number(number) => match number.as_i64()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        Value::String(value) => match value.trim().to_ascii_lowercase().as_str() {
            "0" | "false" => Some(false),
            "1" | "true" => Some(true),
            _ => None,
        },
        _ => None,
    }
}

fn normalize_required_text(value: &str) -> Option<String> {
    let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    (!normalized.is_empty()).then_some(normalized)
}

fn normalize_day_for_request(value: &str) -> Result<String, LibraryRequestError> {
    normalize_day(value).ok_or_else(|| LibraryRequestError::InvalidDay {
        value: value.trim().to_owned(),
    })
}

fn normalize_time_for_request(
    value: &str,
    field: &'static str,
) -> Result<String, LibraryRequestError> {
    normalize_time(value).ok_or_else(|| LibraryRequestError::InvalidTime {
        field,
        value: value.trim().to_owned(),
    })
}

fn normalize_day(value: &str) -> Option<String> {
    let value = value.trim();
    if value.len() != 10 || !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return None;
    }

    let year = value[0..4].parse::<u32>().ok()?;
    let month = value[5..7].parse::<u32>().ok()?;
    let day = value[8..10].parse::<u32>().ok()?;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => return None,
    };
    (day > 0 && day <= days_in_month).then_some(value.to_owned())
}

fn normalize_time(value: &str) -> Option<String> {
    let value = value.trim();
    if !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    let valid_shape = (value.len() == 5
        && bytes[2] == b':'
        && bytes[..2].iter().all(u8::is_ascii_digit)
        && bytes[3..].iter().all(u8::is_ascii_digit))
        || (value.len() == 8
            && bytes[2] == b':'
            && bytes[5] == b':'
            && bytes[..2].iter().all(u8::is_ascii_digit)
            && bytes[3..5].iter().all(u8::is_ascii_digit)
            && bytes[6..].iter().all(u8::is_ascii_digit));
    if !valid_shape {
        return None;
    }

    let hour = value[0..2].parse::<u32>().ok()?;
    let minute = value[3..5].parse::<u32>().ok()?;
    let second = if value.len() == 8 {
        value[6..8].parse::<u32>().ok()?
    } else {
        0
    };
    if hour >= 24 || minute >= 60 || second >= 60 {
        return None;
    }

    Some(value[0..5].to_owned())
}

fn normalize_wire_time(value: &str) -> Option<String> {
    let value = value.trim();
    if value.len() >= 16 && value.is_ascii() && normalize_day(&value[..10]).is_some() {
        let separator = value.as_bytes()[10];
        if matches!(separator, b' ' | b'T') {
            // PHP's date object carries a complete naive datetime, often
            // with six fractional digits. Validate all of it before reducing
            // to the minute-level selector; truncation must not hide invalid
            // seconds, an unsupported offset, or trailing garbage.
            let suffix = &value[11..];
            let time = if let Some((time, fraction)) = suffix.split_once('.') {
                if time.len() != 8
                    || fraction.is_empty()
                    || fraction.len() > 9
                    || !fraction.bytes().all(|b| b.is_ascii_digit())
                {
                    return None;
                }
                time
            } else {
                suffix
            };
            return normalize_time(time);
        }
    }
    Some(value.to_owned())
}

fn is_leap_year(year: u32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn checked_identifier(value: u64, field: &'static str) -> Result<u64, LibraryRequestError> {
    (value > 0)
        .then_some(value)
        .ok_or(LibraryRequestError::InvalidIdentifier { field })
}

fn invalid_record(
    collection: LibraryRecordKind,
    index: usize,
    field: impl Into<String>,
    issue: LibraryRecordIssue,
) -> LibraryReadParseError {
    LibraryReadParseError::InvalidRecord {
        collection,
        index,
        field: field.into(),
        issue,
    }
}

pub(crate) fn is_library_login_response(response: &CampusTextResponse) -> bool {
    let body_signal = looks_like_login_html(&response.body);
    let url_signal = looks_like_login_url(&response.final_url);

    body_signal || url_signal
}

/// Login check for endpoints that legitimately return HTML through WebVPN
/// (such as `/home/web/f_second` and `/user/index/book`). Unlike JSON APIs,
/// WebVPN-wrapped HTML pages always contain `"webvpn"` and `<input>`/`<title>`
/// elements even when authenticated, so only explicit Identity/session markers
/// or login URLs indicate an expired session.
pub(crate) fn is_library_html_login_response(response: &CampusTextResponse) -> bool {
    let body = strip_utf8_bom(&response.body);
    let lower = body.trim_start().to_ascii_lowercase();
    let identity_form = contains_any(
        &lower,
        &[
            "name=\"i_user\"",
            "name='i_user'",
            "id=\"i_user\"",
            "id='i_user'",
        ],
    ) && contains_any(
        &lower,
        &[
            "name=\"i_pass\"",
            "name='i_pass'",
            "id=\"i_pass\"",
            "id='i_pass'",
        ],
    );
    let explicit_session_marker = contains_any(
        &lower,
        &[
            "登录失效",
            "会话已过期",
            "请先登录",
            "重新登录",
            "session expired",
            "login required",
            "authentication required",
        ],
    );
    let login_route_marker = lower.contains("/do/off/ui/auth/login");
    identity_form
        || explicit_session_marker
        || login_route_marker
        || looks_like_login_url(&response.final_url)
}

pub(crate) fn looks_like_login_location(base_url: &Url, location: &str) -> bool {
    let Ok(url) = Url::parse(location).or_else(|_| base_url.join(location)) else {
        return false;
    };
    looks_like_login_url(&url)
}

pub(crate) fn same_origin(base_url: &Url, candidate: &Url) -> bool {
    base_url.scheme() == candidate.scheme()
        && base_url.host_str() == candidate.host_str()
        && base_url.port_or_known_default() == candidate.port_or_known_default()
        && candidate.username().is_empty()
        && candidate.password().is_none()
}

pub(crate) fn redirect_leaves_origin(base_url: &Url, response_url: &Url, location: &str) -> bool {
    let Some(candidate) = resolve_location(response_url, location) else {
        return true;
    };
    !same_origin(base_url, &candidate)
}

pub(crate) fn resolve_location(response_url: &Url, location: &str) -> Option<Url> {
    if invalid_percent_encoding(location) {
        return None;
    }
    Url::parse(location)
        .or_else(|_| response_url.join(location))
        .ok()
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

pub(crate) fn path_within_base(base_url: &Url, candidate: &Url) -> bool {
    let base_path = base_url.path().trim_end_matches('/');
    base_path.is_empty()
        || base_path == "/"
        || candidate.path() == base_path
        || candidate.path().starts_with(&format!("{base_path}/"))
}

pub(crate) fn query_matches(expected: &[(String, String)], candidate: &Url) -> bool {
    let mut expected = expected
        .iter()
        .map(|(key, value)| (key.as_str().to_owned(), value.as_str().to_owned()))
        .collect::<Vec<_>>();
    let mut actual = candidate
        .query_pairs()
        .filter(|(key, value)| {
            // WebVPN proxies append `?vpn-12-o2-...` (empty value) to proxied responses.
            !(value.is_empty()
                && key.starts_with("vpn-")
                && !expected.iter().any(|(ek, _)| ek == key.as_ref()))
        })
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    expected.sort_unstable();
    actual.sort_unstable();
    expected == actual
}

fn looks_like_login_html(body: &str) -> bool {
    let body = strip_utf8_bom(body);
    let lower = body.trim_start().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }

    // These markers are specific enough to identify the identity/WebVPN
    // form or an explicit expired-session response. Do not treat every HTML
    // document containing the word "auth" as a login page.
    let identity_form = (contains_any(
        &lower,
        &[
            "name=\"i_user\"",
            "name='i_user'",
            "id=\"i_user\"",
            "id='i_user'",
        ],
    )) && contains_any(
        &lower,
        &[
            "name=\"i_pass\"",
            "name='i_pass'",
            "id=\"i_pass\"",
            "id='i_pass'",
        ],
    );
    let explicit_session_marker = contains_any(
        &lower,
        &[
            "登录失效",
            "会话已过期",
            "请先登录",
            "重新登录",
            "session expired",
            "login required",
            "authentication required",
        ],
    );
    let login_route_marker = lower.contains("/do/off/ui/auth/login");
    let html = looks_like_html(body);
    let form_or_input = lower.contains("<form") || lower.contains("<input");
    let login_word = contains_any(&lower, &["login", "登录", "统一身份认证"]);
    let title_login = lower.contains("<title") && login_word;
    let webvpn_form = lower.contains("webvpn") && form_or_input;

    if !html {
        return explicit_session_marker || login_route_marker;
    }

    identity_form
        || explicit_session_marker
        || login_route_marker
        || title_login
        || webvpn_form
        || (form_or_input && login_word)
}

fn looks_like_login_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path == "/login"
        || path.ends_with("/login")
        || path.contains("/login/")
        || path.contains("/do/off/ui/auth/login")
}

fn contains_any(value: &str, markers: &[&str]) -> bool {
    markers.iter().any(|marker| value.contains(marker))
}

fn strip_utf8_bom(body: &str) -> &str {
    body.strip_prefix('\u{feff}').unwrap_or(body)
}

pub(crate) fn looks_like_html(body: &str) -> bool {
    let lower = strip_utf8_bom(body).trim_start().to_ascii_lowercase();
    lower.starts_with("<!doctype html")
        || lower.starts_with("<html")
        || lower.starts_with("<head")
        || lower.starts_with("<body")
        || lower.starts_with("<form")
        || lower.starts_with("<input")
        || lower.starts_with("<meta")
        || lower.starts_with("<title")
        // A fragment response — the reservation list is a full page, but a
        // truncated or partial answer begins at a table or row instead. Reading
        // one of those as JSON would mean reporting a parse error where the page
        // itself was never the service's answer.
        || lower.starts_with("<table")
        || lower.starts_with("<tbody")
        || lower.starts_with("<tr")
        || lower.starts_with("<div")
}

#[cfg(test)]
mod seat_booking_fix_tests {
    use super::*;

    #[test]
    fn parse_area_tree_reads_live_underscore_child_hierarchy() {
        let live_json = r#"{
            "status": 1,
            "msg": "获取区域信息",
            "data": {
                "list": [
                    {
                        "id": 35,
                        "name": "北馆(李文正馆)",
                        "enname": "Main Library North Section",
                        "nameMerge": "北馆(李文正馆)",
                        "ennameMerge": "Main Library North Section",
                        "isValid": 1,
                        "_child": [
                            {
                                "id": 36,
                                "name": "一层",
                                "isValid": 0,
                                "_child": [
                                    {
                                        "id": 45,
                                        "name": "北馆一层A区",
                                        "isValid": 1,
                                        "TotalCount": 50,
                                        "UnavailableSpace": 12
                                    }
                                ]
                            }
                        ]
                    }
                ]
            }
        }"#;
        let tree = parse_area_tree(live_json).expect("live area tree with _child");
        assert_eq!(tree.areas.len(), 1);
        assert_eq!(tree.areas[0].id, 35);
        assert_eq!(tree.areas[0].child_areas.len(), 1);
        assert_eq!(tree.areas[0].child_areas[0].id, 36);
        assert_eq!(tree.areas[0].child_areas[0].child_areas.len(), 1);
        assert_eq!(tree.areas[0].child_areas[0].child_areas[0].id, 45);
        assert_eq!(
            tree.areas[0].child_areas[0].child_areas[0].available_count,
            Some(38)
        );
    }

    #[test]
    fn query_matches_ignores_webvpn_injected_vpn_param() {
        let with_vpn = Url::parse(
            "https://webvpn.tsinghua.edu.cn/https/token/api.php/areas/1/tree/1?vpn-12-o2-info.tsinghua.edu.cn",
        )
        .expect("url");
        assert!(query_matches(&[], &with_vpn));

        let with_params_and_vpn = Url::parse(
            "https://webvpn.tsinghua.edu.cn/https/token/api.php/spaces_old?area=45&segment=1682914&vpn-12-o2-info.tsinghua.edu.cn",
        )
        .expect("url");
        let expected = vec![
            ("area".to_owned(), "45".to_owned()),
            ("segment".to_owned(), "1682914".to_owned()),
        ];
        assert!(query_matches(&expected, &with_params_and_vpn));

        let with_foreign = Url::parse(
            "https://webvpn.tsinghua.edu.cn/https/token/api.php/areas/1/tree/1?extra=1",
        )
        .expect("url");
        assert!(!query_matches(&[], &with_foreign));
    }
}
