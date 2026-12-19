//! Read-only sports-venue resources and reservation records (`体育场馆`).
//!
//! The venue booking application is a legacy JSP deployment whose pages carry
//! their data **inside an inline script** rather than in the document text.
//! The slot table is built by `resourceArray.push({…})`, priced by
//! `addCost(…)`, and marked by `markResStatus(…)` / `markStatusColor(…)`; the
//! two limits are `var limitBookCount` and `var limitBookInit`.  This module
//! therefore reads those statements with its own bounded scanner rather than
//! through the crate's element scan, because no element carries the values.
//! The scanner parses the statements' argument lists; it never evaluates them.
//!
//! Four service behaviours shape the module:
//!
//! * **A slot is accepted only when the page's own later statement repeats its
//!   identifier.**  The public reference pairs the `resourceArray.push` entry
//!   with the `resourcesm.put` that follows it *positionally*; this module
//!   pairs them by **equal identifier** instead, which is strictly narrower:
//!   a slot whose hash statement names a different slot is dropped rather than
//!   given a neighbouring slot's hash.
//! * **The unpaid table is read relative to a semantic landmark, never from a
//!   bare index.**  The crate's element scan deliberately refuses positional
//!   indexing, so this module owns the decision and pays for it: the row's
//!   *method cell* is located by its own text (`网上支付` / `现场支付`), and the
//!   four value cells the reference reports sit at fixed distances before it.
//!   A row whose landmark is missing or ambiguous is reported as unrecognized
//!   instead of being read with one column's value standing in for another's.
//!   The action
//!   cell sits two cells after the landmark, and the booking / payment
//!   identifiers are taken from the inline `payNow` / `unsubscribeOnline` /
//!   `unsubscribe` calls it carries — never from an index.
//! * **The paid table has no such landmark**, because its rows carry one
//!   hard-coded method and the reference reads four consecutive cells.  This
//!   module accepts a paid row only through the page's own carrier shape — a
//!   `tr` hidden with `style="display:none"` holding a nested `tbody` whose
//!   first row has the cells — and reports any carrier that does not match as
//!   unrecognized rather than as a short or partly-filled record.
//! * **An account with no reservations is a legitimate empty answer, but only
//!   from a page whose structure proves it.**  A response with no table at all
//!   is an error, never an empty list, and a login or expiry banner is a
//!   session failure.
//!
//! Nothing here places an order, pays, or cancels: this module has no write
//! representation at all, so an unreachable operation cannot be issued by
//! accident.  The captcha and payment routes are deliberately absent.
//!
//! This module reimplements the contract from public reference behavior.  It
//! does not copy source, fixtures, or assets.

use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use reqwest::{StatusCode, Url, header::LOCATION};
use thiserror::Error;

use crate::campus_html::{self, PageClass, RawElement};
use crate::sports_write::SportsWriteAdapterError;
use crate::transport::{CampusHttpTransport, TransportError};

/// The sports-venue roaming selector.
///
/// The venue application is reached through the INFO/WebVPN handoff like the
/// other campus reads, so a proven INFO session is its only prerequisite.
pub const SPORTS_WEBVPN_TARGET: &str = "5539ECF8CD815C7D3F5A8EE0A2D72441";

/// The WebVPN mapping token the selector above resolves to.
pub const SPORTS_MAPPING_TOKEN: &str =
    "77726476706e69737468656265737421a5a70f8834396657761d88e29d51367b6a00";

/// The slot-resource page, which also carries the two reservation limits.
pub const SPORTS_BOOK_PATH: &str = "/gymbook/gymBookAction.do";
/// The slot-detail page, whose inline script carries the slot table.
pub const SPORTS_DETAIL_PATH: &str = "/gymsite/cacheAction.do";
/// The order page, which lists the account's reservations.
pub const SPORTS_PAY_PATH: &str = "/pay/payAction.do";

/// The longest page this module will parse.
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// The longest single string taken out of an inline script.
const MAX_SCRIPT_ARG_BYTES: usize = 256;
/// The most statements of one kind this module will collect from one page.
const MAX_SCRIPT_CALLS: usize = 4096;
/// The most fields this module will read from one object literal.
const MAX_OBJECT_FIELDS: usize = 32;
/// The most slots one resource page may report.
const MAX_RESOURCES: usize = 4096;
/// The most reservation rows one page may report.
const MAX_RECORDS: usize = 4096;
/// The longest date token this module will put into a query.
const MAX_DATE_CHARS: usize = 10;
/// The most digits one venue identifier may carry.
const MAX_ID_DIGITS: usize = 10;

/// The two payment methods the unpaid table prints.  Exactly one of them is
/// present in each reservation row, and it is that row's landmark.
const UNPAID_METHODS: [&str; 2] = ["网上支付", "现场支付"];
/// The method the paid table's rows report.  The page hard-codes it, so it is
/// not a landmark — see the module documentation.
pub const PAID_METHOD: &str = "已支付";

/// The state the phone endpoint answers when the account has configured none.
const NO_PHONE_FLAG: &str = "do_not";

static NEXT_SPORTS_ADAPTER_BINDING: AtomicU64 = AtomicU64::new(1);

/// This module only issues GETs, so a write route cannot be smuggled into a
/// read plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SportsMethod {
    Get,
}

/// The read operations this module models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SportsOperation {
    /// Limits, phone number, and the slot table for one venue and date.
    ReadResources,
    /// The account's unpaid and paid reservation rows.
    ReadRecords,
}

impl SportsOperation {
    /// The label this operation is recorded under.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadResources => "read_resource_list",
            Self::ReadRecords => "read_records",
        }
    }
}

/// A sports-venue read requires an established INFO/WebVPN session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SportsSessionPrerequisite {
    ExistingInfoWebVpnSession,
}

/// A transport-neutral request plan: path and query only, never an absolute
/// WebVPN mapping, Cookie, or account value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SportsRequest {
    pub operation: SportsOperation,
    pub method: SportsMethod,
    pub path: &'static str,
    pub query: String,
    pub webvpn_target: &'static str,
    pub session_prerequisite: SportsSessionPrerequisite,
}

impl SportsRequest {
    pub fn query_string(&self) -> &str {
        &self.query
    }
}

/// Fixed sports-venue route profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SportsProfile;

impl SportsProfile {
    pub const fn standard() -> Self {
        Self
    }

    pub const fn roaming_selector(self) -> &'static str {
        SPORTS_WEBVPN_TARGET
    }

    /// Builds the three reads one resource lookup needs.
    ///
    /// Every caller-supplied value is bounded here, before it can reach a
    /// query string: a venue identifier is digits only, and a date must be a
    /// real `YYYY-MM-DD` calendar day.  A refused value therefore costs no
    /// network round trip.
    pub fn resources_requests(
        self,
        gym_id: &str,
        item_id: &str,
        date: &str,
    ) -> Result<[SportsRequest; 3], SportsAdapterError> {
        let gym_id = venue_identifier(gym_id)?;
        let item_id = venue_identifier(item_id)?;
        let date = calendar_date(date)?;
        let scope = format!("gymnasium_id={gym_id}&item_id={item_id}&time_date={date}");
        Ok([
            SportsRequest {
                operation: SportsOperation::ReadResources,
                method: SportsMethod::Get,
                path: SPORTS_BOOK_PATH,
                query: format!("ms=viewGymBook&viewType=m&{scope}"),
                webvpn_target: SPORTS_WEBVPN_TARGET,
                session_prerequisite: SportsSessionPrerequisite::ExistingInfoWebVpnSession,
            },
            SportsRequest {
                operation: SportsOperation::ReadResources,
                method: SportsMethod::Get,
                path: SPORTS_DETAIL_PATH,
                query: format!("ms=viewBook&userType=1&{scope}"),
                webvpn_target: SPORTS_WEBVPN_TARGET,
                session_prerequisite: SportsSessionPrerequisite::ExistingInfoWebVpnSession,
            },
            SportsRequest {
                operation: SportsOperation::ReadResources,
                method: SportsMethod::Get,
                path: SPORTS_BOOK_PATH,
                query: "ms=hadContactOrNot".to_owned(),
                webvpn_target: SPORTS_WEBVPN_TARGET,
                session_prerequisite: SportsSessionPrerequisite::ExistingInfoWebVpnSession,
            },
        ])
    }

    /// Builds the two reservation-list reads: unpaid first, paid second.
    pub fn records_requests(self) -> [SportsRequest; 2] {
        [
            SportsRequest {
                operation: SportsOperation::ReadRecords,
                method: SportsMethod::Get,
                path: SPORTS_PAY_PATH,
                query: "ms=getOrdersForNopay".to_owned(),
                webvpn_target: SPORTS_WEBVPN_TARGET,
                session_prerequisite: SportsSessionPrerequisite::ExistingInfoWebVpnSession,
            },
            SportsRequest {
                operation: SportsOperation::ReadRecords,
                method: SportsMethod::Get,
                path: SPORTS_PAY_PATH,
                query: "ms=getOrdersForUnpay".to_owned(),
                webvpn_target: SPORTS_WEBVPN_TARGET,
                session_prerequisite: SportsSessionPrerequisite::ExistingInfoWebVpnSession,
            },
        ]
    }
}

/// The two reservation limits the venue page reports.
///
/// `count` is the most fields this account may hold at once, and `init` is the
/// service's own "can I book right now" figure: a value at or below zero means
/// booking is closed, and when `count` is zero `init` is the number of unpaid
/// orders the account already has.  Both meanings are the service's own and
/// are reported verbatim rather than interpreted here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SportsLimits {
    pub count: u32,
    pub init: u32,
}

/// One bookable (or already booked) slot.
#[derive(Clone, PartialEq, Eq)]
pub struct SportsResource {
    /// The slot's own identifier.
    pub res_id: String,
    /// The slot's booking hash.
    ///
    /// It is a single-purpose booking token, so it never appears in a
    /// [`fmt::Debug`] rendering.
    pub res_hash: String,
    /// The service's time-session label, e.g. `20:00-21:00`.
    pub time_session: String,
    /// The court or table the slot belongs to.
    pub field_name: String,
    /// The service's own overlay size, absent when it did not report a
    /// readable number.
    pub overlay_size: Option<u32>,
    /// Whether the service offers this slot for online booking.
    pub can_net_book: bool,
    /// The service's own `addCost` token, preserved verbatim.
    ///
    /// The observed evidence does not establish a unit for this value, so it
    /// is reported as the service wrote it rather than converted into a
    /// currency amount this module cannot justify.
    pub cost: Option<String>,
    /// The order this slot is already attached to, when it is.
    pub book_id: Option<String>,
    /// The service's own lock flag, absent when it did not mark the slot.
    pub locked: Option<bool>,
    /// The user type the service tagged the slot with, when it did.
    pub user_type: Option<String>,
    /// Whether the service marked the slot's payment as settled.
    pub payment_status: Option<bool>,
    /// The venue and item the slot belongs to, in the form the caller named them
    /// when this list was read.
    ///
    /// They are carried so a booking can be built from the read result alone,
    /// rather than from a caller's separate arguments: a slot's own venue and
    /// date are the ones the row came from, and a booking must not be able to mix
    /// one venue's slot with another venue's identifier.
    pub gym_id: String,
    pub item_id: String,
    /// The `YYYY-MM-DD` date this list was read for.
    pub date: String,
    /// The opaque handle that names this slot back to the venue.
    ///
    /// It is minted by the Runtime for the account and the read that produced
    /// this row, and it is the **only** way a booking can name a slot: the
    /// venue's own booking hash, the venue and item identifiers and the date all
    /// stay behind the handle.  A row the venue does not offer for online
    /// booking, or one that came without a hash, carries `None`, because such a
    /// slot cannot be ordered at all.  The parser never fills this in — it is
    /// set by the read that retained the row, so a parser test sees `None`.
    pub selector: Option<String>,
}

/// `res_hash` and `book_id` are single-purpose booking tokens, so `Debug`
/// reports only whether they are present.
impl fmt::Debug for SportsResource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsResource")
            .field("res_id", &self.res_id)
            .field("time_session", &self.time_session)
            .field("field_name", &self.field_name)
            .field("overlay_size", &self.overlay_size)
            .field("can_net_book", &self.can_net_book)
            .field("cost", &self.cost)
            .field("has_res_hash", &!self.res_hash.is_empty())
            .field("has_book_id", &self.book_id.is_some())
            .field("locked", &self.locked)
            .field("user_type", &self.user_type)
            .field("payment_status", &self.payment_status)
            .field("has_selector", &self.selector.is_some())
            .finish()
    }
}

/// One venue's slots for one date, plus the limits and phone number that come
/// with them.
#[derive(Clone, PartialEq, Eq)]
pub struct SportsResources {
    pub count: u32,
    pub init: u32,
    /// The phone number the account has configured, or `None` when the service
    /// answered that it has none.
    pub phone: Option<String>,
    pub data: Vec<SportsResource>,
}

/// The phone number is personal data, so `Debug` reports only its presence.
impl fmt::Debug for SportsResources {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsResources")
            .field("count", &self.count)
            .field("init", &self.init)
            .field("phone_present", &self.phone.is_some())
            .field("slot_count", &self.data.len())
            .finish()
    }
}

/// One reservation row.
///
/// `name`, `field`, `time`, `price` and `method` are the service's own text
/// and are preserved verbatim: the evidence does not establish a unit for the
/// price, so it is not converted into an amount.
#[derive(Clone, PartialEq, Eq)]
pub struct SportsReservationRecord {
    /// The venue the reference labels as the reservation's name.
    pub name: String,
    /// The court or table reserved.
    pub field: String,
    /// The service's time-session label.
    pub time: String,
    /// The service's own price text.
    pub price: String,
    /// The service's payment method, or [`PAID_METHOD`] for a settled row.
    pub method: String,
    /// The service's booking timestamp, when the row carried one.
    pub book_timestamp: Option<i64>,
    /// The booking identifier, present only when the row offers a cancellation.
    pub book_id: Option<String>,
    /// The payment identifier, present only when the row offers a payment.
    pub pay_id: Option<String>,
    /// The opaque handle that names this row back to the venue.
    ///
    /// It is minted by the Runtime for the account and the read that produced
    /// this row, and the venue's own booking identifier stays behind it.  A row
    /// the service printed without a cancellation control carries `None`, which
    /// is the service's own statement about that reservation rather than a read
    /// failure.  A raw parse leaves it `None`.
    pub selector: Option<String>,
}

/// The booking and payment identifiers are single-purpose tokens, so `Debug`
/// reports only whether they are present.
impl fmt::Debug for SportsReservationRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsReservationRecord")
            .field("name", &self.name)
            .field("field", &self.field)
            .field("time", &self.time)
            .field("price", &self.price)
            .field("method", &self.method)
            .field("book_timestamp", &self.book_timestamp)
            .field("has_book_id", &self.book_id.is_some())
            .field("has_pay_id", &self.pay_id.is_some())
            .field("has_selector", &self.selector.is_some())
            .finish()
    }
}

/// Parser failures retain only stable positions.  They never keep response
/// bytes, Cookie values, or server echoes.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SportsParseError {
    #[error("sports response body is empty")]
    EmptyBody,

    #[error("sports response is an HTML login page")]
    LoginPage,

    #[error("sports response is an expired or timed-out page")]
    ExpiredPage,

    #[error("sports reservation page does not carry the service's table")]
    MissingTable,

    #[error("sports resource page does not carry the service's booking limits")]
    MissingLimit,

    #[error("sports reservation row {row} is not a shape this client reads")]
    UnrecognizedRow { row: usize },

    #[error("sports slot entry {index} is not a shape this client reads")]
    UnrecognizedSlot { index: usize },

    #[error("sports phone answer is not a value this client reads")]
    UnrecognizedPhone,

    #[error("sports response exceeded the bounded element limit")]
    TooLarge,
}

impl SportsParseError {
    /// Returns true when this failure is evidence of an unauthenticated or
    /// expired INFO session rather than a changed deployment.
    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::LoginPage | Self::ExpiredPage)
    }
}

impl From<campus_html::ScanError> for SportsParseError {
    fn from(_: campus_html::ScanError) -> Self {
        Self::TooLarge
    }
}

/// Adapter failures are body-free so a login page cannot leak through a debug
/// or bridge DTO.
#[derive(Debug, Error)]
pub enum SportsAdapterError {
    #[error("sports base URL is invalid")]
    InvalidBaseUrl,

    #[error("sports request input is not a value this client will send")]
    InvalidInput,

    #[error("sports transport failed")]
    Transport(#[source] TransportError),

    #[error("sports request returned HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("sports response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("sports response ended outside the configured mapping")]
    UnexpectedPath,

    #[error("sports INFO/WebVPN session has expired or is not established")]
    SessionExpired,

    #[error("sports response is not the expected deployment")]
    UnexpectedDeployment,

    #[error("sports response could not be parsed: {0}")]
    Parse(#[source] SportsParseError),
}

impl SportsAdapterError {
    pub(crate) fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::InvalidBaseUrl => "sports_config",
            Self::InvalidInput => "sports_input",
            Self::Transport(_) => "sports_network",
            Self::HttpStatus { .. } => "sports_http",
            Self::UnexpectedOrigin => "sports_origin",
            Self::UnexpectedPath => "sports_path",
            Self::SessionExpired => "sports_auth_required",
            Self::UnexpectedDeployment => "sports_template",
            Self::Parse(SportsParseError::EmptyBody) => "sports_body_empty",
            Self::Parse(SportsParseError::LoginPage) => "sports_auth_required",
            Self::Parse(SportsParseError::ExpiredPage) => "sports_auth_required",
            Self::Parse(SportsParseError::MissingTable) => "sports_table_missing",
            Self::Parse(SportsParseError::MissingLimit) => "sports_limit_missing",
            Self::Parse(SportsParseError::UnrecognizedRow { .. }) => "sports_row_unrecognized",
            Self::Parse(SportsParseError::UnrecognizedSlot { .. }) => "sports_slot_unrecognized",
            Self::Parse(SportsParseError::UnrecognizedPhone) => "sports_phone",
            Self::Parse(SportsParseError::TooLarge) => "sports_too_large",
        }
    }

    pub fn is_session_expired(&self) -> bool {
        match self {
            Self::SessionExpired => true,
            Self::Parse(error) => error.is_session_expired(),
            _ => false,
        }
    }
}

/// Configuration for a read-only sports-venue adapter.
#[derive(Clone)]
pub struct SportsAdapterConfig {
    base_url: Url,
    user_agent: String,
    timeout: Duration,
}

impl SportsAdapterConfig {
    pub fn new(base_url: &str) -> Result<Self, SportsAdapterError> {
        Self::with_user_agent_and_timeout(base_url, "THYou/sports", Duration::from_secs(30))
    }

    pub fn with_user_agent_and_timeout(
        base_url: &str,
        user_agent: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, SportsAdapterError> {
        let base_url = Url::parse(base_url).map_err(|_| SportsAdapterError::InvalidBaseUrl)?;
        let base_url = normalize_base_url(base_url)?;
        let user_agent = user_agent.into();
        if user_agent.trim().is_empty() || user_agent.chars().any(char::is_control) {
            return Err(SportsAdapterError::InvalidBaseUrl);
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

    fn transport(&self) -> Result<CampusHttpTransport, SportsAdapterError> {
        CampusHttpTransport::with_timeout(&self.user_agent, self.timeout)
            .map_err(SportsAdapterError::Transport)
    }
}

impl fmt::Debug for SportsAdapterConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsAdapterConfig")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Proof that this adapter parsed one sports-venue response.  It is opaque: no
/// Cookie, URL, account value, booking token, or response body.
#[derive(Clone, PartialEq, Eq)]
pub struct SportsBusinessProof {
    adapter_binding: u64,
    operation: SportsOperation,
}

impl fmt::Debug for SportsBusinessProof {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsBusinessProof")
            .field("operation", &self.operation)
            .finish()
    }
}

/// A validated slot list together with its business proof.
#[derive(Debug, Clone, PartialEq)]
pub struct SportsResourcesRead {
    pub value: SportsResources,
    pub proof: SportsBusinessProof,
}

/// A validated reservation list together with its business proof.
#[derive(Debug, Clone, PartialEq)]
pub struct SportsRecordsRead {
    pub value: Vec<SportsReservationRecord>,
    pub proof: SportsBusinessProof,
}

/// Read-only sports-venue client.
///
/// `try_with_transport` is the normal runtime entry point: the transport must
/// be the one that already carries the identity/INFO/WebVPN cookie jar.
pub struct SportsAdapter {
    base_url: Url,
    transport: CampusHttpTransport,
    profile: SportsProfile,
    binding: u64,
    venue_token: Option<String>,
}

impl SportsAdapter {
    pub fn new(config: SportsAdapterConfig) -> Result<Self, SportsAdapterError> {
        let transport = config.transport()?;
        Self::try_with_transport(config.base_url, transport)
    }

    pub fn try_with_transport(
        base_url: Url,
        transport: CampusHttpTransport,
    ) -> Result<Self, SportsAdapterError> {
        let base_url = normalize_base_url(base_url)?;
        Ok(Self {
            base_url,
            transport,
            profile: SportsProfile::standard(),
            binding: NEXT_SPORTS_ADAPTER_BINDING.fetch_add(1, Ordering::Relaxed),
            venue_token: None,
        })
    }

    pub fn venue_token(&self) -> Option<&str> {
        self.venue_token.as_deref()
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub fn profile(&self) -> SportsProfile {
        self.profile
    }

    /// The mapping root this adapter was configured with.
    ///
    /// The write half is configured from exactly this root, so a write can only
    /// ever go to the deployment the read half proved.  It is a mapping origin,
    /// not a route: no query, and no path beyond the opaque mapping directory.
    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// The write client for this same proved session.
    ///
    /// It is built from the adapter's own base URL and the transport that
    /// already carries the identity/INFO/WebVPN cookie jar, so a write cannot
    /// open a session of its own, and it shares this adapter's request gate.
    pub fn write_adapter(
        &self,
    ) -> Result<crate::sports_write::SportsWriteAdapter, SportsWriteAdapterError> {
        crate::sports_write::SportsWriteAdapter::try_with_transport(
            self.base_url.clone(),
            self.transport.clone(),
        )
    }

    /// Reads the limits, the phone number, and the slot table for one venue and
    /// date.
    ///
    /// The public reference dispatches these three reads concurrently; this
    /// module dispatches them **sequentially** through the shared transport and
    /// request gate, so one call stays inside the gate's bounded read
    /// dispatch.
    pub fn set_venue_token(&mut self, token: String) {
        self.venue_token = Some(token);
    }

    pub fn has_venue_token(&self) -> bool {
        self.venue_token.is_some()
    }

    pub async fn fetch_venue_cas_login_url(&self) -> Result<Url, SportsAdapterError> {
        let mut url = Url::parse("https://www.sports.tsinghua.edu.cn/venue/site/cas/address/list")
            .map_err(|_| SportsAdapterError::InvalidBaseUrl)?;
        append_venue_sign_query(&mut url);
        url.query_pairs_mut()
            .append_pair(
                "redirectUrl",
                "https://www.sports.tsinghua.edu.cn/venue/login.html",
            )
            .append_pair("queryParam", "typeCode=1");
        let response = self
            .transport
            .send(self.transport.client().get(url))
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Request(error)))?;
        let status = response.status();
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Decode(error)))?;
        if !status.is_success() {
            return Err(SportsAdapterError::HttpStatus { status });
        }
        let json: serde_json::Value =
            serde_json::from_str(&body).map_err(|_| SportsAdapterError::UnexpectedDeployment)?;
        if json.get("code").and_then(|v| v.as_i64()) != Some(0) {
            return Err(SportsAdapterError::UnexpectedDeployment);
        }
        let first = json
            .get("data")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_str())
            .ok_or(SportsAdapterError::UnexpectedDeployment)?;
        Url::parse(first).map_err(|_| SportsAdapterError::UnexpectedOrigin)
    }

    pub async fn exchange_venue_cas_token(
        &self,
        uni_token: &str,
        ext_info: &str,
    ) -> Result<String, SportsAdapterError> {
        let mut url = Url::parse("https://www.sports.tsinghua.edu.cn/venue/site/cas/token")
            .map_err(|_| SportsAdapterError::InvalidBaseUrl)?;
        append_venue_sign_query(&mut url);
        let payload = serde_json::json!({
            "platForm": "CAS",
            "client": "PC",
            "token": uni_token,
            "extInfo": ext_info,
        });
        let response = self
            .transport
            .send(self.transport.client().post(url).json(&payload))
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Request(error)))?;
        let status = response.status();
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Decode(error)))?;
        if !status.is_success() {
            return Err(SportsAdapterError::HttpStatus { status });
        }
        let json: serde_json::Value =
            serde_json::from_str(&body).map_err(|_| SportsAdapterError::UnexpectedDeployment)?;
        if json.get("code").and_then(|v| v.as_i64()) != Some(0) {
            return Err(SportsAdapterError::SessionExpired);
        }
        json.get("data")
            .and_then(|d| d.get("token"))
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .ok_or(SportsAdapterError::SessionExpired)
    }

    async fn venue_api_get(
        &self,
        path: &str,
        token: &str,
    ) -> Result<serde_json::Value, SportsAdapterError> {
        let mut url = Url::parse(&format!(
            "https://www.sports.tsinghua.edu.cn/venue/site{path}"
        ))
        .map_err(|_| SportsAdapterError::InvalidBaseUrl)?;
        append_venue_sign_query(&mut url);
        let response = self
            .transport
            .send(self.transport.client().get(url).header("token", token))
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Request(error)))?;
        let status = response.status();
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Decode(error)))?;
        if !status.is_success() {
            return Err(SportsAdapterError::HttpStatus { status });
        }
        let json: serde_json::Value =
            serde_json::from_str(&body).map_err(|_| SportsAdapterError::UnexpectedDeployment)?;
        if venue_json_is_auth_expired(&json) {
            return Err(SportsAdapterError::SessionExpired);
        }
        if json.get("code").and_then(|v| v.as_i64()) != Some(0) {
            return Err(SportsAdapterError::UnexpectedDeployment);
        }
        Ok(json)
    }

    async fn venue_api_post(
        &self,
        path: &str,
        token: &str,
        payload: &serde_json::Value,
    ) -> Result<serde_json::Value, SportsAdapterError> {
        let mut url = Url::parse(&format!(
            "https://www.sports.tsinghua.edu.cn/venue/site{path}"
        ))
        .map_err(|_| SportsAdapterError::InvalidBaseUrl)?;
        append_venue_sign_query(&mut url);
        let response = self
            .transport
            .send(
                self.transport
                    .client()
                    .post(url)
                    .header("token", token)
                    .json(payload),
            )
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Request(error)))?;
        let status = response.status();
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Decode(error)))?;
        if !status.is_success() {
            return Err(SportsAdapterError::HttpStatus { status });
        }
        let json: serde_json::Value =
            serde_json::from_str(&body).map_err(|_| SportsAdapterError::UnexpectedDeployment)?;
        if venue_json_is_auth_expired(&json) {
            return Err(SportsAdapterError::SessionExpired);
        }
        if json.get("code").and_then(|v| v.as_i64()) != Some(0) {
            return Err(SportsAdapterError::UnexpectedDeployment);
        }
        Ok(json)
    }

    async fn read_venue_resources_with_proof(
        &self,
        token: &str,
        gym_id: &str,
        item_id: &str,
        date: &str,
    ) -> Result<SportsResourcesRead, SportsAdapterError> {
        let scenes_json = self.venue_api_get("/api/site/scene/list", token).await?;
        let scenes = scenes_json
            .get("data")
            .and_then(|v| v.as_array())
            .ok_or(SportsAdapterError::UnexpectedDeployment)?;

        let mut ordered_scenes: Vec<&serde_json::Value> = scenes.iter().collect();
        ordered_scenes.sort_by_key(|scene| {
            std::cmp::Reverse(venue_scene_priority_score(scene, gym_id, item_id))
        });

        let mut data = Vec::new();
        for scene in ordered_scenes.into_iter().take(8) {
            let scene_uuid = scene
                .get("sceneUuid")
                .or_else(|| scene.get("uuid"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if scene_uuid.is_empty() {
                continue;
            }
            // `/api/site/scene/list` returns top-level scene descriptors (`uuid`,
            // `sceneName`) without `siteVoList`. Query `/api/reserve/current/page`
            // directly by `sceneUuid` first, matching the production frontend.
            let site_type = scene
                .get("relatedType")
                .or_else(|| scene.get("siteType"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let mut direct_payload = serde_json::json!({
                "sceneUuid": scene_uuid,
                "reserveDate": date,
                "pageSize": 100,
                "pageNum": 1,
                "resvKind": "CURRENT_RESERVE",
                "searchValue": "",
                "siteKindId": "",
            });
            if !site_type.is_empty() {
                direct_payload["siteType"] = serde_json::Value::String(site_type.to_owned());
            }
            if let Some(use_type) = scene.get("sceneUseType").and_then(|v| v.as_str())
                && !use_type.is_empty()
            {
                direct_payload["sceneUseType"] = serde_json::Value::String(use_type.to_owned());
            }
            for page_path in ["/api/reserve/current/page", "/api/reserve/custom/current/page"] {
                if let Ok(page_json) = self
                    .venue_api_post(page_path, token, &direct_payload)
                    .await
                {
                    data.extend(parse_venue_page_items(&page_json, gym_id, item_id, date));
                    if !data.is_empty() {
                        break;
                    }
                }
            }
            if !data.is_empty() {
                break;
            }
            // Retry with explicit SPORT_GROUP / SPORT_PERSON sceneUseType if the
            // deployment requires it to populate `sessionVo` slots.
            if direct_payload.get("sceneUseType").is_none() {
                for use_type in ["SPORT_GROUP", "SPORT_PERSON"] {
                    let mut typed_payload = direct_payload.clone();
                    typed_payload["sceneUseType"] = serde_json::Value::String(use_type.to_owned());
                    for page_path in ["/api/reserve/current/page", "/api/reserve/custom/current/page"] {
                        if let Ok(page_json) = self
                            .venue_api_post(page_path, token, &typed_payload)
                            .await
                        {
                            data.extend(parse_venue_page_items(&page_json, gym_id, item_id, date));
                            if !data.is_empty() {
                                break;
                            }
                        }
                    }
                    if !data.is_empty() {
                        break;
                    }
                }
                if !data.is_empty() {
                    break;
                }
            }

            // Compatibility fallback if a deployment includes nested `siteVoList`.
            let site_vos = scene
                .get("siteVoList")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            for vo in site_vos.iter().take(4) {
                let class_type_uuid = vo.get("uuid").and_then(|v| v.as_str()).unwrap_or_default();
                let class_type_enum = vo
                    .get("siteType")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                if class_type_uuid.is_empty() {
                    continue;
                }
                let payload = serde_json::json!({
                    "classTypeUuid": class_type_uuid,
                    "classTypeEnum": class_type_enum,
                    "sceneUuid": scene_uuid,
                    "reserveDate": date,
                    "pageSize": 20,
                    "pageNum": 1,
                    "resvKind": "CURRENT_RESERVE",
                });
                let Ok(page_json) = self
                    .venue_api_post("/api/reserve/current/page", token, &payload)
                    .await
                else {
                    continue;
                };
                data.extend(parse_venue_page_items(&page_json, gym_id, item_id, date));
                if !data.is_empty() {
                    break;
                }
            }
            if !data.is_empty() {
                break;
            }
        }

        Ok(SportsResourcesRead {
            value: SportsResources {
                count: 2,
                init: 2,
                phone: None,
                data,
            },
            proof: self.business_proof(SportsOperation::ReadResources),
        })
    }

    async fn read_venue_records_with_proof(
        &self,
        token: &str,
    ) -> Result<SportsRecordsRead, SportsAdapterError> {
        let payload = serde_json::json!({
            "resvStatus": "",
            "resvCheckStatus": "",
            "pageSize": 50,
            "pageNum": 1,
            "containsActivity": false,
        });
        let json = self
            .venue_api_post("/api/reserve/reserveRecord", token, &payload)
            .await?;
        let records = parse_venue_records_json(&json);
        Ok(SportsRecordsRead {
            value: records,
            proof: self.business_proof(SportsOperation::ReadRecords),
        })
    }

    pub async fn read_resources(
        &self,
        gym_id: &str,
        item_id: &str,
        date: &str,
    ) -> Result<SportsResources, SportsAdapterError> {
        self.read_resources_with_proof(gym_id, item_id, date)
            .await
            .map(|read| read.value)
    }

    async fn read_legacy_resources_with_proof(
        &self,
        gym_id: &str,
        item_id: &str,
        date: &str,
    ) -> Result<SportsResourcesRead, SportsAdapterError> {
        let requests = self.profile.resources_requests(gym_id, item_id, date)?;
        let book = self.get(&requests[0]).await?;
        let limits = parse_sports_limits_html(&book).map_err(Self::map_parse_error)?;
        let detail = self.get(&requests[1]).await?;
        let data = parse_sports_resources_html(&detail, gym_id, item_id, date)
            .map_err(Self::map_parse_error)?;
        let phone_body = self.get(&requests[2]).await?;
        let phone = parse_sports_phone_body(&phone_body).map_err(Self::map_parse_error)?;
        Ok(SportsResourcesRead {
            value: SportsResources {
                count: limits.count,
                init: limits.init,
                phone,
                data,
            },
            proof: self.business_proof(SportsOperation::ReadResources),
        })
    }

    pub async fn read_resources_with_proof(
        &self,
        gym_id: &str,
        item_id: &str,
        date: &str,
    ) -> Result<SportsResourcesRead, SportsAdapterError> {
        // Numeric `gym_id` / `item_id` selectors target 50.tsinghua.edu.cn via
        // WebVPN first so venue selection, pricing, and booking hashes remain
        // exact. If 50.tsinghua.edu.cn fails or returns no slots and a new
        // venue-system token is active, fall back to www.sports.tsinghua.edu.cn.
        let legacy_result = self
            .read_legacy_resources_with_proof(gym_id, item_id, date)
            .await;
        match legacy_result {
            Ok(read) if !read.value.data.is_empty() => Ok(read),
            Ok(empty_read) => {
                if let Some(token) = self.venue_token.as_deref()
                    && let Ok(venue_read) = self
                        .read_venue_resources_with_proof(token, gym_id, item_id, date)
                        .await
                    && !venue_read.value.data.is_empty()
                {
                    return Ok(venue_read);
                }
                Ok(empty_read)
            }
            Err(legacy_err) => {
                if let Some(token) = self.venue_token.as_deref()
                    && let Ok(venue_read) = self
                        .read_venue_resources_with_proof(token, gym_id, item_id, date)
                        .await
                {
                    return Ok(venue_read);
                }
                Err(legacy_err)
            }
        }
    }

    /// Reads the account's unpaid reservations followed by its paid ones.
    ///
    /// The two tables are two pages, so the two reads are dispatched in order
    /// rather than concurrently.
    pub async fn read_records(&self) -> Result<Vec<SportsReservationRecord>, SportsAdapterError> {
        self.read_records_with_proof().await.map(|read| read.value)
    }

    async fn read_legacy_records_with_proof(&self) -> Result<SportsRecordsRead, SportsAdapterError> {
        let requests = self.profile.records_requests();
        let unpaid = self.get(&requests[0]).await?;
        let mut records =
            parse_sports_unpaid_records_html(&unpaid).map_err(Self::map_parse_error)?;
        let paid = self.get(&requests[1]).await?;
        records.extend(parse_sports_paid_records_html(&paid).map_err(Self::map_parse_error)?);
        Ok(SportsRecordsRead {
            value: records,
            proof: self.business_proof(SportsOperation::ReadRecords),
        })
    }

    pub async fn read_records_with_proof(&self) -> Result<SportsRecordsRead, SportsAdapterError> {
        if let Some(token) = self.venue_token.as_deref() {
            match self.read_venue_records_with_proof(token).await {
                Ok(read) if !read.value.is_empty() => return Ok(read),
                Ok(empty_read) => {
                    if let Ok(legacy_read) = self.read_legacy_records_with_proof().await
                        && !legacy_read.value.is_empty()
                    {
                        return Ok(legacy_read);
                    }
                    return Ok(empty_read);
                }
                Err(_) => {
                    if let Ok(legacy_read) = self.read_legacy_records_with_proof().await {
                        return Ok(legacy_read);
                    }
                }
            }
        }
        self.read_legacy_records_with_proof().await
    }

    /// Checks that a business proof came from this adapter instance.
    pub fn business_proof_matches(&self, proof: &SportsBusinessProof) -> bool {
        proof.adapter_binding == self.binding
    }

    fn business_proof(&self, operation: SportsOperation) -> SportsBusinessProof {
        SportsBusinessProof {
            adapter_binding: self.binding,
            operation,
        }
    }

    async fn get(&self, request: &SportsRequest) -> Result<String, SportsAdapterError> {
        let endpoint = self.endpoint(request)?;
        let expected_path = endpoint.path().to_owned();
        let expected_query = endpoint.query().map(str::to_owned);
        let response = self
            .transport
            .send(self.transport.client().get(endpoint))
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Request(error)))?;
        let status = response.status();
        let final_url = response.url().clone();
        let location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| SportsAdapterError::UnexpectedOrigin)?;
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
            return Err(SportsAdapterError::SessionExpired);
        }
        if !same_origin(&self.base_url, &final_url)
            || location_target
                .as_ref()
                .is_some_and(|target| !same_origin(&self.base_url, target))
        {
            return Err(SportsAdapterError::UnexpectedOrigin);
        }
        if location_target.as_ref().is_some_and(|target| {
            target.fragment().is_some()
                || target.query().is_some()
                || !path_within_base(&self.base_url, target)
        }) {
            return Err(SportsAdapterError::UnexpectedPath);
        }
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| SportsAdapterError::Transport(TransportError::Decode(error)))?;
        if body.len() > MAX_BODY_BYTES {
            return Err(SportsAdapterError::UnexpectedDeployment);
        }
        if matches!(
            campus_html::classify_page(&body),
            PageClass::Login | PageClass::Expired
        ) {
            return Err(SportsAdapterError::SessionExpired);
        }
        if status != StatusCode::OK {
            return Err(SportsAdapterError::HttpStatus { status });
        }
        if final_url.path() != expected_path
            || final_url.query().map(str::to_owned) != expected_query
            || final_url.fragment().is_some()
            || !path_within_base(&self.base_url, &final_url)
        {
            return Err(SportsAdapterError::UnexpectedPath);
        }
        Ok(body)
    }

    fn endpoint(&self, request: &SportsRequest) -> Result<Url, SportsAdapterError> {
        if !valid_relative_path(request.path) || request.query.chars().any(char::is_control) {
            return Err(SportsAdapterError::InvalidBaseUrl);
        }
        let mut endpoint = self.base_url.clone();
        let base_path = endpoint.path().trim_end_matches('/');
        endpoint.set_path(&format!("{base_path}{}", request.path));
        if request.query.is_empty() {
            endpoint.set_query(None);
        } else {
            endpoint.set_query(Some(&request.query));
        }
        endpoint.set_fragment(None);
        Ok(endpoint)
    }

    fn map_parse_error(error: SportsParseError) -> SportsAdapterError {
        match error {
            SportsParseError::LoginPage | SportsParseError::ExpiredPage => {
                SportsAdapterError::SessionExpired
            }
            other => SportsAdapterError::Parse(other),
        }
    }
}

impl fmt::Debug for SportsAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsAdapter")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("profile", &self.profile)
            .field("transport", &"[cookie-aware transport]")
            .finish()
    }
}

/// Bounds one venue identifier before it can enter a query.
fn venue_identifier(value: &str) -> Result<&str, SportsAdapterError> {
    if value.is_empty()
        || value.len() > MAX_ID_DIGITS
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(SportsAdapterError::InvalidInput);
    }
    Ok(value)
}

/// Bounds one date before it can enter a query.
///
/// The value must be a real calendar day in the form the service's own query
/// uses, so a caller cannot turn the date field into a second filter.
fn calendar_date(value: &str) -> Result<&str, SportsAdapterError> {
    if value.len() != MAX_DATE_CHARS
        || !value.is_ascii()
        || chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_err()
    {
        return Err(SportsAdapterError::InvalidInput);
    }
    Ok(value)
}

/// Runs the session-level guards that must precede any structural parse.
fn guard_page(html: &str) -> Result<&str, SportsParseError> {
    let trimmed = html.strip_prefix('\u{feff}').unwrap_or(html).trim();
    if trimmed.is_empty() {
        return Err(SportsParseError::EmptyBody);
    }
    match campus_html::classify_page(trimmed) {
        PageClass::Login => return Err(SportsParseError::LoginPage),
        PageClass::Expired => return Err(SportsParseError::ExpiredPage),
        PageClass::Unknown => {}
    }
    Ok(trimmed)
}

/// Parses the two booking limits out of the venue page's inline script.
///
/// Both are required: the reference raises when either is absent, because a
/// page without them is not the page whose slot list may be read.
pub fn parse_sports_limits_html(html: &str) -> Result<SportsLimits, SportsParseError> {
    let trimmed = guard_page(html)?;
    let count = script_numeric_assignment(trimmed, "limitBookCount")
        .ok_or(SportsParseError::MissingLimit)?;
    let init = script_numeric_assignment(trimmed, "limitBookInit")
        .ok_or(SportsParseError::MissingLimit)?;
    Ok(SportsLimits { count, init })
}

/// Reads the account's phone number from the phone endpoint's answer.
///
/// The service answers `do_not` when the account has configured none, which is
/// a validated absence.  Anything else must read as a phone token; an HTML
/// page or any other body is an error, never a silent "no phone configured".
pub fn parse_sports_phone_body(body: &str) -> Result<Option<String>, SportsParseError> {
    let trimmed = guard_page(body)?;
    if trimmed == NO_PHONE_FLAG {
        return Ok(None);
    }
    let token = trimmed
        .chars()
        .take(MAX_SCRIPT_ARG_BYTES)
        .collect::<String>();
    let trimmed_token = token.trim();
    if trimmed_token.is_empty()
        || trimmed_token.len() > 32
        || !trimmed_token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'+' | b'-'))
    {
        return Err(SportsParseError::UnrecognizedPhone);
    }
    Ok(Some(trimmed_token.to_owned()))
}

/// Parses the slot table out of the slot-detail page.
///
/// A slot is accepted only when the page's own `resourcesm.put` statement
/// repeats its identifier, so a slot whose hash statement names a different
/// slot is dropped rather than given a neighbouring slot's hash.  A slot entry
/// that carries no identifier is an unrecognized entry, not a dropped one: an
/// unreadable page must not look like an empty venue.
///
/// `gym_id`, `item_id` and `date` are the ones the caller read the list for.
/// They are stamped onto every row so a booking can be built from the read
/// result alone and cannot pair a slot with another venue's identifiers.
pub fn parse_sports_resources_html(
    html: &str,
    gym_id: &str,
    item_id: &str,
    date: &str,
) -> Result<Vec<SportsResource>, SportsParseError> {
    let trimmed = guard_page(html)?;
    let hashes = script_string_calls(trimmed, "resourcesm.put", 2);
    let costs = script_string_calls(trimmed, "addCost", 2);
    let statuses = script_string_calls(trimmed, "markResStatus", 3);
    let colours = script_string_calls(trimmed, "markStatusColor", 4);

    let mut resources: Vec<SportsResource> = Vec::new();
    for entry in script_resource_entries(trimmed) {
        if resources.len() >= MAX_RESOURCES {
            return Err(SportsParseError::TooLarge);
        }
        let index = resources.len();
        let value = |key: &str| entry.iter().find(|(name, _)| *name == key).map(|(_, v)| *v);
        let Some(res_id) = value("id").filter(|id| !id.is_empty()) else {
            return Err(SportsParseError::UnrecognizedSlot { index });
        };
        let Some(res_hash) = hashes
            .iter()
            .find(|args| args[0] == res_id)
            .map(|args| args[1])
        else {
            // The page never named a hash for this slot, so the slot is not
            // one this client can report completely.
            continue;
        };
        let cost = costs
            .iter()
            .find(|args| args[0] == res_id)
            .map(|args| bounded_script_value(args[1]));
        let status = statuses.iter().find(|args| args[1] == res_id);
        let colour = colours.iter().find(|args| args[0] == res_id);
        resources.push(SportsResource {
            res_id: bounded_script_value(res_id),
            res_hash: bounded_script_value(res_hash),
            time_session: bounded_script_value(value("time_session").unwrap_or_default()),
            field_name: bounded_script_value(value("field_name").unwrap_or_default()),
            overlay_size: value("overlaySize").and_then(|size| size.parse::<u32>().ok()),
            can_net_book: value("can_net_book") == Some("1"),
            cost,
            book_id: status.map(|args| bounded_script_value(args[0])),
            locked: status.map(|args| args[2] == "1"),
            user_type: colour.map(|args| bounded_script_value(args[1])),
            payment_status: colour.map(|args| args[2] == "1"),
            gym_id: gym_id.to_owned(),
            item_id: item_id.to_owned(),
            date: date.to_owned(),
            // The handle is minted by the read that retains this row, not by the
            // parser: a raw parse has no Runtime and therefore no account to
            // bind a selector to.
            selector: None,
        });
    }
    Ok(resources)
}

/// Parses the unpaid reservation table.
///
/// The row's landmark is its method cell — the one cell whose text is one of
/// the two payment methods the table prints.  Ambiguity is an error rather than
/// a choice, and a row without a landmark is unrecognized: see the module
/// documentation for why this module owns that decision.
pub fn parse_sports_unpaid_records_html(
    html: &str,
) -> Result<Vec<SportsReservationRecord>, SportsParseError> {
    let trimmed = guard_page(html)?;
    let tables = campus_html::scan(trimmed, "table")?;
    if tables.is_empty() {
        return Err(SportsParseError::MissingTable);
    }
    let mut records = Vec::new();
    let mut row_index = 0usize;
    for body in campus_html::scan(trimmed, "tbody")? {
        for row in campus_html::direct_children(body.inner(), "tr")? {
            // A hidden row is not displayed, so it is not a reservation row of
            // this table; the paid table uses that shape for its own carriers.
            if row
                .attr("style")
                .is_some_and(|style| style.replace(' ', "").contains("display:none"))
            {
                continue;
            }
            if records.len() >= MAX_RECORDS {
                return Err(SportsParseError::TooLarge);
            }
            let cells = campus_html::direct_children(row.inner(), "td")?;
            if cells.is_empty() {
                continue;
            }
            records.push(unpaid_row(&cells, row_index)?);
            row_index += 1;
        }
    }
    Ok(records)
}

/// Parses the paid reservation table.
///
/// A settled reservation is carried by a `tr` hidden with
/// `style="display:none"` that holds a nested `tbody` whose first row carries
/// the cells.  The carrier shape is the only structural evidence this table
/// offers, so a carrier that does not match is unrecognized rather than a
/// partly-filled record.
pub fn parse_sports_paid_records_html(
    html: &str,
) -> Result<Vec<SportsReservationRecord>, SportsParseError> {
    let trimmed = guard_page(html)?;
    let tables = campus_html::scan(trimmed, "table")?;
    if tables.is_empty() {
        return Err(SportsParseError::MissingTable);
    }
    let mut records = Vec::new();
    let mut row_index = 0usize;
    for carrier in campus_html::scan(trimmed, "tr")? {
        let hidden = carrier
            .attr("style")
            .is_some_and(|style| style.replace(' ', "").contains("display:none"));
        if !hidden {
            continue;
        }
        if records.len() >= MAX_RECORDS {
            return Err(SportsParseError::TooLarge);
        }
        let bodies = campus_html::direct_children(carrier.inner(), "tbody")?;
        let Some(body) = bodies.first() else {
            return Err(SportsParseError::UnrecognizedRow { row: row_index });
        };
        let rows = campus_html::direct_children(body.inner(), "tr")?;
        let Some(row) = rows.first() else {
            return Err(SportsParseError::UnrecognizedRow { row: row_index });
        };
        let cells = campus_html::direct_children(row.inner(), "td")?;
        records.push(paid_row(&cells, row_index)?);
        row_index += 1;
    }
    Ok(records)
}

/// Reads one unpaid row relative to its method landmark.
fn unpaid_row(
    cells: &[RawElement],
    row_index: usize,
) -> Result<SportsReservationRecord, SportsParseError> {
    let mut landmark = None;
    for (index, cell) in cells.iter().enumerate() {
        if UNPAID_METHODS.contains(&cell.text().as_str()) {
            if landmark.is_some() {
                // Two method cells means the columns moved; choosing one would
                // silently shift every value on the row.
                return Err(SportsParseError::UnrecognizedRow { row: row_index });
            }
            landmark = Some(index);
        }
    }
    let Some(method_index) = landmark else {
        return Err(SportsParseError::UnrecognizedRow { row: row_index });
    };
    // The four value cells sit at fixed distances before the landmark and the
    // action cell two after it, which is where the observed table places them.
    if method_index < VALUE_OFFSETS.iter().copied().max().unwrap_or_default()
        || cells.len() <= method_index + ACTION_OFFSET
    {
        return Err(SportsParseError::UnrecognizedRow { row: row_index });
    }
    let value = |offset: usize| cells[method_index - offset].text();
    let method = cells[method_index].text();
    let action = cells[method_index + ACTION_OFFSET].inner();
    let book_timestamp = action_span_time(action);
    // The two methods offer different actions, and the row's own method decides
    // which identifiers it can carry.
    let (book_id, pay_id) = if method == UNPAID_METHODS[0] {
        (
            first_call_argument(action, "unsubscribeOnline"),
            first_call_argument(action, "payNow"),
        )
    } else {
        (first_call_argument(action, "unsubscribe"), None)
    };
    Ok(SportsReservationRecord {
        name: bounded_script_value(&value(NAME_OFFSET)),
        field: bounded_script_value(&value(FIELD_OFFSET)),
        time: bounded_script_value(&value(TIME_OFFSET)),
        price: bounded_script_value(&value(PRICE_OFFSET)),
        method: bounded_script_value(&method),
        book_timestamp,
        book_id,
        pay_id,
        // The handle is minted by the read that retains this row, not by the
        // parser: a raw parse has no Runtime and therefore no account to bind a
        // selector to.
        selector: None,
    })
}

/// Reads one settled row from the cells the carrier holds.
fn paid_row(
    cells: &[RawElement],
    row_index: usize,
) -> Result<SportsReservationRecord, SportsParseError> {
    if cells.len() <= PAID_PRICE_CELL {
        return Err(SportsParseError::UnrecognizedRow { row: row_index });
    }
    Ok(SportsReservationRecord {
        name: bounded_script_value(&cells[PAID_NAME_CELL].text()),
        field: bounded_script_value(&cells[PAID_FIELD_CELL].text()),
        time: bounded_script_value(&cells[PAID_TIME_CELL].text()),
        price: bounded_script_value(&cells[PAID_PRICE_CELL].text()),
        method: PAID_METHOD.to_owned(),
        book_timestamp: None,
        book_id: None,
        pay_id: None,
        selector: None,
    })
}

/// The distances from the unpaid row's method landmark to the cells the
/// reference reports.
const NAME_OFFSET: usize = 8;
const FIELD_OFFSET: usize = 6;
const TIME_OFFSET: usize = 4;
const PRICE_OFFSET: usize = 2;
const VALUE_OFFSETS: [usize; 4] = [NAME_OFFSET, FIELD_OFFSET, TIME_OFFSET, PRICE_OFFSET];
/// The distance from the landmark to the row's action cell.
const ACTION_OFFSET: usize = 2;

/// The cells the paid carrier's row carries, as the observed table places them.
const PAID_NAME_CELL: usize = 2;
const PAID_FIELD_CELL: usize = 3;
const PAID_TIME_CELL: usize = 4;
const PAID_PRICE_CELL: usize = 5;

/// Reads the `time` attribute of the first `span` inside an action cell.
fn action_span_time(fragment: &str) -> Option<i64> {
    let spans = campus_html::scan(fragment, "span").ok()?;
    spans
        .iter()
        .find_map(|span| span.attr("time"))
        .and_then(|value| value.trim().parse::<i64>().ok())
}

/// Reads the first argument of the first `name('…')` call in a fragment.
fn first_call_argument(fragment: &str, name: &str) -> Option<String> {
    script_string_calls(fragment, name, 1)
        .into_iter()
        .next()
        .map(|args| bounded_script_value(args[0]))
}

/// Keeps one value inside the bounded public shape.
fn bounded_script_value(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_SCRIPT_ARG_BYTES)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Reads `var <name> = '<digits>';` out of an inline script.
fn script_numeric_assignment(body: &str, name: &str) -> Option<u32> {
    let marker = format!("var {name} = '");
    let start = body.find(&marker)? + marker.len();
    let rest = &body[start..];
    let end = rest.find('\'')?;
    let digits = &rest[..end];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

/// Collects the string arguments of every `name('…', …)` call in a script.
///
/// Only the argument list is parsed; nothing is evaluated.  A call whose
/// arguments are not all plain quoted strings, or whose arity differs from the
/// observed one, is skipped rather than approximated.
fn script_string_calls<'a>(body: &'a str, name: &str, arity: usize) -> Vec<Vec<&'a str>> {
    let mut calls = Vec::new();
    let mut cursor = 0usize;
    while calls.len() < MAX_SCRIPT_CALLS {
        let Some(offset) = body[cursor..].find(name) else {
            break;
        };
        let start = cursor + offset;
        cursor = start + name.len();
        // The name must start at a token boundary, so `xmarkResStatus(` is not
        // read as `markResStatus(`.
        if body[..start].chars().next_back().is_some_and(|previous| {
            previous.is_alphanumeric() || previous == '_' || previous == '.'
        }) {
            continue;
        }
        let Some(rest) = body[cursor..].strip_prefix('(') else {
            continue;
        };
        let Some((args, consumed)) = parse_string_args(rest, arity) else {
            continue;
        };
        cursor += 1 + consumed;
        calls.push(args);
    }
    calls
}

/// Parses `'a','b',…` up to the closing parenthesis of a call.
///
/// The terminator is optional because the page writes these both as whole
/// statements (`…');`) and inside inline `onclick` handlers (`…')`).
fn parse_string_args(source: &str, arity: usize) -> Option<(Vec<&str>, usize)> {
    let mut index = 0usize;
    let mut args = Vec::with_capacity(arity);
    for position in 0..arity {
        if position > 0 {
            index = skip_spaces(source, index);
            index = expect_byte(source, index, b',')?;
        }
        index = skip_spaces(source, index);
        index = expect_byte(source, index, b'\'')?;
        let rest = &source[index..];
        let end = rest.find('\'')?;
        let value = &rest[..end];
        if value.chars().any(char::is_control) || value.len() > MAX_SCRIPT_ARG_BYTES {
            return None;
        }
        args.push(value);
        index += end + 1;
    }
    index = skip_spaces(source, index);
    index = expect_byte(source, index, b')')?;
    let after = skip_spaces(source, index);
    let after = match source.as_bytes().get(after) {
        Some(b';') => after + 1,
        _ => index,
    };
    Some((args, after))
}

/// Collects the field lists of every `resourceArray.push({…})` call.
fn script_resource_entries(body: &str) -> Vec<Vec<(&str, &str)>> {
    const MARKER: &str = "resourceArray.push({";
    let mut entries = Vec::new();
    let mut cursor = 0usize;
    while entries.len() < MAX_SCRIPT_CALLS {
        let Some(offset) = body[cursor..].find(MARKER) else {
            break;
        };
        let start = cursor + offset + MARKER.len();
        cursor = start;
        let Some((fields, consumed)) = parse_object_literal(&body[start..]) else {
            continue;
        };
        cursor += consumed;
        entries.push(fields);
    }
    entries
}

/// Parses `key:'value',…` up to the object literal's closing brace.
fn parse_object_literal(source: &str) -> Option<(Vec<(&str, &str)>, usize)> {
    let mut index = 0usize;
    let mut fields = Vec::new();
    loop {
        index = skip_spaces(source, index);
        if source.as_bytes().get(index) == Some(&b'}') {
            index += 1;
            break;
        }
        if !fields.is_empty() {
            index = expect_byte(source, index, b',')?;
            index = skip_spaces(source, index);
        }
        let key_start = index;
        while source
            .as_bytes()
            .get(index)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        {
            index += 1;
        }
        if index == key_start {
            return None;
        }
        let key = &source[key_start..index];
        index = skip_spaces(source, index);
        index = expect_byte(source, index, b':')?;
        index = skip_spaces(source, index);
        index = expect_byte(source, index, b'\'')?;
        let rest = &source[index..];
        let end = rest.find('\'')?;
        let value = &rest[..end];
        if value.chars().any(char::is_control) || value.len() > MAX_SCRIPT_ARG_BYTES {
            return None;
        }
        fields.push((key, value));
        index += end + 1;
        if fields.len() > MAX_OBJECT_FIELDS {
            return None;
        }
    }
    index = skip_spaces(source, index);
    index = expect_byte(source, index, b')')?;
    let after = skip_spaces(source, index);
    let after = match source.as_bytes().get(after) {
        Some(b';') => after + 1,
        _ => index,
    };
    Some((fields, after))
}

fn skip_spaces(source: &str, mut index: usize) -> usize {
    let bytes = source.as_bytes();
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index
}

fn expect_byte(source: &str, index: usize, expected: u8) -> Option<usize> {
    (source.as_bytes().get(index) == Some(&expected)).then_some(index + 1)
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

fn normalize_base_url(mut base_url: Url) -> Result<Url, SportsAdapterError> {
    if !matches!(base_url.scheme(), "http" | "https")
        || base_url.host_str().is_none()
        || !base_url.username().is_empty()
        || base_url.password().is_some()
        || base_url.query().is_some()
        || base_url.fragment().is_some()
        || !safe_base_path(base_url.path())
    {
        return Err(SportsAdapterError::InvalidBaseUrl);
    }
    let path = base_url.path().trim_end_matches('/');
    let path = opaque_mapping_root(path).unwrap_or_else(|| {
        if path.is_empty() {
            "/".to_owned()
        } else {
            format!("{path}/")
        }
    });
    base_url.set_path(&path);
    Ok(base_url)
}

fn opaque_mapping_root(path: &str) -> Option<String> {
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let scheme = segments.next()?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let token = segments.next()?;
    Some(format!("/{scheme}/{token}/"))
}

fn resolve_location(response_url: &Url, location: &str) -> Result<Url, SportsAdapterError> {
    if location.chars().any(char::is_control) || invalid_percent_encoding(location) {
        return Err(SportsAdapterError::UnexpectedOrigin);
    }
    let target = Url::parse(location)
        .or_else(|_| response_url.join(location))
        .map_err(|_| SportsAdapterError::UnexpectedOrigin)?;
    if !target.username().is_empty() || target.password().is_some() {
        return Err(SportsAdapterError::UnexpectedOrigin);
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
        && !path.contains("://")
        && !path.contains(['?', '#', '\\'])
        && !path.contains("..")
        && !path.chars().any(char::is_control)
        && !invalid_percent_encoding(path)
        && !path_contains_encoded_escape(path)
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

const VENUE_APP_ID: &str = "1497016617475903488";

fn venue_sign_key() -> String {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let n: String = [28usize, 56, 52, 27, 29, 60, 28]
        .iter()
        .map(|&idx| alphabet[idx] as char)
        .collect();
    let t = "752769392d3907";
    let mut a = Vec::new();
    let mut r = Vec::new();
    for (idx, ch) in t.chars().enumerate() {
        if idx % 2 == 0 {
            a.push(ch);
        } else {
            r.push(ch);
        }
    }
    let mut c = [7u8, 6, 7, 5, 3, 5];
    let i = [7u8, 2, 9, 2, 2];
    c.reverse();
    let mut u = String::new();
    for (idx, &val) in c.iter().enumerate() {
        u.push_str(&val.to_string());
        if let Some(&iv) = i.get(idx) {
            u.push_str(&iv.to_string());
        }
    }
    r.reverse();
    let mut s = String::new();
    for (ac, rc) in a.into_iter().zip(r.into_iter()) {
        s.push(ac);
        s.push(rc);
    }
    format!("{u}{n}{s}")
}

pub(crate) fn append_venue_sign_query(url: &mut Url) {
    use md5::{Digest, Md5};
    let ts = chrono::Utc::now().timestamp_millis().to_string();
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let key = venue_sign_key();
    let raw = format!("appId={VENUE_APP_ID}&nonce={nonce}&timeStamp={ts}&key={key}");
    let mut hasher = Md5::new();
    hasher.update(raw.as_bytes());
    let sign: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    url.query_pairs_mut()
        .append_pair("appId", VENUE_APP_ID)
        .append_pair("timeStamp", &ts)
        .append_pair("nonce", &nonce)
        .append_pair("sign", &sign);
}

pub(crate) fn venue_json_is_auth_expired(json: &serde_json::Value) -> bool {
    let code = json.get("code").and_then(|v| v.as_i64());
    let err_code = json.get("errorCode").and_then(|v| v.as_i64());
    matches!(code, Some(300 | 301 | 401))
        || matches!(
            err_code,
            Some(
                1030002
                    | 1130001
                    | 1130002
                    | 1130008
                    | 1130009
                    | 11300011
                    | 11300012
                    | 11300013
            )
        )
}

/// One date entry from `/api/reserve/current/period`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VenuePeriodSlot {
    pub current_date: String,
    pub available: bool,
    pub open_ranges: Vec<(String, String)>,
}

/// One credit-score record from `/api/user/getUserCredit`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VenueCreditRecord {
    pub scene_name: String,
    pub occur_date: String,
    pub score: i64,
    pub kind_type: String,
    pub active: bool,
    pub memo: String,
}

/// One historical reservation from `/api/reserve/historyRecord`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VenueHistoryRecord {
    pub resv_uuid: String,
    pub scene_name: String,
    pub site_names: Vec<String>,
    pub title: String,
    pub resv_time: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_uuid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_uuid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_type: Option<String>,
}


fn collect_venue_scene_page_samples(
    scene_uuid: &str,
    default_site_type: &str,
    page_json: &serde_json::Value,
    max_per_scene: usize,
    max_total: usize,
    samples: &mut Vec<(String, String, String)>,
) {
    if samples.len() >= max_total {
        return;
    }
    let Some(items) = extract_venue_data_items(page_json) else {
        return;
    };
    let mut added_for_scene = 0usize;
    for item in items {
        if added_for_scene >= max_per_scene || samples.len() >= max_total {
            break;
        }
        let Some(site_uuid) = item
            .get("uuid")
            .or_else(|| item.get("siteUuid"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if samples
            .iter()
            .any(|(sc, st, _)| sc == scene_uuid && st == site_uuid)
        {
            continue;
        }
        let st = item
            .get("siteType")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(default_site_type);
        samples.push((scene_uuid.to_owned(), site_uuid.to_owned(), st.to_owned()));
        added_for_scene += 1;
    }
}

impl SportsAdapter {
    /// Discovers `(scene_uuid, site_uuid, site_type)` tuples from `/api/site/scene/list`
    /// and `/api/reserve/current/page` for period-availability queries.
    ///
    /// If `date` yields no sites (e.g. late evening after today's venues close), falls back
    /// to `date + 1 day` when `date` is a valid `YYYY-MM-DD` date.
    pub async fn read_venue_scene_samples(
        &self,
        date: &str,
    ) -> Result<Vec<(String, String, String)>, SportsAdapterError> {
        let token = self
            .venue_token
            .as_deref()
            .ok_or(SportsAdapterError::SessionExpired)?;
        let scenes_json = self.venue_api_get("/api/site/scene/list", token).await?;
        let scenes = scenes_json
            .get("data")
            .and_then(|v| v.as_array())
            .ok_or(SportsAdapterError::UnexpectedDeployment)?;
        const MAX_SCENES: usize = 8;
        const MAX_SITES_PER_SCENE: usize = 2;
        const MAX_TOTAL_SAMPLES: usize = 16;

        let mut candidate_dates = vec![date.to_owned()];
        if let Ok(parsed) = chrono::NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d") {
            if let Some(next_day) = parsed.succ_opt() {
                candidate_dates.push(next_day.format("%Y-%m-%d").to_string());
            }
        }

        let mut samples = Vec::new();
        for query_date in &candidate_dates {
            for scene in scenes.iter().take(MAX_SCENES) {
                if samples.len() >= MAX_TOTAL_SAMPLES {
                    break;
                }
                let scene_uuid = scene
                    .get("sceneUuid")
                    .or_else(|| scene.get("uuid"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                if scene_uuid.is_empty() {
                    continue;
                }
                let default_site_type = scene
                    .get("relatedType")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("DEV");
                let payload = serde_json::json!({
                    "sceneUuid": scene_uuid,
                    "reserveDate": query_date,
                    "pageSize": 5,
                    "pageNum": 1,
                    "resvKind": "CURRENT_RESERVE",
                });
                if let Ok(page_json) = self
                    .venue_api_post("/api/reserve/current/page", token, &payload)
                    .await
                {
                    collect_venue_scene_page_samples(
                        scene_uuid,
                        default_site_type,
                        &page_json,
                        MAX_SITES_PER_SCENE,
                        MAX_TOTAL_SAMPLES,
                        &mut samples,
                    );
                }
            }
            if !samples.is_empty() {
                break;
            }
        }
        Ok(samples)
    }

    /// Reads period availability (`/api/reserve/current/period`) on the new venue system.
    pub async fn read_venue_period_availability(
        &self,
        scene_uuid: &str,
        site_uuid: &str,
        site_type: &str,
        start_date: &str,
        end_date: &str,
        start_time: &str,
        end_time: &str,
    ) -> Result<Vec<VenuePeriodSlot>, SportsAdapterError> {
        let token = self
            .venue_token
            .as_deref()
            .ok_or(SportsAdapterError::SessionExpired)?;
        let payload = serde_json::json!({
            "sceneUuid": scene_uuid,
            "siteUuid": site_uuid,
            "siteType": site_type,
            "resvKind": "PERIOD_RESERVE",
            "reserveStartDate": start_date,
            "reserveEndDate": end_date,
            "startTime": start_time,
            "endTime": end_time,
        });
        let json = match self
            .venue_api_post("/api/reserve/current/period", token, &payload)
            .await
        {
            Ok(j) if !parse_venue_period_slots_json(&j).is_empty() => j,
            Ok(j) => self
                .venue_api_post("/api/reserve/custom/current/period", token, &payload)
                .await
                .unwrap_or(j),
            Err(err) => self
                .venue_api_post("/api/reserve/custom/current/period", token, &payload)
                .await
                .map_err(|_| err)?,
        };
        Ok(parse_venue_period_slots_json(&json))
    }

    /// Reads personal credit-score records (`/api/user/getUserCredit`) on the new venue system.
    pub async fn read_venue_user_credit(
        &self,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<VenueCreditRecord>, SportsAdapterError> {
        let token = self
            .venue_token
            .as_deref()
            .ok_or(SportsAdapterError::SessionExpired)?;
        let path = format!("/api/user/getUserCredit?pageNum={page_num}&pageSize={page_size}");
        let json = self.venue_api_get(&path, token).await?;
        let mut out = Vec::new();
        if let Some(items) = extract_venue_data_items(&json) {
            for item in items {
                out.push(VenueCreditRecord {
                    scene_name: item.get("sceneName").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                    occur_date: item.get("occurDate").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                    score: item.get("thisUseScore").and_then(|v| v.as_i64()).unwrap_or(0),
                    kind_type: item.get("kindType").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                    active: item.get("status").and_then(|v| v.as_str()) == Some("Y"),
                    memo: item.get("memo").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                });
            }
        }
        Ok(out)
    }

    /// Reads historical reservations (`/api/reserve/historyRecord`) on the new venue system.
    pub async fn read_venue_history_records(
        &self,
        year: &str,
        start_date: &str,
        end_date: &str,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<VenueHistoryRecord>, SportsAdapterError> {
        let token = self
            .venue_token
            .as_deref()
            .ok_or(SportsAdapterError::SessionExpired)?;
        let payload = serde_json::json!({
            "pageSize": page_size,
            "pageNum": page_num,
            "year": year,
            "range": {
                "startTime": start_date,
                "endTime": end_date,
            }
        });
        let json = self
            .venue_api_post("/api/reserve/historyRecord", token, &payload)
            .await?;
        Ok(parse_venue_history_json(&json))
    }
}

fn venue_scene_priority_score(scene: &serde_json::Value, gym_id: &str, item_id: &str) -> u8 {
    let name = scene
        .get("sceneName")
        .or_else(|| scene.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if name.is_empty() {
        return 0;
    }
    let mut score = 0u8;
    let gym_keywords: &[&str] = match gym_id {
        "3998000" => &["气膜"],
        "4797914" => &["综合体育馆", "综体"],
        "4836273" => &["西体育馆", "西体"],
        _ => &[],
    };
    if gym_keywords.iter().any(|kw| name.contains(kw)) {
        score += 2;
    }
    let item_keywords: &[&str] = match item_id {
        "4045681" | "4797899" | "4836274" => &["羽毛球"],
        "4797900" => &["乒乓球"],
        _ => &[],
    };
    if item_keywords.iter().any(|kw| name.contains(kw)) {
        score += 1;
    }
    score
}

const DEFAULT_VENUE_SLOT_MINUTES: u32 = 60;

fn extract_venue_data_items(json: &serde_json::Value) -> Option<&Vec<serde_json::Value>> {
    json.get("data").and_then(|d| {
        d.as_array()
            .or_else(|| d.get("records").and_then(|v| v.as_array()))
            .or_else(|| d.get("rows").and_then(|v| v.as_array()))
            .or_else(|| d.get("list").and_then(|v| v.as_array()))
            .or_else(|| d.get("items").and_then(|v| v.as_array()))
    })
}

pub(crate) fn parse_venue_records_json(json: &serde_json::Value) -> Vec<SportsReservationRecord> {
    let mut records = Vec::new();
    let Some(items) = extract_venue_data_items(json) else {
        return records;
    };
    for item in items {
        let name = item
            .get("sceneName")
            .or_else(|| item.get("siteName"))
            .or_else(|| item.get("venueName"))
            .and_then(|v| v.as_str())
            .unwrap_or("体育场馆")
            .to_owned();
        let field = item
            .get("siteName")
            .or_else(|| item.get("roomName"))
            .or_else(|| item.get("devName"))
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .or_else(|| {
                item.get("siteVoList")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| s.get("siteName").and_then(|v| v.as_str()))
                            .collect::<Vec<_>>()
                            .join("、")
                    })
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_default();
        let time = item
            .get("resvTime")
            .or_else(|| item.get("timeRange"))
            .or_else(|| item.get("startTime"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let price = item
            .get("fee")
            .or_else(|| item.get("amount"))
            .or_else(|| item.get("totalFee"))
            .map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()))
            .unwrap_or_else(|| "0".to_owned());
        let method = item
            .get("resvStatusName")
            .or_else(|| item.get("statusName"))
            .or_else(|| item.get("resvStatus"))
            .map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()))
            .unwrap_or_else(|| PAID_METHOD.to_owned());
        let book_id = item
            .get("uuid")
            .or_else(|| item.get("resvUuid"))
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        records.push(SportsReservationRecord {
            name,
            field,
            time,
            price,
            method,
            book_timestamp: None,
            book_id,
            pay_id: None,
            selector: None,
        });
    }
    records
}

fn extract_json_time_str(v: &serde_json::Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    } else if let Some(n) = v.as_i64() {
        if n > 0 {
            return Some(n.to_string());
        }
    }
    None
}

fn format_venue_time_parts(
    date: Option<&str>,
    start: Option<&str>,
    end: Option<&str>,
) -> Option<String> {
    match (date, start, end) {
        (Some(d), Some(st), Some(en)) if !st.contains(d) => Some(format!("{d} {st}-{en}")),
        (_, Some(st), Some(en)) => {
            // If both start and end share the same "YYYY-MM-DD " prefix, compact to "YYYY-MM-DD HH:MM:SS-HH:MM:SS".
            if let (Some((d1, t1)), Some((d2, t2))) = (st.split_once(' '), en.split_once(' '))
                && d1 == d2
            {
                Some(format!("{d1} {t1}-{t2}"))
            } else {
                Some(format!("{st}-{en}"))
            }
        }
        (Some(d), Some(st), None) if !st.contains(d) => Some(format!("{d} {st}")),
        (_, Some(st), None) => Some(st.to_owned()),
        (Some(d), None, Some(en)) if !en.contains(d) => Some(format!("{d} {en}")),
        (_, None, Some(en)) => Some(en.to_owned()),
        (Some(d), None, None) => Some(d.to_owned()),
        (None, None, None) => None,
    }
}

fn extract_time_from_object(obj: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    let date = ["resvDate", "reserveDate", "useDate", "startDate", "date", "occurDate"]
        .into_iter()
        .find_map(|k| obj.get(k).and_then(extract_json_time_str));
    let start = ["startTime", "beginTime", "resvStartTime", "reserveStartTime", "start"]
        .into_iter()
        .find_map(|k| obj.get(k).and_then(extract_json_time_str));
    let end = [
        "endTime",
        "stopTime",
        "resvEndTime",
        "reserveEndTime",
        "resvRealEndTime",
        "end",
    ]
    .into_iter()
    .find_map(|k| obj.get(k).and_then(extract_json_time_str));
    if let Some(formatted) = format_venue_time_parts(date.as_deref(), start.as_deref(), end.as_deref()) {
        return Some(formatted);
    }
    ["rangeName", "timeRange", "name", "label"]
        .into_iter()
        .find_map(|k| obj.get(k).and_then(extract_json_time_str))
}

fn extract_venue_history_time(item: &serde_json::Value) -> String {
    if let Some(resv_time) = item.get("resvTime") {
        if let Some(s) = extract_json_time_str(resv_time) {
            return s;
        }
        if let Some(obj) = resv_time.as_object()
            && let Some(formatted) = extract_time_from_object(obj)
        {
            return formatted;
        }
    }
    for key in [
        "timeRange",
        "resvTimeStr",
        "reserveTime",
        "useTime",
        "timeInterval",
        "timeSlot",
        "timePeriod",
        "period",
    ] {
        if let Some(val) = item.get(key) {
            if let Some(s) = extract_json_time_str(val) {
                return s;
            }
            if let Some(obj) = val.as_object()
                && let Some(formatted) = extract_time_from_object(obj)
            {
                return formatted;
            }
        }
    }
    if let Some(periods) = item.get("periodTimes").and_then(|v| v.as_array()) {
        let parts: Vec<String> = periods
            .iter()
            .filter_map(|p| {
                extract_json_time_str(p)
                    .or_else(|| p.as_object().and_then(extract_time_from_object))
            })
            .collect();
        if !parts.is_empty() {
            return parts.join(", ");
        }
    }
    if let Some(obj) = item.as_object()
        && let Some(formatted) = extract_time_from_object(obj)
    {
        return formatted;
    }
    ["createTime", "addTime", "updateTime", "orderTime", "gmtCreate"]
        .into_iter()
        .find_map(|k| item.get(k).and_then(extract_json_time_str))
        .unwrap_or_default()
}

pub(crate) fn parse_venue_history_json(json: &serde_json::Value) -> Vec<VenueHistoryRecord> {
    let mut out = Vec::new();
    let Some(items) = extract_venue_data_items(json) else {
        return out;
    };
    for item in items {
        let site_names = item
            .get("siteVoList")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("siteName").and_then(|v| v.as_str()).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let status = item
            .get("resvStatusName")
            .or_else(|| item.get("statusName"))
            .or_else(|| item.get("resvStatus"))
            .map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()))
            .unwrap_or_default();
        let first_site = item
            .get("siteVoList")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first());
        let scene_uuid = item
            .get("sceneUuid")
            .or_else(|| first_site.and_then(|s| s.get("sceneUuid")))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let site_uuid = item
            .get("siteUuid")
            .or_else(|| first_site.and_then(|s| s.get("siteUuid").or_else(|| s.get("uuid"))))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let site_type = item
            .get("siteType")
            .or_else(|| first_site.and_then(|s| s.get("siteType")))
            .or_else(|| item.get("relatedType"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        out.push(VenueHistoryRecord {
            resv_uuid: item
                .get("resvUuid")
                .or_else(|| item.get("uuid"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned(),
            scene_name: item
                .get("sceneName")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned(),
            site_names,
            title: item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned(),
            resv_time: extract_venue_history_time(item),
            status,
            scene_uuid,
            site_uuid,
            site_type,
        });
    }
    out
}

fn parse_clock_minutes(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clock = trimmed
        .rsplit_once([' ', 'T'])
        .map(|(_, tail)| tail)
        .unwrap_or(trimmed);
    let mut parts = clock.split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next()?.parse().ok()?;
    if let Some(sec_str) = parts.next() {
        let sec: u32 = sec_str.split('.').next()?.parse().ok()?;
        if sec >= 60 {
            return None;
        }
    }
    if parts.next().is_some() {
        return None;
    }
    if hour == 24 && minute == 0 {
        return Some(1440);
    }
    if hour >= 24 || minute >= 60 {
        return None;
    }
    Some(hour * 60 + minute)
}

fn format_clock_minutes(minutes: u32) -> String {
    let clamped = minutes.min(1440);
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

fn extract_slot_step_minutes(item: &serde_json::Value) -> u32 {
    let containers = [
        Some(item),
        item.get("reserveRule"),
        item.get("openRule"),
        item.get("reserveStatus"),
        item.get("rule"),
    ];
    let fields = [
        "timeUnit",
        "unitTime",
        "step",
        "stepMinutes",
        "slotMinutes",
        "minResvTime",
        "minTime",
        "minDuration",
        "resvUnit",
    ];
    for container in containers.into_iter().flatten() {
        for field in fields {
            let Some(val) = container.get(field) else {
                continue;
            };
            let parsed = val.as_u64().or_else(|| {
                val.as_str()
                    .and_then(|s| s.trim().parse::<u64>().ok())
            });
            if let Some(raw) = parsed {
                let mins = if (15..=240).contains(&raw) {
                    Some(raw as u32)
                } else if raw >= 900 && raw % 60 == 0 && (15..=240).contains(&(raw / 60)) {
                    Some((raw / 60) as u32)
                } else {
                    None
                };
                if let Some(step) = mins {
                    return step;
                }
            }
        }
    }
    DEFAULT_VENUE_SLOT_MINUTES
}

fn extract_range_pairs(value: Option<&serde_json::Value>) -> Vec<(String, String)> {
    value
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    let start = r
                        .get("startTime")
                        .or_else(|| r.get("beginTime"))
                        .or_else(|| r.get("start"))
                        .and_then(|v| v.as_str())?
                        .trim();
                    let end = r
                        .get("endTime")
                        .or_else(|| r.get("stopTime"))
                        .or_else(|| r.get("end"))
                        .and_then(|v| v.as_str())?
                        .trim();
                    if start.is_empty() || end.is_empty() {
                        None
                    } else {
                        Some((start.to_owned(), end.to_owned()))
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn extract_occupied_ranges(item: &serde_json::Value) -> Vec<(u32, u32)> {
    let containers = [item.get("reserveStatus"), Some(item)];
    let fields = [
        "reserveInfo",
        "usedRange",
        "occupiedRange",
        "unavailableRange",
        "reserveRange",
        "resvList",
        "reserveList",
    ];
    let mut occupied = Vec::new();
    for container in containers.into_iter().flatten() {
        for field in fields {
            for (s, e) in extract_range_pairs(container.get(field)) {
                if let (Some(sm), Some(em)) = (parse_clock_minutes(&s), parse_clock_minutes(&e))
                    && em > sm
                {
                    occupied.push((sm, em));
                }
            }
            if let Some(obj) = container.get(field).and_then(|v| v.as_object()) {
                let s = obj
                    .get("startTime")
                    .or_else(|| obj.get("beginTime"))
                    .and_then(|v| v.as_str());
                let e = obj.get("endTime").and_then(|v| v.as_str());
                if let (Some(s), Some(e)) = (s, e)
                    && let (Some(sm), Some(em)) = (parse_clock_minutes(s), parse_clock_minutes(e))
                    && em > sm
                {
                    occupied.push((sm, em));
                }
            }
        }
    }
    occupied
}

fn extract_reserve_rule_later_line_minutes(item: &serde_json::Value) -> Option<u32> {
    let rule = item.get("reserveRule").or_else(|| item.get("rule"))?;
    let raw = rule
        .get("laterLineTime")
        .or_else(|| rule.get("latestEndTime"))
        .and_then(|v| v.as_str())?;
    parse_clock_minutes(raw)
}

fn overlaps_any(start: u32, end: u32, occupied: &[(u32, u32)]) -> bool {
    occupied.iter().any(|&(os, oe)| start < oe && os < end)
}

fn slice_time_range_with_cap(
    start_raw: &str,
    end_raw: &str,
    step_minutes: u32,
    later_line_cap: Option<u32>,
) -> Vec<(String, Option<(u32, u32)>)> {
    if let (Some(cap), Some(start_min), Some(end_min)) = (
        later_line_cap,
        parse_clock_minutes(start_raw),
        parse_clock_minutes(end_raw),
    ) {
        let effective_end = if end_min == 1439 { 1440 } else { end_min };
        if cap > start_min && cap < effective_end {
            let cap_str = format_clock_minutes(cap);
            return slice_time_range(start_raw, &cap_str, step_minutes);
        }
    }
    slice_time_range(start_raw, end_raw, step_minutes)
}

fn slice_time_range(
    start_raw: &str,
    end_raw: &str,
    step_minutes: u32,
) -> Vec<(String, Option<(u32, u32)>)> {
    let step = step_minutes.max(15);
    let (Some(start_min), Some(mut end_min)) =
        (parse_clock_minutes(start_raw), parse_clock_minutes(end_raw))
    else {
        return vec![(format!("{start_raw}-{end_raw}"), None)];
    };
    // Normalize 23:59 / 23:59:59 to 24:00 (1440) when slicing whole-day windows.
    if end_min == 1439 && start_min % step == 0 {
        end_min = 1440;
    }
    if end_min <= start_min {
        return vec![(format!("{start_raw}-{end_raw}"), None)];
    }
    if end_min - start_min <= step {
        return vec![(
            format!(
                "{}-{}",
                format_clock_minutes(start_min),
                format_clock_minutes(end_min)
            ),
            Some((start_min, end_min)),
        )];
    }
    let mut slices = Vec::new();
    let mut cur = start_min;
    while cur < end_min {
        let next = (cur + step).min(end_min);
        slices.push((
            format!("{}-{}", format_clock_minutes(cur), format_clock_minutes(next)),
            Some((cur, next)),
        ));
        cur = next;
    }
    slices
}

fn extract_optional_cost(obj: &serde_json::Value) -> Option<String> {
    obj.get("price")
        .or_else(|| obj.get("fee"))
        .or_else(|| obj.get("cost"))
        .or_else(|| {
            obj.get("userFeeDetails")
                .and_then(|u| u.get("chargingUnitPrice"))
        })
        .and_then(|v| {
            if v.is_null() {
                None
            } else if let Some(s) = v.as_str() {
                let t = s.trim();
                (!t.is_empty()).then(|| t.to_owned())
            } else {
                Some(v.to_string())
            }
        })
}

fn format_hm_clock(raw: &str) -> String {
    if let Some(mins) = parse_clock_minutes(raw) {
        let normalized = if mins == 1439 { 1440 } else { mins };
        format_clock_minutes(normalized)
    } else {
        raw.trim().to_owned()
    }
}

fn is_synthetic_full_day_range(start_raw: &str, end_raw: &str) -> bool {
    matches!(
        (parse_clock_minutes(start_raw), parse_clock_minutes(end_raw)),
        (Some(0), Some(1439 | 1440))
    )
}

fn slot_reserve_status_code(slot: &serde_json::Value) -> Option<i64> {
    let code = slot.get("reserveStatus")?.get("code")?;
    code.as_i64()
        .or_else(|| code.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
}

fn parse_explicit_slot_bookable(slot: &serde_json::Value, base_bookable: bool) -> bool {
    if let Some(b) = slot
        .get("canBook")
        .or_else(|| slot.get("available"))
        .or_else(|| slot.get("isFree"))
        .and_then(|v| v.as_bool())
    {
        return b;
    }

    // Check capacity exhaustion (`allowUserNum` vs `resvUserNum`) when present.
    if let (Some(allow), Some(resv)) = (
        slot.get("allowUserNum").and_then(|v| v.as_i64()),
        slot.get("resvUserNum").and_then(|v| v.as_i64()),
    ) && allow > 0
        && resv >= allow
    {
        return false;
    }

    // `sessionVo` slots carry numeric `state` (0=disabled, 1=bookable, 2=booked)
    // and nested `reserveStatus.reserveStatus` ("Y"/"N").
    let state_bookable = slot.get("state").and_then(|v| {
        if let Some(n) = v.as_i64() {
            Some(n == 1)
        } else {
            v.as_str()
                .map(|s| matches!(s.trim(), "1" | "Y" | "FREE" | "AVAILABLE"))
        }
    });
    let nested_status_bookable = slot
        .get("reserveStatus")
        .and_then(|r| r.get("reserveStatus"))
        .and_then(|v| v.as_str())
        .map(|s| s.eq_ignore_ascii_case("Y"));

    match (state_bookable, nested_status_bookable) {
        (Some(s), Some(r)) => s && r,
        (Some(s), None) => s,
        (None, Some(r)) => r,
        (None, None) => slot
            .get("status")
            .and_then(|v| v.as_str())
            .map(|s| matches!(s, "Y" | "1" | "FREE" | "AVAILABLE"))
            .unwrap_or(base_bookable),
    }
}

fn parse_flat_range(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    let (left, right) = trimmed
        .split_once('-')
        .or_else(|| trimmed.split_once('~'))
        .or_else(|| trimmed.split_once('～'))?;
    let left = left.trim();
    let right = right.trim();
    if parse_clock_minutes(left).is_some() && parse_clock_minutes(right).is_some() {
        Some((left.to_owned(), right.to_owned()))
    } else {
        None
    }
}


pub(crate) fn parse_venue_period_slots_json(json: &serde_json::Value) -> Vec<VenuePeriodSlot> {
    let mut out = Vec::new();
    let Some(groups) = json
        .get("data")
        .and_then(|d| {
            d.get("groupReserveVos")
                .or_else(|| d.get("records"))
                .or_else(|| d.get("list"))
                .and_then(|v| v.as_array())
                .or_else(|| d.as_array())
        })
    else {
        return out;
    };

    for g in groups {
        let current_date = g
            .get("currentDate")
            .or_else(|| g.get("reserveDate"))
            .or_else(|| g.get("date"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        let reserve_status_code = g
            .get("reserveStatus")
            .and_then(|r| r.get("code"))
            .and_then(|v| v.as_i64());
        let reserve_status_str = g
            .get("reserveStatus")
            .and_then(|r| r.get("reserveStatus"))
            .and_then(|v| v.as_str());
        let open_status_str = g
            .get("openRule")
            .and_then(|r| r.get("openStatus"))
            .and_then(|v| v.as_str());
        let mut available = reserve_status_str == Some("Y");
        let step_minutes = extract_slot_step_minutes(g);
        let later_line_cap = extract_reserve_rule_later_line_minutes(g);
        let mut open_ranges: Vec<(String, String)> = Vec::new();

        // 1. Prefer explicit `sessionVo` slots when present.
        let session_vo = [g.get("reserveStatus"), Some(g)]
            .into_iter()
            .flatten()
            .find_map(|c| c.get("sessionVo").and_then(|v| v.as_array()))
            .filter(|arr| !arr.is_empty());
        if let Some(slots) = session_vo {
            for slot in slots {
                if matches!(slot_reserve_status_code(slot), Some(401000137 | 40100060)) {
                    continue;
                }
                let s = slot
                    .get("beginTime")
                    .or_else(|| slot.get("startTime"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or_default();
                let e = slot
                    .get("endTime")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or_default();
                if !s.is_empty() && !e.is_empty() && s != e {
                    if parse_explicit_slot_bookable(slot, available) {
                        available = true;
                    }
                    open_ranges.push((format_hm_clock(s), format_hm_clock(e)));
                }
            }
        }

        // 2. Fallback to `reserveStatus.availableRange`.
        if open_ranges.is_empty() {
            let avail_pairs = extract_range_pairs(
                g.get("reserveStatus")
                    .and_then(|r| r.get("availableRange")),
            );
            for (s, e) in avail_pairs {
                for (label, bounds) in slice_time_range_with_cap(&s, &e, step_minutes, later_line_cap) {
                    if let Some((sm, em)) = bounds {
                        open_ranges.push((format_clock_minutes(sm), format_clock_minutes(em)));
                    } else if let Some((a, b)) = label.split_once('-') {
                        open_ranges.push((a.to_owned(), b.to_owned()));
                    } else {
                        open_ranges.push((s.clone(), e.clone()));
                    }
                }
            }
            if !open_ranges.is_empty() {
                available = true;
            }
        }

        // 3. Fallback to `openRule.openTime`.
        if open_ranges.is_empty() {
            let raw_pairs = extract_range_pairs(g.get("openRule").and_then(|r| r.get("openTime")));
            for (s, e) in raw_pairs {
                let (eff_s, eff_e) = if is_synthetic_full_day_range(&s, &e) {
                    if open_status_str == Some("Y")
                        && (available || reserve_status_code == Some(401000316))
                    {
                        ("08:00".to_owned(), "22:00".to_owned())
                    } else {
                        continue;
                    }
                } else {
                    (s, e)
                };
                for (label, bounds) in
                    slice_time_range_with_cap(&eff_s, &eff_e, step_minutes, later_line_cap)
                {
                    if let Some((sm, em)) = bounds {
                        open_ranges.push((format_clock_minutes(sm), format_clock_minutes(em)));
                    } else if let Some((a, b)) = label.split_once('-') {
                        open_ranges.push((a.to_owned(), b.to_owned()));
                    } else {
                        open_ranges.push((eff_s.clone(), eff_e.clone()));
                    }
                }
            }
        }

        out.push(VenuePeriodSlot {
            current_date,
            available,
            open_ranges,
        });
    }
    out
}

fn parse_venue_page_items(
    page_json: &serde_json::Value,
    gym_id: &str,
    item_id: &str,
    date: &str,
) -> Vec<SportsResource> {
    let Some(items) = extract_venue_data_items(page_json) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in items {
        let field_name = item
            .get("siteName")
            .or_else(|| item.get("name"))
            .or_else(|| item.get("roomName"))
            .and_then(|v| v.as_str())
            .unwrap_or("场地")
            .to_owned();
        let base_id = item
            .get("uuid")
            .or_else(|| item.get("siteUuid"))
            .or_else(|| item.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        if base_id.is_empty() {
            continue;
        }
        let open_status = item
            .get("openRule")
            .and_then(|r| r.get("openStatus"))
            .and_then(|v| v.as_str())
            .unwrap_or("Y");
        let reserve_status = item
            .get("reserveStatus")
            .and_then(|r| r.get("reserveStatus"))
            .and_then(|v| v.as_str())
            .unwrap_or("Y");
        let base_bookable = open_status == "Y" && reserve_status == "Y";
        let step_minutes = extract_slot_step_minutes(item);
        let occupied = extract_occupied_ranges(item);
        let later_line_cap = extract_reserve_rule_later_line_minutes(item);
        let item_cost = extract_optional_cost(item);

        // 1. Prefer explicit pre-split slot arrays when provided by the deployment.
        // Production `www.sports.tsinghua.edu.cn/venue/` returns `sessionVo` on each
        // venue item with `beginTime`/`endTime`, numeric `state` (0/1/2), and
        // per-slot `reserveStatus`.
        let explicit_slots = [item.get("reserveStatus"), Some(item)]
            .into_iter()
            .flatten()
            .find_map(|container| {
                [
                    "sessionVo",
                    "timeSlotList",
                    "timeSectionList",
                    "periodList",
                    "slotList",
                    "timeList",
                    "resvTimeList",
                ]
                .into_iter()
                .find_map(|key| {
                    container
                        .get(key)
                        .and_then(|v| v.as_array())
                        .filter(|arr| !arr.is_empty())
                        .map(|arr| (key == "sessionVo", arr))
                })
            });

        if let Some((is_session_vo, slot_arr)) = explicit_slots {
            // Production frontend marks a venue closed when `sessionVo` has a
            // single placeholder entry with `beginTime == endTime` and bit 0 of
            // `property` unset.
            if is_session_vo && slot_arr.len() == 1 {
                let s0 = &slot_arr[0];
                let b0 = s0.get("beginTime").and_then(|v| v.as_str()).map(str::trim);
                let e0 = s0.get("endTime").and_then(|v| v.as_str()).map(str::trim);
                let prop = s0.get("property").and_then(|v| v.as_i64()).unwrap_or(0);
                if b0.is_some() && b0 == e0 && (prop & 1) == 0 {
                    continue;
                }
            }

            let mut slice_idx = 0usize;
            for slot in slot_arr {
                // Skip non-open time slots filtered out by the production frontend.
                if is_session_vo
                    && matches!(slot_reserve_status_code(slot), Some(401000137 | 40100060))
                {
                    continue;
                }
                let start = slot
                    .get("startTime")
                    .or_else(|| slot.get("beginTime"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or_default();
                let end = slot
                    .get("endTime")
                    .or_else(|| slot.get("stopTime"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or_default();
                if start.is_empty() || end.is_empty() || start == end {
                    continue;
                }
                let slot_bookable = parse_explicit_slot_bookable(slot, base_bookable);
                let slot_cost = extract_optional_cost(slot).or_else(|| item_cost.clone());
                let slot_base_id = slot
                    .get("uuid")
                    .or_else(|| slot.get("id"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&base_id);

                let slices = if is_session_vo {
                    let bounds = match (parse_clock_minutes(start), parse_clock_minutes(end)) {
                        (Some(sm), Some(em)) => Some((sm, if em == 1439 { 1440 } else { em })),
                        _ => None,
                    };
                    vec![(
                        format!("{}-{}", format_hm_clock(start), format_hm_clock(end)),
                        bounds,
                    )]
                } else {
                    slice_time_range(start, end, step_minutes)
                };

                for (session, bounds) in slices {
                    let is_occupied =
                        bounds.is_some_and(|(sm, em)| overlaps_any(sm, em, &occupied));
                    let can_book = slot_bookable && !is_occupied;
                    let slot_id = format!("{slot_base_id}#{slice_idx}");
                    slice_idx += 1;
                    out.push(SportsResource {
                        res_id: slot_id.clone(),
                        res_hash: slot_id,
                        time_session: session,
                        field_name: field_name.clone(),
                        overlay_size: None,
                        can_net_book: can_book,
                        cost: slot_cost.clone(),
                        book_id: None,
                        locked: Some(!can_book),
                        user_type: None,
                        payment_status: None,
                        gym_id: gym_id.to_owned(),
                        item_id: item_id.to_owned(),
                        date: date.to_owned(),
                        selector: None,
                    });
                }
            }
            if slice_idx > 0 || is_session_vo {
                continue;
            }
        }

        // 2. Prefer explicit `availableRange` windows from `reserveStatus`,
        // slicing continuous multi-hour ranges into bookable time slices.
        let available_ranges = extract_range_pairs(
            item.get("reserveStatus")
                .and_then(|r| r.get("availableRange")),
        );

        if !available_ranges.is_empty() {
            let mut slice_idx = 0usize;
            for (start, end) in available_ranges {
                for (session, bounds) in slice_time_range_with_cap(&start, &end, step_minutes, later_line_cap) {
                    let is_occupied =
                        bounds.is_some_and(|(sm, em)| overlaps_any(sm, em, &occupied));
                    let can_book = base_bookable && !is_occupied;
                    let slot_id = format!("{base_id}#{slice_idx}");
                    slice_idx += 1;
                    out.push(SportsResource {
                        res_id: slot_id.clone(),
                        res_hash: slot_id,
                        time_session: session,
                        field_name: field_name.clone(),
                        overlay_size: None,
                        can_net_book: can_book,
                        cost: item_cost.clone(),
                        book_id: None,
                        locked: Some(!can_book),
                        user_type: None,
                        payment_status: None,
                        gym_id: gym_id.to_owned(),
                        item_id: item_id.to_owned(),
                        date: date.to_owned(),
                        selector: None,
                    });
                }
            }
            continue;
        }

        // 3. Fall back to `openRule.openTime` ranges, also sliced into bookable intervals.
        if open_status != "Y" {
            continue;
        }
        let open_ranges = extract_range_pairs(
            item.get("openRule").and_then(|r| r.get("openTime")),
        );

        if !open_ranges.is_empty() {
            let mut slice_idx = 0usize;
            for (start, end) in open_ranges {
                // Live Tsinghua venue API returns code 401000316 ("申请表单信息缺失")
                // alongside `openStatus: "Y"` and `00:00-23:59` when a venue requires
                // form details at booking time. In that case, slice standard campus
                // sports hours (08:00-22:00) instead of discarding the venue.
                let is_form_info_missing = item
                    .get("reserveStatus")
                    .and_then(|r| r.get("code"))
                    .and_then(|v| v.as_i64())
                    == Some(401000316);
                let (eff_start, eff_end) =
                    if !base_bookable && is_synthetic_full_day_range(&start, &end) {
                        if is_form_info_missing {
                            ("08:00".to_owned(), "22:00".to_owned())
                        } else {
                            continue;
                        }
                    } else {
                        (start.clone(), end.clone())
                    };
                let start = eff_start;
                let end = eff_end;
                for (session, bounds) in slice_time_range_with_cap(&start, &end, step_minutes, later_line_cap) {
                    let is_occupied =
                        bounds.is_some_and(|(sm, em)| overlaps_any(sm, em, &occupied));
                    let can_book = base_bookable && !is_occupied;
                    let slot_id = format!("{base_id}#{slice_idx}");
                    slice_idx += 1;
                    out.push(SportsResource {
                        res_id: slot_id.clone(),
                        res_hash: slot_id,
                        time_session: session,
                        field_name: field_name.clone(),
                        overlay_size: None,
                        can_net_book: can_book,
                        cost: item_cost.clone(),
                        book_id: None,
                        locked: Some(!can_book),
                        user_type: None,
                        payment_status: None,
                        gym_id: gym_id.to_owned(),
                        item_id: item_id.to_owned(),
                        date: date.to_owned(),
                        selector: None,
                    });
                }
            }
            continue;
        }

        // 4. Final fallback for flat string `openTime` / `timeRange`.
        let open_time = item
            .get("openTime")
            .or_else(|| item.get("timeRange"))
            .and_then(|v| v.as_str())
            .unwrap_or("全天")
            .to_owned();
        if let Some((start, end)) = parse_flat_range(&open_time) {
            let mut slice_idx = 0usize;
            for (session, bounds) in slice_time_range_with_cap(&start, &end, step_minutes, later_line_cap) {
                let is_occupied =
                    bounds.is_some_and(|(sm, em)| overlaps_any(sm, em, &occupied));
                let can_book = base_bookable && !is_occupied;
                let slot_id = format!("{base_id}#{slice_idx}");
                slice_idx += 1;
                out.push(SportsResource {
                    res_id: slot_id.clone(),
                    res_hash: slot_id,
                    time_session: session,
                    field_name: field_name.clone(),
                    overlay_size: None,
                    can_net_book: can_book,
                    cost: item_cost.clone(),
                    book_id: None,
                    locked: Some(!can_book),
                    user_type: None,
                    payment_status: None,
                    gym_id: gym_id.to_owned(),
                    item_id: item_id.to_owned(),
                    date: date.to_owned(),
                    selector: None,
                });
            }
            continue;
        }
        out.push(SportsResource {
            res_id: base_id.clone(),
            res_hash: base_id,
            time_session: open_time,
            field_name,
            overlay_size: None,
            can_net_book: base_bookable,
            cost: item_cost,
            book_id: None,
            locked: Some(!base_bookable),
            user_type: None,
            payment_status: None,
            gym_id: gym_id.to_owned(),
            item_id: item_id.to_owned(),
            date: date.to_owned(),
            selector: None,
        });
    }
    out
}

#[cfg(test)]
mod venue_page_parser_tests {
    use super::*;

    #[test]
    fn parses_available_ranges_from_current_page_array() {
        let payload = serde_json::json!({
            "code": 0,
            "data": [
                {
                    "uuid": "site-1",
                    "siteName": "气膜馆1号羽毛球场",
                    "openRule": {
                        "openStatus": "Y",
                        "openTime": [{"startTime": "08:00", "endTime": "22:00"}]
                    },
                    "reserveStatus": {
                        "reserveStatus": "Y",
                        "availableRange": [
                            {"startTime": "18:00", "endTime": "19:00"},
                            {"startTime": "19:00", "endTime": "20:00"}
                        ]
                    }
                }
            ]
        });
        let slots = parse_venue_page_items(&payload, "3998000", "4045681", "2026-12-15");
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].field_name, "气膜馆1号羽毛球场");
        assert_eq!(slots[0].time_session, "18:00-19:00");
        assert!(slots[0].can_net_book);
        assert_eq!(slots[1].time_session, "19:00-20:00");
    }

    #[test]
    fn slices_full_day_24h_range_into_hourly_slots() {
        let payload = serde_json::json!({
            "code": 0,
            "data": [
                {
                    "uuid": "site-24h",
                    "siteName": "西体育馆1号场",
                    "openRule": {
                        "openStatus": "Y",
                        "openTime": [{"startTime": "00:00:00", "endTime": "23:59:59"}]
                    },
                    "reserveStatus": {
                        "reserveStatus": "Y",
                        "availableRange": [{"startTime": "00:00:00", "endTime": "23:59:59"}]
                    }
                }
            ]
        });
        let slots = parse_venue_page_items(&payload, "3998000", "4045681", "2026-12-16");
        assert_eq!(slots.len(), 24);
        assert_eq!(slots[0].time_session, "00:00-01:00");
        assert_eq!(slots[8].time_session, "08:00-09:00");
        assert_eq!(slots[23].time_session, "23:00-24:00");
        assert!(slots.iter().all(|s| s.can_net_book && s.locked == Some(false)));
    }

    #[test]
    fn parses_open_rule_fallback_from_paginated_records_and_slices_hourly() {
        let payload = serde_json::json!({
            "code": 0,
            "data": {
                "records": [
                    {
                        "siteUuid": "site-2",
                        "name": "综体2号场",
                        "openRule": {
                            "openStatus": "Y",
                            "openTime": [{"startTime": "09:00", "endTime": "21:00"}]
                        },
                        "reserveStatus": {
                            "reserveStatus": "N",
                            "availableRange": []
                        }
                    }
                ]
            }
        });
        let slots = parse_venue_page_items(&payload, "4797914", "4797899", "2026-12-15");
        assert_eq!(slots.len(), 12);
        assert_eq!(slots[0].field_name, "综体2号场");
        assert_eq!(slots[0].time_session, "09:00-10:00");
        assert_eq!(slots[11].time_session, "20:00-21:00");
        assert!(slots.iter().all(|s| !s.can_net_book && s.locked == Some(true)));
    }

    #[test]
    fn respects_custom_time_unit_and_marks_occupied_slices() {
        let payload = serde_json::json!({
            "code": 0,
            "data": [
                {
                    "uuid": "site-30m",
                    "siteName": "乒乓球1号台",
                    "reserveRule": { "timeUnit": 30 },
                    "openRule": { "openStatus": "Y" },
                    "reserveStatus": {
                        "reserveStatus": "Y",
                        "availableRange": [{"startTime": "14:00", "endTime": "16:00"}],
                        "usedRange": [{"startTime": "14:30", "endTime": "15:00"}]
                    }
                }
            ]
        });
        let slots = parse_venue_page_items(&payload, "3998000", "4045681", "2026-12-16");
        assert_eq!(slots.len(), 4);
        assert_eq!(slots[0].time_session, "14:00-14:30");
        assert!(slots[0].can_net_book);
        assert_eq!(slots[1].time_session, "14:30-15:00");
        assert!(!slots[1].can_net_book);
        assert_eq!(slots[1].locked, Some(true));
        assert_eq!(slots[2].time_session, "15:00-15:30");
        assert!(slots[2].can_net_book);
        assert_eq!(slots[3].time_session, "15:30-16:00");
        assert!(slots[3].can_net_book);
    }

    #[test]
    fn parses_session_vo_slots_with_real_hours_states_and_prices() {
        let payload = serde_json::json!({
            "code": 0,
            "data": [
                {
                    "uuid": "site-qimo-1",
                    "siteName": "气膜馆1号羽毛球场",
                    "openRule": {
                        "openStatus": "Y",
                        "openTime": [{"startTime": "00:00:00", "endTime": "23:59:59"}]
                    },
                    "reserveStatus": {
                        "reserveStatus": "Y",
                        "availableRange": []
                    },
                    "sessionVo": [
                        {
                            "uuid": "sess-closed",
                            "beginTime": "07:00",
                            "endTime": "08:00",
                            "state": 0,
                            "reserveStatus": {"reserveStatus": "N", "code": 401000137}
                        },
                        {
                            "uuid": "sess-1",
                            "beginTime": "08:00",
                            "endTime": "09:00",
                            "state": 1,
                            "reserveStatus": {"reserveStatus": "Y", "code": 0},
                            "userFeeDetails": {"chargingMode": 1, "chargingUnitPrice": 40}
                        },
                        {
                            "uuid": "sess-2",
                            "beginTime": "09:00",
                            "endTime": "10:00",
                            "state": 2,
                            "reserveStatus": {"reserveStatus": "N", "code": 0},
                            "userFeeDetails": {"chargingMode": 1, "chargingUnitPrice": 40}
                        },
                        {
                            "uuid": "sess-3",
                            "beginTime": "10:00:00",
                            "endTime": "11:30:00",
                            "state": 1,
                            "reserveStatus": {"reserveStatus": "Y", "code": 0},
                            "userFeeDetails": {"chargingMode": 1, "chargingUnitPrice": 60}
                        }
                    ]
                }
            ]
        });
        let slots = parse_venue_page_items(&payload, "3998000", "4045681", "2026-12-18");
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0].time_session, "08:00-09:00");
        assert!(slots[0].can_net_book);
        assert_eq!(slots[0].locked, Some(false));
        assert_eq!(slots[0].cost.as_deref(), Some("40"));

        assert_eq!(slots[1].time_session, "09:00-10:00");
        assert!(!slots[1].can_net_book);
        assert_eq!(slots[1].locked, Some(true));

        assert_eq!(slots[2].time_session, "10:00-11:30");
        assert!(slots[2].can_net_book);
        assert_eq!(slots[2].cost.as_deref(), Some("60"));
    }

    #[test]
    fn skips_synthetic_24h_unbookable_open_rule_midnight_slots() {
        let payload = serde_json::json!({
            "code": 0,
            "data": [
                {
                    "uuid": "site-closed-24h",
                    "siteName": "综合体育馆3号场",
                    "openRule": {
                        "openStatus": "Y",
                        "openTime": [{"startTime": "00:00:00", "endTime": "23:59:59"}]
                    },
                    "reserveStatus": {
                        "reserveStatus": "N",
                        "availableRange": []
                    }
                }
            ]
        });
        let slots = parse_venue_page_items(&payload, "4797914", "4797899", "2026-12-18");
        assert!(slots.is_empty(), "must not fabricate 00:00-01:00 unbookable slots");
    }

    #[test]
    fn parses_explicit_time_slot_list_with_prices() {
        let payload = serde_json::json!({
            "code": 0,
            "data": [
                {
                    "uuid": "site-explicit",
                    "siteName": "游泳馆泳道1",
                    "timeSlotList": [
                        {"uuid": "slot-a", "startTime": "10:00", "endTime": "11:00", "canBook": true, "price": "20"},
                        {"uuid": "slot-b", "startTime": "11:00", "endTime": "12:00", "canBook": false, "price": "20"}
                    ]
                }
            ]
        });
        let slots = parse_venue_page_items(&payload, "3998000", "4045681", "2026-12-16");
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].time_session, "10:00-11:00");
        assert!(slots[0].can_net_book);
        assert_eq!(slots[0].cost.as_deref(), Some("20"));
        assert_eq!(slots[1].time_session, "11:00-12:00");
        assert!(!slots[1].can_net_book);
    }

    #[test]
    fn parses_paginated_venue_records_and_history_envelopes() {
        let rec_json = serde_json::json!({
            "code": 0,
            "data": {
                "records": [
                    {
                        "resvUuid": "r-101",
                        "sceneName": "气膜馆羽毛球",
                        "siteVoList": [{"siteName": "3号场"}],
                        "resvTime": "2026-12-18 18:00-19:00",
                        "fee": 40,
                        "resvStatusName": "已预约"
                    }
                ]
            }
        });
        let recs = parse_venue_records_json(&rec_json);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].name, "气膜馆羽毛球");
        assert_eq!(recs[0].field, "3号场");
        assert_eq!(recs[0].time, "2026-12-18 18:00-19:00");
        assert_eq!(recs[0].price, "40");
        assert_eq!(recs[0].book_id.as_deref(), Some("r-101"));

        let hist_json = serde_json::json!({
            "code": 0,
            "data": {
                "rows": [
                    {
                        "resvUuid": "h-202",
                        "sceneName": "综体羽毛球",
                        "siteVoList": [{"siteName": "1号场"}],
                        "title": "羽毛球预约",
                        "resvTime": "2026-11-10 19:00-20:00",
                        "resvStatusName": "已完成"
                    }
                ]
            }
        });
        let hist = parse_venue_history_json(&hist_json);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].resv_uuid, "h-202");
        assert_eq!(hist[0].site_names, vec!["1号场".to_owned()]);
        assert_eq!(hist[0].status, "已完成");
    }

    #[test]
    fn prioritizes_matching_scene_for_preset_ids() {
        let other = serde_json::json!({"uuid": "a", "sceneName": "游泳馆"});
        let qimo = serde_json::json!({"uuid": "b", "sceneName": "气膜馆羽毛球场"});
        assert!(
            venue_scene_priority_score(&qimo, "3998000", "4045681")
                > venue_scene_priority_score(&other, "3998000", "4045681")
        );
    }

    #[test]
    fn parses_venue_history_nested_resv_time_object() {
        let hist_json = serde_json::json!({
            "code": 0,
            "data": {
                "records": [
                    {
                        "resvUuid": "h-nested-1",
                        "sceneName": "气膜馆羽毛球场",
                        "siteVoList": [{"siteName": "3号场"}],
                        "resvTime": {
                            "startTime": "2026-01-01 07:00:00",
                            "endTime": "2026-01-01 07:50:00",
                            "rangeName": ""
                        },
                        "resvStatus": "FINISHED"
                    }
                ]
            }
        });
        let hist = parse_venue_history_json(&hist_json);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].resv_uuid, "h-nested-1");
        assert_eq!(hist[0].resv_time, "2026-01-01 07:00:00-07:50:00");
        assert_eq!(hist[0].status, "FINISHED");
    }

    #[test]
    fn collect_venue_scene_page_samples_spans_multiple_scenes_up_to_cap() {
        let mut samples = Vec::new();
        for idx in 1..=8 {
            let scene_uuid = format!("scene-{idx}");
            let page_json = serde_json::json!({
                "code": 200,
                "data": {
                    "records": [
                        { "uuid": format!("site-{idx}-a"), "siteType": "DEV" },
                        { "uuid": format!("site-{idx}-b"), "siteType": "SITE" },
                        { "uuid": format!("site-{idx}-c"), "siteType": "DEV" }
                    ]
                }
            });
            collect_venue_scene_page_samples(&scene_uuid, "DEV", &page_json, 2, 16, &mut samples);
        }
        assert_eq!(samples.len(), 16);
        assert_eq!(samples[0], ("scene-1".into(), "site-1-a".into(), "DEV".into()));
        assert_eq!(samples[1], ("scene-1".into(), "site-1-b".into(), "SITE".into()));
        assert_eq!(samples[14], ("scene-8".into(), "site-8-a".into(), "DEV".into()));
        assert_eq!(samples[15], ("scene-8".into(), "site-8-b".into(), "SITE".into()));

        // Adding a 9th scene respects the total cap of 16.
        let extra_json = serde_json::json!({
            "code": 200,
            "data": [{ "uuid": "site-9-a" }]
        });
        collect_venue_scene_page_samples("scene-9", "DEV", &extra_json, 2, 16, &mut samples);
        assert_eq!(samples.len(), 16);
    }

    #[test]
    fn parses_venue_history_scene_site_identifiers() {
        let hist_json = serde_json::json!({
            "code": 0,
            "data": {
                "records": [
                    {
                        "resvUuid": "h-ids-1",
                        "sceneUuid": "scene-abc",
                        "sceneName": "综合体育馆羽毛球场",
                        "siteVoList": [
                            { "siteUuid": "site-xyz", "siteName": "2号场", "siteType": "SITE" }
                        ],
                        "resvStatusName": "已完成"
                    }
                ]
            }
        });
        let hist = parse_venue_history_json(&hist_json);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].scene_uuid.as_deref(), Some("scene-abc"));
        assert_eq!(hist[0].site_uuid.as_deref(), Some("site-xyz"));
        assert_eq!(hist[0].site_type.as_deref(), Some("SITE"));
    }

    #[test]
    fn parses_form_info_missing_401000316_venue_into_standard_daytime_slots() {
        let payload = serde_json::json!({
            "code": 0,
            "data": {
                "records": [{
                    "uuid": "site-pingpong-1",
                    "siteName": "北体乒乓球1号台",
                    "openRule": {
                        "openStatus": "Y",
                        "openTime": [{"startTime": "00:00", "endTime": "23:59"}]
                    },
                    "reserveStatus": {
                        "reserveStatus": "N",
                        "code": 401000316,
                        "reserveStatusReason": "申请表单信息缺失",
                        "availableRange": []
                    }
                }]
            }
        });
        let slots = parse_venue_page_items(&payload, "4797914", "4797900", "2026-12-19");
        assert!(!slots.is_empty(), "should emit daytime slots for 401000316");
        assert_eq!(slots.first().unwrap().time_session, "08:00-09:00");
        assert_eq!(slots.last().unwrap().time_session, "21:00-22:00");
    }

    #[test]
    fn parses_venue_period_slots_from_session_vo_and_available_range() {
        let payload = serde_json::json!({
            "code": 0,
            "data": {
                "groupReserveVos": [
                    {
                        "currentDate": "2026-12-19",
                        "reserveStatus": {
                            "reserveStatus": "Y",
                            "availableRange": [
                                {"startTime": "09:00", "endTime": "11:00"}
                            ]
                        }
                    },
                    {
                        "currentDate": "2026-12-20",
                        "reserveStatus": {
                            "reserveStatus": "Y",
                            "sessionVo": [
                                {"beginTime": "14:00:00", "endTime": "15:00:00", "reserveStatus": {"reserveStatus": "Y", "code": 0}},
                                {"beginTime": "15:00:00", "endTime": "16:00:00", "reserveStatus": {"reserveStatus": "N", "code": 401000137}}
                            ]
                        }
                    }
                ]
            }
        });
        let slots = parse_venue_period_slots_json(&payload);
        assert_eq!(slots.len(), 2);
        assert!(slots[0].available);
        assert_eq!(slots[0].open_ranges, vec![("09:00".to_owned(), "10:00".to_owned()), ("10:00".to_owned(), "11:00".to_owned())]);
        assert!(slots[1].available);
        assert_eq!(slots[1].open_ranges, vec![("14:00".to_owned(), "15:00".to_owned())]);
    }
}
