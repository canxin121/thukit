//! Read-only bank payroll receipts (`银行代发`) and graduate income records
//! (`研究生收入`).
//!
//! Both are money documents a student reads as a statement: a department paid a
//! named project, and the row reports what was earned and what was actually
//! transferred.  They live on two different campus hosts behind two WebVPN
//! mappings, so each gets its own roaming selector and its own path constants,
//! while the amount handling, the bounded reads and the body-free failure
//! vocabulary are shared between them.
//!
//! Three service behaviours shape this module:
//!
//! * The payroll page is a **year form**, not a paginated list.  The first
//!   response carries the `<option>` set naming the years this account has
//!   receipts for; the receipts themselves come from a second request that
//!   names one or more of those years.  The year list is therefore the bound for
//!   everything that follows: no year is invented, and a caller cannot ask for
//!   a year the service never offered.
//! * That year request batches.  Several `year=…` fields may be posted at once
//!   and the service answers one document holding several month sections.  The
//!   reference partitions offered years into up to three contiguous groups of
//!   `ceil(year_count / 3)` years.  This module keeps that partition but
//!   dispatches the batches **sequentially** through the shared transport and
//!   request gate, so one read stays inside the gate's bounded dispatch.
//! * Neither domain is read positionally.  The payroll table's header row names
//!   each column and every column this module reports is located by its
//!   **header label**, so a table whose columns moved fails as an unexpected
//!   header instead of reporting one column's amount as another's.  The
//!   graduate-income rows are keyed by the service's own field names.
//!
//! This module reimplements the contract from public reference behavior.  It
//! does not copy source, fixtures, or assets.

use std::{
    collections::BTreeMap,
    fmt,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use reqwest::{
    StatusCode, Url,
    header::{CONTENT_TYPE, LOCATION},
};
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::campus_html::{self, PageClass, RawElement, ScanError};
use crate::money::{exact_cents, json_cents};
use crate::transport::{CampusHttpTransport, TransportError};

/// The payroll host's WebVPN roaming selector.
pub const BANK_WEBVPN_TARGET: &str = "2A5182CB3F36E80395FC2091001BDEA6";

/// The education-foundation payroll host's WebVPN roaming selector.  Its rows
/// have the same shape as the main payroll's, so one parser reads both.
pub const FOUNDATION_BANK_WEBVPN_TARGET: &str = "C1ADD6B60D050B64E0C7B8F195CE89EC";

/// The graduate-income host's WebVPN roaming selector.
pub const GRADUATE_INCOME_WEBVPN_TARGET: &str = "C0AE458CEACD0912982A09DDF0C136DA";

/// The payroll login/year-list endpoint behind the selector above.
/// Live verification shows `GET /yhdfcx/search.do` throws HTTP 500 NPE while
/// `GET /yhdfcx/login.do` returns the year selector form; `POST /yhdfcx/search.do`
/// queries the receipts.
pub const BANK_LOGIN_PATH: &str = "/yhdfcx/login.do";

/// The education-foundation payroll login/year-list endpoint.
pub const FOUNDATION_BANK_LOGIN_PATH: &str = "/yhdfcx_jjh/login.do";

/// The payroll receipt query endpoint behind the selector above.
pub const BANK_SEARCH_PATH: &str = "/yhdfcx/search.do";

/// The education-foundation payroll receipt query endpoint.
pub const FOUNDATION_BANK_SEARCH_PATH: &str = "/yhdfcx_jjh/search.do";

/// The graduate-income list endpoint.
pub const GRADUATE_INCOME_PATH: &str = "/b/yjsjzxt/v_yjszzjl_yjscwdfmx_cx/pageList";

/// The most income rows one graduate-income page is asked for.
pub const GRADUATE_INCOME_PAGE_SIZE: u32 = 1000;

/// The WebVPN mapping token for the payroll host.
pub(crate) const BANK_MAPPING_TOKEN: &str =
    "77726476706e69737468656265737421e9ff459a69247b59700f81b9991b26317dbd36ae";

/// The WebVPN mapping token for the graduate-income host.
pub(crate) const GRADUATE_INCOME_MAPPING_TOKEN: &str =
    "77726476706e69737468656265737421eaed4b9069377a517a1d88b89d1b37269c624d2b1c6925f37faea82b8d";

/// The longest HTML body this domain will parse.
const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
/// The longest JSON body this domain will parse.
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;

/// The reference partitions payroll years into at most three batches.
const MAX_YEAR_BATCHES: usize = 3;
/// The most years the service may offer before the form is treated as
/// unrecognizable rather than walked.
const MAX_YEARS: usize = 96;
/// The most month sections one payroll read will report.
const MAX_MONTHS: usize = 512;
/// The most receipt rows one payroll read will report.
const MAX_RECEIPTS: usize = 8192;
/// The most income rows one graduate-income page will report.
const MAX_INCOME_ROWS: usize = 4096;

const MAX_TEXT_CHARS: usize = 512;
const MAX_PATH_CHARS: usize = 512;

/// The suffix every payroll month heading ends with.
const MONTH_HEADING_SUFFIX: &str = "银行代发结果";

/// The service's own field name for one payroll batch.
const YEAR_FIELD: &str = "year";

/// The payroll table's header labels, in the order this module reports them.
///
/// These are the contract: each label must appear in the header row, and the
/// amount labels are the ones whose text is converted to exact cents.
const RECEIPT_COLUMNS: [(&str, &str); 11] = [
    ("department", "代发部门"),
    ("project", "代发项目"),
    ("usage", "代发用途"),
    ("description", "代发说明"),
    ("bank", "开户银行"),
    ("time", "计税时间"),
    ("total", "应发金额"),
    ("deduction", "扣税金额"),
    ("actual", "实发金额"),
    ("deposit", "存折金额"),
    ("cash", "现金金额"),
];

/// The amount columns, which are read as exact integer cents.
const AMOUNT_COLUMNS: [&str; 5] = ["total", "deduction", "actual", "deposit", "cash"];

static NEXT_BANK_ADAPTER_BINDING: AtomicU64 = AtomicU64::new(1);
static NEXT_GRADUATE_ADAPTER_BINDING: AtomicU64 = AtomicU64::new(1);

/// The payroll profiles only issue a GET and a fixed form POST, so no write
/// route can be smuggled into a read plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BankPaymentMethod {
    Get,
    PostForm,
}

/// The observed payroll operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BankPaymentOperation {
    ReadYears,
    ReadReceipts,
}

/// The observed graduate-income operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraduateIncomeOperation {
    ReadList,
}

/// Both domains require an already established INFO/WebVPN session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BankSessionPrerequisite {
    ExistingInfoWebVpnSession,
}

/// Which payroll ledger a read addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BankLedger {
    /// `银行代发`
    Main,
    /// `银行代发（基金会）`
    Foundation,
}

impl BankLedger {
    /// The roaming selector that proves this ledger's mapping.
    pub const fn webvpn_target(self) -> &'static str {
        match self {
            Self::Main => BANK_WEBVPN_TARGET,
            Self::Foundation => FOUNDATION_BANK_WEBVPN_TARGET,
        }
    }

    /// The login/year-selector page path that lists this ledger's years.
    pub const fn login_path(self) -> &'static str {
        match self {
            Self::Main => BANK_LOGIN_PATH,
            Self::Foundation => FOUNDATION_BANK_LOGIN_PATH,
        }
    }

    /// The receipt-query POST path for this ledger.
    pub const fn search_path(self) -> &'static str {
        match self {
            Self::Main => BANK_SEARCH_PATH,
            Self::Foundation => FOUNDATION_BANK_SEARCH_PATH,
        }
    }
}

/// A transport-neutral payroll request plan: path, query and form fields only,
/// never an absolute WebVPN mapping, Cookie, or account value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankPaymentRequestPlan {
    pub operation: BankPaymentOperation,
    pub method: BankPaymentMethod,
    pub path: &'static str,
    pub query: &'static str,
    /// The serialized form body for `PostForm` plans; empty for `Get` plans.
    pub form: String,
    pub webvpn_target: &'static str,
    pub session_prerequisite: BankSessionPrerequisite,
}

impl BankPaymentRequestPlan {
    /// Returns the serialized query without the leading `?`.
    pub fn query_string(&self) -> &str {
        self.query
    }

    /// Returns the serialized form body.
    pub fn form_body(&self) -> &str {
        &self.form
    }
}

/// Fixed payroll route profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BankPaymentProfile;

impl BankPaymentProfile {
    pub const fn standard() -> Self {
        Self
    }

    pub fn years_request(self, ledger: BankLedger) -> BankPaymentRequestPlan {
        BankPaymentRequestPlan {
            operation: BankPaymentOperation::ReadYears,
            method: BankPaymentMethod::Get,
            path: ledger.login_path(),
            query: "",
            form: String::new(),
            webvpn_target: ledger.webvpn_target(),
            session_prerequisite: BankSessionPrerequisite::ExistingInfoWebVpnSession,
        }
    }

    /// Builds the batch that asks for `years` in one request.
    ///
    /// The caller never supplies the serialized body: the years come from the
    /// service's own option set and are re-encoded here, so no caller-supplied
    /// text can reach a request body.
    pub fn receipts_request(self, ledger: BankLedger, years: &[String]) -> BankPaymentRequestPlan {
        BankPaymentRequestPlan {
            operation: BankPaymentOperation::ReadReceipts,
            method: BankPaymentMethod::PostForm,
            path: ledger.search_path(),
            query: "",
            form: encode_year_form(years),
            webvpn_target: ledger.webvpn_target(),
            session_prerequisite: BankSessionPrerequisite::ExistingInfoWebVpnSession,
        }
    }
}

/// A transport-neutral graduate-income request plan.  Its query is owned
/// because the date range is a caller argument, re-encoded from validated
/// digits rather than interpolated as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraduateIncomeRequestPlan {
    pub operation: GraduateIncomeOperation,
    pub method: BankPaymentMethod,
    pub path: &'static str,
    pub query: String,
    pub webvpn_target: &'static str,
    pub session_prerequisite: BankSessionPrerequisite,
}

impl GraduateIncomeRequestPlan {
    /// Returns the serialized query without the leading `?`.
    pub fn query_string(&self) -> &str {
        &self.query
    }
}

/// Fixed graduate-income route profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GraduateIncomeProfile;

impl GraduateIncomeProfile {
    pub const fn standard() -> Self {
        Self
    }

    pub const fn roaming_selector(self) -> &'static str {
        GRADUATE_INCOME_WEBVPN_TARGET
    }

    /// Builds the list request for a `YYYYMMDD` date range.
    ///
    /// Both bounds must be exactly eight ASCII digits.  A value that is not is
    /// refused here rather than being percent-encoded into the query, so the
    /// service never receives a caller's free text as a filter.
    pub fn list_request(
        self,
        begin: &str,
        end: &str,
    ) -> Result<GraduateIncomeRequestPlan, GraduateIncomeAdapterError> {
        if !is_date_bound(begin) || !is_date_bound(end) {
            return Err(GraduateIncomeAdapterError::InvalidDateRange);
        }
        let query = format!(
            "ffkssj={begin}&ffjssj={end}&_search=false&rows={GRADUATE_INCOME_PAGE_SIZE}&page=1&sidx=id&sord=asc"
        );
        Ok(GraduateIncomeRequestPlan {
            operation: GraduateIncomeOperation::ReadList,
            method: BankPaymentMethod::Get,
            path: GRADUATE_INCOME_PATH,
            query,
            webvpn_target: GRADUATE_INCOME_WEBVPN_TARGET,
            session_prerequisite: BankSessionPrerequisite::ExistingInfoWebVpnSession,
        })
    }
}

/// One parsed payroll row, before the adapter folds it into a month section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankReceiptRow {
    pub department: String,
    pub project: String,
    pub usage: String,
    pub description: String,
    pub bank: String,
    pub time: String,
    pub total_cents: Option<i64>,
    pub deduction_cents: Option<i64>,
    pub actual_cents: Option<i64>,
    pub deposit_cents: Option<i64>,
    pub cash_cents: Option<i64>,
}

/// One month's payroll receipts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankReceiptMonth {
    /// The month label exactly as the service rendered it, e.g. `2021年12月`.
    pub month: String,
    pub receipts: Vec<BankReceiptRow>,
}

/// Every month section one payroll read produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankPaymentLedger {
    pub months: Vec<BankReceiptMonth>,
}

impl BankPaymentLedger {
    /// The number of receipt rows across every month section.
    pub fn receipt_count(&self) -> usize {
        self.months.iter().map(|month| month.receipts.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.receipt_count() == 0
    }
}

/// One graduate-income record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraduateIncomeRecord {
    pub id: String,
    pub year: String,
    pub month: String,
    pub date: String,
    pub year_month: String,
    pub name: String,
    pub department: String,
    pub before_tax_cents: Option<i64>,
    pub after_tax_cents: Option<i64>,
    pub tax_cents: Option<i64>,
}

/// A validated graduate-income page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraduateIncomePage {
    pub records: Vec<GraduateIncomeRecord>,
    /// The total row count the service reported, when it reported one.
    pub total: Option<u64>,
}

impl GraduateIncomePage {
    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

/// Parser failures retain only stable names.  They never keep response bytes,
/// Cookie values, or server echoes.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BankPaymentParseError {
    #[error("payroll response body is empty")]
    EmptyBody,

    #[error("payroll response is an HTML login page")]
    LoginPage,

    #[error("payroll response is an expired or timed-out page")]
    ExpiredPage,

    #[error("the payroll year form carried no selectable years")]
    NoYears,

    #[error("the payroll year form was larger than this domain will walk")]
    TooManyYears,

    #[error("the payroll document carried no month section")]
    NoMonths,

    #[error("the payroll document carried {headings} month headings and {tables} receipt tables")]
    SectionCountMismatch { headings: usize, tables: usize },

    #[error("payroll receipt table {table} had no header row")]
    MissingHeader { table: usize },

    #[error("payroll receipt table {table} header did not carry the expected columns")]
    UnexpectedHeader { table: usize },

    #[error("payroll receipt table {table} row {row} is missing one of its columns")]
    UnrecognizedRow { table: usize, row: usize },

    #[error("payroll receipt table {table} row {row} reported an amount that is not exact")]
    InvalidAmount { table: usize, row: usize },

    #[error("payroll response exceeded the bounded element limit")]
    TooLarge,
}

impl BankPaymentParseError {
    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::LoginPage | Self::ExpiredPage)
    }
}

impl From<ScanError> for BankPaymentParseError {
    fn from(_: ScanError) -> Self {
        Self::TooLarge
    }
}

/// Parser failures for the graduate-income list.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GraduateIncomeParseError {
    #[error("graduate income response body is empty")]
    EmptyBody,

    #[error("graduate income response is an HTML login page")]
    LoginPage,

    #[error("graduate income response is an expired or timed-out page")]
    ExpiredPage,

    #[error("graduate income response is not a JSON document")]
    NotJson,

    #[error("graduate income response had no `object.rows` array")]
    MissingRows,

    #[error("graduate income row {row} is missing a required field")]
    MissingField { row: usize },

    #[error("graduate income row {row} reported an amount that is not exact")]
    InvalidAmount { row: usize },

    #[error("graduate income response exceeded the bounded row limit")]
    TooLarge,
}

impl GraduateIncomeParseError {
    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::LoginPage | Self::ExpiredPage)
    }
}

/// Adapter failures are body-free so an HTML login page cannot leak through a
/// debug or bridge DTO.
#[derive(Debug, Error)]
pub enum BankPaymentAdapterError {
    #[error("payroll base URL is invalid")]
    InvalidBaseUrl,

    #[error("payroll transport failed")]
    Transport(#[source] TransportError),

    #[error("payroll request returned HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("payroll response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("payroll response ended outside the configured mapping")]
    UnexpectedPath,

    #[error("payroll response is not the expected document type")]
    UnexpectedContentType,

    #[error("payroll INFO/WebVPN session has expired or is not established")]
    SessionExpired,

    #[error("payroll response is not the expected deployment")]
    UnexpectedDeployment,

    #[error("payroll response could not be parsed: {0}")]
    Parse(#[source] BankPaymentParseError),
}

impl BankPaymentAdapterError {
    pub(crate) fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::InvalidBaseUrl => "bank_config",
            Self::Transport(_) => "bank_network",
            Self::HttpStatus { .. } => "bank_http",
            Self::UnexpectedOrigin => "bank_origin",
            Self::UnexpectedPath => "bank_path",
            Self::UnexpectedContentType => "bank_content_type",
            Self::SessionExpired => "bank_auth_required",
            Self::UnexpectedDeployment => "bank_template",
            Self::Parse(BankPaymentParseError::EmptyBody) => "bank_body_empty",
            Self::Parse(BankPaymentParseError::LoginPage | BankPaymentParseError::ExpiredPage) => {
                "bank_auth_required"
            }
            Self::Parse(BankPaymentParseError::NoYears) => "bank_years_empty",
            Self::Parse(BankPaymentParseError::TooManyYears) => "bank_years_too_many",
            Self::Parse(BankPaymentParseError::NoMonths) => "bank_months_empty",
            Self::Parse(BankPaymentParseError::SectionCountMismatch { .. }) => {
                "bank_section_mismatch"
            }
            Self::Parse(BankPaymentParseError::MissingHeader { .. }) => "bank_header_missing",
            Self::Parse(BankPaymentParseError::UnexpectedHeader { .. }) => "bank_header_changed",
            Self::Parse(BankPaymentParseError::UnrecognizedRow { .. }) => "bank_row_shape",
            Self::Parse(BankPaymentParseError::InvalidAmount { .. }) => "bank_amount",
            Self::Parse(BankPaymentParseError::TooLarge) => "bank_size",
        }
    }

    pub fn is_session_expired(&self) -> bool {
        matches!(
            self,
            Self::SessionExpired
                | Self::Parse(BankPaymentParseError::LoginPage)
                | Self::Parse(BankPaymentParseError::ExpiredPage)
        )
    }
}

/// Adapter failures for the graduate-income list.
#[derive(Debug, Error)]
pub enum GraduateIncomeAdapterError {
    #[error("graduate income base URL is invalid")]
    InvalidBaseUrl,

    #[error("graduate income date range must be two YYYYMMDD bounds")]
    InvalidDateRange,

    #[error("graduate income transport failed")]
    Transport(#[source] TransportError),

    #[error("graduate income request returned HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("graduate income response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("graduate income response ended outside the configured mapping")]
    UnexpectedPath,

    #[error("graduate income response is not the expected document type")]
    UnexpectedContentType,

    #[error("graduate income INFO/WebVPN session has expired or is not established")]
    SessionExpired,

    #[error("graduate income response is not the expected deployment")]
    UnexpectedDeployment,

    #[error("graduate income response could not be parsed: {0}")]
    Parse(#[source] GraduateIncomeParseError),
}

impl GraduateIncomeAdapterError {
    pub(crate) fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::InvalidBaseUrl => "graduate_income_config",
            Self::InvalidDateRange => "graduate_income_range",
            Self::Transport(_) => "graduate_income_network",
            Self::HttpStatus { .. } => "graduate_income_http",
            Self::UnexpectedOrigin => "graduate_income_origin",
            Self::UnexpectedPath => "graduate_income_path",
            Self::UnexpectedContentType => "graduate_income_content_type",
            Self::SessionExpired => "graduate_income_auth_required",
            Self::UnexpectedDeployment => "graduate_income_template",
            Self::Parse(GraduateIncomeParseError::EmptyBody) => "graduate_income_body_empty",
            Self::Parse(
                GraduateIncomeParseError::LoginPage | GraduateIncomeParseError::ExpiredPage,
            ) => "graduate_income_auth_required",
            Self::Parse(GraduateIncomeParseError::NotJson) => "graduate_income_not_json",
            Self::Parse(GraduateIncomeParseError::MissingRows) => "graduate_income_rows_missing",
            Self::Parse(GraduateIncomeParseError::MissingField { .. }) => "graduate_income_row",
            Self::Parse(GraduateIncomeParseError::InvalidAmount { .. }) => "graduate_income_amount",
            Self::Parse(GraduateIncomeParseError::TooLarge) => "graduate_income_size",
        }
    }

    pub fn is_session_expired(&self) -> bool {
        matches!(
            self,
            Self::SessionExpired
                | Self::Parse(GraduateIncomeParseError::LoginPage)
                | Self::Parse(GraduateIncomeParseError::ExpiredPage)
        )
    }
}

/// Configuration for a read-only payroll adapter.
#[derive(Clone)]
pub struct BankPaymentAdapterConfig {
    base_url: Url,
    ledger: BankLedger,
    user_agent: String,
    timeout: Duration,
}

impl BankPaymentAdapterConfig {
    pub fn new(base_url: &str, ledger: BankLedger) -> Result<Self, BankPaymentAdapterError> {
        Self::with_user_agent_and_timeout(
            base_url,
            ledger,
            "THYou/bank-payment",
            Duration::from_secs(30),
        )
    }

    pub fn with_user_agent_and_timeout(
        base_url: &str,
        ledger: BankLedger,
        user_agent: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, BankPaymentAdapterError> {
        let base_url = Url::parse(base_url).map_err(|_| BankPaymentAdapterError::InvalidBaseUrl)?;
        let base_url = normalize_mapping_root(base_url)?;
        let user_agent = user_agent.into();
        if user_agent.trim().is_empty() || user_agent.chars().any(char::is_control) {
            return Err(BankPaymentAdapterError::InvalidBaseUrl);
        }
        Ok(Self {
            base_url,
            ledger,
            user_agent,
            timeout,
        })
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn ledger(&self) -> BankLedger {
        self.ledger
    }
}

impl fmt::Debug for BankPaymentAdapterConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BankPaymentAdapterConfig")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("ledger", &self.ledger)
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Proof that a payroll adapter parsed one response.  It is opaque: no Cookie,
/// URL, account value, or response body.
#[derive(Clone, PartialEq, Eq)]
pub struct BankPaymentBusinessProof {
    adapter_binding: u64,
    generation: u64,
    ledger: BankLedger,
    operation: BankPaymentOperation,
}

impl fmt::Debug for BankPaymentBusinessProof {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BankPaymentBusinessProof")
            .field("ledger", &self.ledger)
            .field("operation", &self.operation)
            .finish()
    }
}

/// Proof that a graduate-income adapter parsed one page.
#[derive(Clone, PartialEq, Eq)]
pub struct GraduateIncomeBusinessProof {
    adapter_binding: u64,
    generation: u64,
    operation: GraduateIncomeOperation,
}

impl fmt::Debug for GraduateIncomeBusinessProof {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GraduateIncomeBusinessProof")
            .field("operation", &self.operation)
            .finish()
    }
}

/// One ledger read together with its business proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankPaymentRead {
    pub value: BankPaymentLedger,
    pub proof: BankPaymentBusinessProof,
}

/// One graduate-income page together with its business proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraduateIncomeRead {
    pub value: GraduateIncomePage,
    pub proof: GraduateIncomeBusinessProof,
}

/// Read-only payroll client.
///
/// `try_with_transport` is the normal runtime entry point: the transport must
/// be the one that already carries the identity/INFO/WebVPN cookie jar.
pub struct BankPaymentAdapter {
    base_url: Url,
    transport: CampusHttpTransport,
    ledger: BankLedger,
    profile: BankPaymentProfile,
    binding: u64,
    generation: Mutex<u64>,
}

impl BankPaymentAdapter {
    pub fn new(config: BankPaymentAdapterConfig) -> Result<Self, BankPaymentAdapterError> {
        let transport = CampusHttpTransport::with_timeout(&config.user_agent, config.timeout)
            .map_err(BankPaymentAdapterError::Transport)?;
        Self::try_with_transport(config.base_url, config.ledger, transport)
    }

    pub fn try_with_transport(
        base_url: Url,
        ledger: BankLedger,
        transport: CampusHttpTransport,
    ) -> Result<Self, BankPaymentAdapterError> {
        let base_url = normalize_mapping_root(base_url)?;
        Ok(Self {
            base_url,
            transport,
            ledger,
            profile: BankPaymentProfile::standard(),
            binding: NEXT_BANK_ADAPTER_BINDING.fetch_add(1, Ordering::Relaxed),
            generation: Mutex::new(0),
        })
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub fn profile(&self) -> BankPaymentProfile {
        self.profile
    }

    pub fn ledger(&self) -> BankLedger {
        self.ledger
    }

    /// The current generation.  It advances once per accepted receipt read.
    pub fn generation(&self) -> u64 {
        self.generation
            .lock()
            .map(|value| *value)
            .unwrap_or_default()
    }

    /// Reads the years the service offers this account.
    ///
    /// The year list is the bound for everything that follows: a caller cannot
    /// name a year the service never offered.
    pub async fn read_years(&self) -> Result<Vec<String>, BankPaymentAdapterError> {
        let plan = self.profile.years_request(self.ledger);
        let body = self.execute(&plan).await?;
        parse_bank_years_html(&body).map_err(BankPaymentAdapter::map_parse_error)
    }

    /// Reads every receipt the account has, across every year the service
    /// offered, in bounded sequential batches.
    pub async fn read_ledger(&self) -> Result<BankPaymentLedger, BankPaymentAdapterError> {
        self.read_ledger_with_proof().await.map(|read| read.value)
    }

    pub async fn read_ledger_with_proof(&self) -> Result<BankPaymentRead, BankPaymentAdapterError> {
        let years_plan = self.profile.years_request(self.ledger);
        let initial_body = self.execute(&years_plan).await?;
        let years =
            parse_bank_years_html(&initial_body).map_err(BankPaymentAdapter::map_parse_error)?;
        let mut months: Vec<BankReceiptMonth> = Vec::new();
        if years.is_empty() {
            match parse_bank_receipts_html(&initial_body) {
                Ok(parsed) => months.extend(parsed.months),
                Err(BankPaymentParseError::NoMonths) => {}
                Err(error) => return Err(BankPaymentAdapter::map_parse_error(error)),
            }
        } else {
            let batch_size = years.len().div_ceil(MAX_YEAR_BATCHES).max(1);
            let mut batches = 0usize;
            for batch in years.chunks(batch_size) {
                batches += 1;
                if batches > MAX_YEAR_BATCHES {
                    return Err(BankPaymentAdapterError::Parse(
                        BankPaymentParseError::TooManyYears,
                    ));
                }
                let plan = self.profile.receipts_request(self.ledger, batch);
                let body = self.execute(&plan).await?;
                match parse_bank_receipts_html(&body) {
                    Ok(parsed) => months.extend(parsed.months),
                    Err(BankPaymentParseError::NoMonths) => {
                        // A year batch with no payroll entries is normal; continue
                        // walking remaining batches instead of aborting the whole read.
                    }
                    Err(error) => return Err(BankPaymentAdapter::map_parse_error(error)),
                }
            }
            if months.is_empty() {
                if let Ok(parsed) = parse_bank_receipts_html(&initial_body) {
                    months.extend(parsed.months);
                }
            }
        }
        if months.len() > MAX_MONTHS {
            return Err(BankPaymentAdapterError::Parse(
                BankPaymentParseError::TooLarge,
            ));
        }
        let generation = self
            .generation
            .lock()
            .map(|value| value.wrapping_add(1))
            .unwrap_or_default();
        if let Ok(mut current) = self.generation.lock() {
            *current = generation;
        }
        Ok(BankPaymentRead {
            value: BankPaymentLedger { months },
            proof: BankPaymentBusinessProof {
                adapter_binding: self.binding,
                generation,
                ledger: self.ledger,
                operation: BankPaymentOperation::ReadReceipts,
            },
        })
    }

    /// Checks that a business proof came from this adapter instance.
    pub fn business_proof_matches(&self, proof: &BankPaymentBusinessProof) -> bool {
        proof.adapter_binding == self.binding
    }

    async fn execute(
        &self,
        plan: &BankPaymentRequestPlan,
    ) -> Result<String, BankPaymentAdapterError> {
        let endpoint = self.endpoint(plan)?;
        let request = match plan.method {
            BankPaymentMethod::Get => self.transport.client().get(endpoint.clone()),
            BankPaymentMethod::PostForm => {
                if plan.form.is_empty() {
                    return Err(BankPaymentAdapterError::InvalidBaseUrl);
                }
                self.transport
                    .client()
                    .post(endpoint.clone())
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(plan.form.clone())
            }
        };
        let response =
            self.transport.send(request).await.map_err(|error| {
                BankPaymentAdapterError::Transport(TransportError::Request(error))
            })?;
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
            .map_err(|_| BankPaymentAdapterError::UnexpectedOrigin)?;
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
            return Err(BankPaymentAdapterError::SessionExpired);
        }
        if !same_origin(&self.base_url, &final_url)
            || location_target
                .as_ref()
                .is_some_and(|target| !same_origin(&self.base_url, target))
        {
            return Err(BankPaymentAdapterError::UnexpectedOrigin);
        }
        if location_target.as_ref().is_some_and(|target| {
            target.fragment().is_some()
                || target.query().is_some()
                || !path_within_base(&self.base_url, target)
        }) {
            return Err(BankPaymentAdapterError::UnexpectedPath);
        }
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| BankPaymentAdapterError::Transport(TransportError::Decode(error)))?;
        if body.len() > MAX_HTML_BYTES {
            return Err(BankPaymentAdapterError::UnexpectedDeployment);
        }
        // The service's own session-expiry banner arrives as a 200 body, so it
        // is classified here, before the scanner can turn it into a "no table"
        // failure.
        match campus_html::classify_page(&body) {
            PageClass::Login | PageClass::Expired => {
                return Err(BankPaymentAdapterError::SessionExpired);
            }
            PageClass::Unknown => {}
        }
        if status != StatusCode::OK {
            return Err(BankPaymentAdapterError::HttpStatus { status });
        }
        if final_url.path() != endpoint.path()
            || final_url.query() != endpoint.query()
            || final_url.fragment().is_some()
            || !path_within_base(&self.base_url, &final_url)
        {
            return Err(BankPaymentAdapterError::UnexpectedPath);
        }
        if !is_html_content_type(content_type.as_deref()) {
            return Err(BankPaymentAdapterError::UnexpectedContentType);
        }
        Ok(body)
    }

    fn endpoint(&self, plan: &BankPaymentRequestPlan) -> Result<Url, BankPaymentAdapterError> {
        if !valid_relative_path(plan.path) || plan.query.chars().any(char::is_control) {
            return Err(BankPaymentAdapterError::InvalidBaseUrl);
        }
        let mut endpoint = self.base_url.clone();
        let base_path = endpoint.path().trim_end_matches('/');
        endpoint.set_path(&format!("{base_path}{}", plan.path));
        if plan.query.is_empty() {
            endpoint.set_query(None);
        } else {
            endpoint.set_query(Some(plan.query));
        }
        endpoint.set_fragment(None);
        Ok(endpoint)
    }

    fn map_parse_error(error: BankPaymentParseError) -> BankPaymentAdapterError {
        match error {
            BankPaymentParseError::LoginPage | BankPaymentParseError::ExpiredPage => {
                BankPaymentAdapterError::SessionExpired
            }
            other => BankPaymentAdapterError::Parse(other),
        }
    }
}

impl fmt::Debug for BankPaymentAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BankPaymentAdapter")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("ledger", &self.ledger)
            .field("profile", &self.profile)
            .field("generation", &self.generation())
            .field("transport", &"[cookie-aware transport]")
            .finish()
    }
}

/// Read-only graduate-income client.
pub struct GraduateIncomeAdapter {
    base_url: Url,
    transport: CampusHttpTransport,
    profile: GraduateIncomeProfile,
    binding: u64,
    generation: Mutex<u64>,
}

impl GraduateIncomeAdapter {
    pub fn try_with_transport(
        base_url: Url,
        transport: CampusHttpTransport,
    ) -> Result<Self, GraduateIncomeAdapterError> {
        let base_url = normalize_mapping_root_generic(base_url)?;
        Ok(Self {
            base_url,
            transport,
            profile: GraduateIncomeProfile::standard(),
            binding: NEXT_GRADUATE_ADAPTER_BINDING.fetch_add(1, Ordering::Relaxed),
            generation: Mutex::new(0),
        })
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub fn profile(&self) -> GraduateIncomeProfile {
        self.profile
    }

    pub fn generation(&self) -> u64 {
        self.generation
            .lock()
            .map(|value| *value)
            .unwrap_or_default()
    }

    /// Reads one page of graduate-income records for a `YYYYMMDD` date range.
    pub async fn read_list(
        &self,
        begin: &str,
        end: &str,
    ) -> Result<GraduateIncomePage, GraduateIncomeAdapterError> {
        self.read_list_with_proof(begin, end)
            .await
            .map(|read| read.value)
    }

    pub async fn read_list_with_proof(
        &self,
        begin: &str,
        end: &str,
    ) -> Result<GraduateIncomeRead, GraduateIncomeAdapterError> {
        let plan = self.profile.list_request(begin, end)?;
        let body = self.execute(&plan).await?;
        let parsed =
            parse_graduate_income_json(&body).map_err(GraduateIncomeAdapter::map_parse_error)?;
        let generation = self
            .generation
            .lock()
            .map(|value| value.wrapping_add(1))
            .unwrap_or_default();
        if let Ok(mut current) = self.generation.lock() {
            *current = generation;
        }
        Ok(GraduateIncomeRead {
            value: parsed,
            proof: GraduateIncomeBusinessProof {
                adapter_binding: self.binding,
                generation,
                operation: GraduateIncomeOperation::ReadList,
            },
        })
    }

    pub fn business_proof_matches(&self, proof: &GraduateIncomeBusinessProof) -> bool {
        proof.adapter_binding == self.binding
    }

    async fn execute(
        &self,
        plan: &GraduateIncomeRequestPlan,
    ) -> Result<String, GraduateIncomeAdapterError> {
        if !valid_relative_path(plan.path) || plan.query.chars().any(char::is_control) {
            return Err(GraduateIncomeAdapterError::InvalidBaseUrl);
        }
        let mut endpoint = self.base_url.clone();
        let base_path = endpoint.path().trim_end_matches('/');
        endpoint.set_path(&format!("{base_path}{}", plan.path));
        if plan.query.is_empty() {
            endpoint.set_query(None);
        } else {
            endpoint.set_query(Some(&plan.query));
        }
        endpoint.set_fragment(None);
        let response = self
            .transport
            .send(self.transport.client().get(endpoint.clone()))
            .await
            .map_err(|error| {
                GraduateIncomeAdapterError::Transport(TransportError::Request(error))
            })?;
        let status = response.status();
        let final_url = response.url().clone();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_login_url(&final_url)
        {
            return Err(GraduateIncomeAdapterError::SessionExpired);
        }
        if !same_origin(&self.base_url, &final_url) {
            return Err(GraduateIncomeAdapterError::UnexpectedOrigin);
        }
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|error| {
                GraduateIncomeAdapterError::Transport(TransportError::Decode(error))
            })?;
        if body.len() > MAX_JSON_BYTES {
            return Err(GraduateIncomeAdapterError::UnexpectedDeployment);
        }
        match campus_html::classify_page(&body) {
            PageClass::Login | PageClass::Expired => {
                return Err(GraduateIncomeAdapterError::SessionExpired);
            }
            PageClass::Unknown => {}
        }
        if status != StatusCode::OK {
            return Err(GraduateIncomeAdapterError::HttpStatus { status });
        }
        if final_url.path() != endpoint.path()
            || final_url.query() != endpoint.query()
            || final_url.fragment().is_some()
            || !path_within_base(&self.base_url, &final_url)
        {
            return Err(GraduateIncomeAdapterError::UnexpectedPath);
        }
        if !is_json_content_type(content_type.as_deref()) {
            return Err(GraduateIncomeAdapterError::UnexpectedContentType);
        }
        Ok(body)
    }

    fn map_parse_error(error: GraduateIncomeParseError) -> GraduateIncomeAdapterError {
        match error {
            GraduateIncomeParseError::LoginPage | GraduateIncomeParseError::ExpiredPage => {
                GraduateIncomeAdapterError::SessionExpired
            }
            other => GraduateIncomeAdapterError::Parse(other),
        }
    }
}

impl fmt::Debug for GraduateIncomeAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GraduateIncomeAdapter")
            .field("scheme", &self.base_url.scheme())
            .field("host", &self.base_url.host_str())
            .field("has_opaque_path", &(!self.base_url.path().is_empty()))
            .field("profile", &self.profile)
            .field("generation", &self.generation())
            .field("transport", &"[cookie-aware transport]")
            .finish()
    }
}

/// Serializes the payroll batch body.
///
/// Every year is percent-encoded here and joined with `&`, so a caller cannot
/// reach the request body with text of its own: the only inputs are the years
/// the service itself offered.
fn encode_year_form(years: &[String]) -> String {
    years
        .iter()
        .map(|year| format!("{YEAR_FIELD}={}", percent_encode_query_value(year)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Percent-encodes one form value.
fn percent_encode_query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(*byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// True when `value` is exactly eight ASCII digits.
fn is_date_bound(value: &str) -> bool {
    value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Runs the session-level guards that must precede any structural parse.
fn guard_page(html: &str) -> Result<&str, BankPaymentParseError> {
    let trimmed = html.strip_prefix('\u{feff}').unwrap_or(html).trim();
    if trimmed.is_empty() {
        return Err(BankPaymentParseError::EmptyBody);
    }
    match campus_html::classify_page(trimmed) {
        PageClass::Login => return Err(BankPaymentParseError::LoginPage),
        PageClass::Expired => return Err(BankPaymentParseError::ExpiredPage),
        PageClass::Unknown => {}
    }
    Ok(trimmed)
}

/// Parses the years the payroll year form offers.
///
/// The values come from the service's own `<option>` set and are bounded in
/// both count and length. The pinned reference treats any page with no year
/// options as the valid empty-account result, whether or not an empty `<select>`
/// remains in the markup.
pub fn parse_bank_years_html(html: &str) -> Result<Vec<String>, BankPaymentParseError> {
    let trimmed = guard_page(html)?;
    let mut year_select_options = Vec::new();
    let mut saw_named_non_year_select = false;
    for select in campus_html::scan(trimmed, "select")? {
        let name = select.attr("name").unwrap_or_default().to_ascii_lowercase();
        let id = select.attr("id").unwrap_or_default().to_ascii_lowercase();
        if name.contains("year") || id.contains("year") || name == "nd" || name == "nf" {
            year_select_options.extend(campus_html::scan(select.inner(), "option")?);
        } else if !name.is_empty() || !id.is_empty() {
            saw_named_non_year_select = true;
        }
    }
    let options = if !year_select_options.is_empty() {
        year_select_options
    } else if saw_named_non_year_select {
        Vec::new()
    } else {
        campus_html::scan(trimmed, "option")?
    };
    let mut years = Vec::new();
    for option in options {
        let Some(value) = option.attr("value") else {
            continue;
        };
        let value = value.trim();
        if value.is_empty()
            || value.chars().any(char::is_control)
            || value.len() > 32
            || matches!(value, "全部" | "请选择" | "all" | "ALL" | "--" | "-")
        {
            continue;
        }
        if years.iter().any(|existing| existing == value) {
            continue;
        }
        years.push(value.to_owned());
        if years.len() > MAX_YEARS {
            return Err(BankPaymentParseError::TooManyYears);
        }
    }
    Ok(years)
}

/// Parses one payroll receipts document.
///
/// The document is a series of `年月银行代发结果` headings, each introducing one
/// receipt table.  Both sets are collected in document order and required to
/// pair up one-to-one: a heading whose table is missing, or a table no heading
/// introduces, is a changed deployment rather than something to guess at.
pub fn parse_bank_receipts_html(html: &str) -> Result<BankPaymentLedger, BankPaymentParseError> {
    let trimmed = guard_page(html)?;
    let mut headings = Vec::new();
    for tag in ["strong", "b", "h3", "h4", "caption"] {
        for elem in campus_html::scan(trimmed, tag)? {
            if let Some(month) = month_from_heading(&elem.text()) {
                headings.push(month);
            }
        }
        if !headings.is_empty() {
            break;
        }
    }
    let mut tables = Vec::new();
    collect_receipt_tables(trimmed, &mut tables, 0)?;
    if headings.is_empty() && tables.is_empty() {
        return Err(BankPaymentParseError::NoMonths);
    }
    if !headings.is_empty() && headings.len() != tables.len() {
        return Err(BankPaymentParseError::SectionCountMismatch {
            headings: headings.len(),
            tables: tables.len(),
        });
    }
    let section_count = tables.len();
    if section_count > MAX_MONTHS {
        return Err(BankPaymentParseError::TooLarge);
    }
    let mut months = Vec::with_capacity(section_count);
    for (index, table) in tables.iter().enumerate() {
        let positions = receipt_header_positions(table)
            .ok_or(BankPaymentParseError::MissingHeader { table: index })?;
        let mut receipts = parse_receipt_rows(table, index, &positions)?;
        // The Reference returns each month's rows in reverse page order.
        receipts.reverse();
        let month = headings
            .get(index)
            .cloned()
            .or_else(|| infer_month_from_receipts(&receipts))
            .unwrap_or_else(|| "银行代发".to_owned());
        months.push(BankReceiptMonth { month, receipts });
    }
    Ok(BankPaymentLedger { months })
}

/// Recursively collects innermost receipt `<table>` elements, skipping outer
/// legacy Struts layout wrapper tables that merely enclose a data table.
fn collect_receipt_tables(
    fragment: &str,
    out: &mut Vec<RawElement>,
    depth: usize,
) -> Result<(), BankPaymentParseError> {
    if depth > 16 {
        return Ok(());
    }
    for table in campus_html::scan(fragment, "table")? {
        let before = out.len();
        let inner = table.inner().to_owned();
        if inner.to_ascii_lowercase().contains("<table") {
            collect_receipt_tables(&inner, out, depth + 1)?;
        }
        if out.len() == before && receipt_header_positions(&table).is_some() {
            out.push(table);
        }
    }
    Ok(())
}

fn infer_month_from_receipts(receipts: &[BankReceiptRow]) -> Option<String> {
    for row in receipts {
        let t = row.time.trim();
        if t.len() >= 7 {
            let bytes = t.as_bytes();
            if bytes[0..4].iter().all(u8::is_ascii_digit)
                && (bytes[4] == b'-' || bytes[4] == b'/')
                && bytes[5..7].iter().all(u8::is_ascii_digit)
            {
                return Some(format!("{}年{}月", &t[0..4], &t[5..7]));
            }
        }
    }
    None
}

/// Extracts `yyyy年MM月` from a payroll heading, rejecting anything else.
///
/// Handles both standard (`2025年03月银行代发结果`) and foundation
/// (`2025年03月基金会银行代发结果`) headings.
fn month_from_heading(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let head = trimmed
        .strip_suffix(MONTH_HEADING_SUFFIX)
        .map(str::trim)
        .map(|h| h.strip_suffix("基金会").unwrap_or(h).trim())?;
    let month_part = head.strip_suffix('月')?;
    let (year, month) = month_part.rsplit_once('年')?;
    let year: String = year
        .trim()
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let month = month.trim();
    if year.is_empty()
        || year.len() > 4
        || month.is_empty()
        || month.len() > 2
        || !month.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some(format!("{year}年{month}月"))
}

/// Locates each reported column in a payroll table's header row.
///
/// Supports both `<th>` and `<td>` header cells and tolerates optional columns
/// (e.g., `存折金额`/`现金金额`) being omitted on newer or foundation ledgers,
/// while still requiring core payroll identity and amount columns so search
/// form or footer tables are never mistaken for receipt tables.
fn receipt_header_positions(table: &RawElement) -> Option<Vec<(&'static str, usize)>> {
    let header = table_rows(table).into_iter().next()?;
    let mut cells = campus_html::direct_children(header.inner(), "th").ok()?;
    if cells.is_empty() {
        cells = campus_html::direct_children(header.inner(), "td").ok()?;
    }
    if cells.len() < 3 {
        return None;
    }
    let labels: Vec<String> = cells
        .iter()
        .map(|cell| cell.text().split_whitespace().collect::<String>())
        .collect();
    let mut positions = Vec::with_capacity(RECEIPT_COLUMNS.len());
    for (field, label) in RECEIPT_COLUMNS {
        if let Some(position) = labels.iter().position(|value| value == label) {
            positions.push((field, position));
        }
    }
    let has_identity = positions
        .iter()
        .filter(|(field, _)| matches!(*field, "department" | "project" | "usage"))
        .count()
        >= 2;
    let has_amount = positions
        .iter()
        .any(|(field, _)| matches!(*field, "total" | "actual"));
    if !has_identity || !has_amount {
        return None;
    }
    Some(positions)
}

/// Returns a payroll table's row elements, preserving `<thead>` header rows
/// followed by `<tbody>` data rows, or falling back to direct `<tr>` children.
fn table_rows(table: &RawElement) -> Vec<RawElement> {
    let mut rows = Vec::new();
    if let Ok(heads) = campus_html::direct_children(table.inner(), "thead") {
        for head in heads {
            if let Ok(head_rows) = campus_html::direct_children(head.inner(), "tr") {
                rows.extend(head_rows);
            }
        }
    }
    if let Ok(bodies) = campus_html::direct_children(table.inner(), "tbody") {
        for body in bodies {
            if let Ok(body_rows) = campus_html::direct_children(body.inner(), "tr") {
                rows.extend(body_rows);
            }
        }
    }
    if !rows.is_empty() {
        return rows;
    }
    campus_html::direct_children(table.inner(), "tr").unwrap_or_default()
}

/// Reads one table's receipt rows using the located header positions.
///
/// The legacy table ends with a totals row that has no receipt columns.  A row
/// that cannot be attributed is therefore skipped when it is the table's last
/// row — the same one row the reference client drops — and is an error
/// anywhere else, so a shape change in the middle of the table still fails.
fn parse_receipt_rows(
    table: &RawElement,
    table_index: usize,
    positions: &[(&'static str, usize)],
) -> Result<Vec<BankReceiptRow>, BankPaymentParseError> {
    let rows = table_rows(table);
    let last = rows.len().saturating_sub(1);
    let mut receipts = Vec::new();
    let mut row_index = 0usize;
    for (position, row) in rows.iter().enumerate() {
        if position == 0 {
            // The header row; its labels were already validated.
            continue;
        }
        if receipts.len() >= MAX_RECEIPTS {
            return Err(BankPaymentParseError::TooLarge);
        }
        let cells = campus_html::direct_children(row.inner(), "td")?;
        let attribute = |column: usize| cells.get(column).map(|cell| bounded(&cell.text()));
        let mut receipt = BankReceiptRow {
            department: String::new(),
            project: String::new(),
            usage: String::new(),
            description: String::new(),
            bank: String::new(),
            time: String::new(),
            total_cents: None,
            deduction_cents: None,
            actual_cents: None,
            deposit_cents: None,
            cash_cents: None,
        };
        let mut complete = true;
        for (field, column) in positions {
            let Some(value) = attribute(*column) else {
                complete = false;
                break;
            };
            let slot = match *field {
                "department" => &mut receipt.department,
                "project" => &mut receipt.project,
                "usage" => &mut receipt.usage,
                "description" => &mut receipt.description,
                "bank" => &mut receipt.bank,
                "time" => &mut receipt.time,
                _ => continue,
            };
            *slot = value;
        }
        if !complete {
            if position == last {
                break;
            }
            return Err(BankPaymentParseError::UnrecognizedRow {
                table: table_index,
                row: row_index,
            });
        }
        for field in AMOUNT_COLUMNS {
            let Some((_, column)) = positions.iter().find(|(name, _)| *name == field) else {
                continue;
            };
            let raw = attribute(*column).unwrap_or_default();
            let amount = if raw.is_empty() {
                None
            } else {
                Some(crate::money::exact_cents(&raw).ok_or(
                    BankPaymentParseError::InvalidAmount {
                        table: table_index,
                        row: row_index,
                    },
                )?)
            };
            match field {
                "total" => receipt.total_cents = amount,
                "deduction" => receipt.deduction_cents = amount,
                "actual" => receipt.actual_cents = amount,
                "deposit" => receipt.deposit_cents = amount,
                "cash" => receipt.cash_cents = amount,
                _ => {}
            }
        }
        receipts.push(receipt);
        row_index += 1;
    }
    Ok(receipts)
}

/// Parses the graduate-income list.
///
/// The list is JSON under `object.rows`.  A missing `rows` key is a failure, not
/// an empty list: the service reports an empty page with `rows: []`, so a
/// response without the key is a changed deployment rather than "no income".
pub fn parse_graduate_income_json(
    body: &str,
) -> Result<GraduateIncomePage, GraduateIncomeParseError> {
    let trimmed = body.strip_prefix('\u{feff}').unwrap_or(body).trim();
    if trimmed.is_empty() {
        return Err(GraduateIncomeParseError::EmptyBody);
    }
    match campus_html::classify_page(trimmed) {
        PageClass::Login => return Err(GraduateIncomeParseError::LoginPage),
        PageClass::Expired => return Err(GraduateIncomeParseError::ExpiredPage),
        PageClass::Unknown => {}
    }
    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|_| GraduateIncomeParseError::NotJson)?;
    let object = value
        .get("object")
        .or_else(|| value.get("data"))
        .unwrap_or(&value);
    let rows = object
        .get("rows")
        .or_else(|| object.get("list"))
        .or_else(|| object.get("records"))
        .and_then(serde_json::Value::as_array)
        .ok_or(GraduateIncomeParseError::MissingRows)?;
    if rows.len() > MAX_INCOME_ROWS {
        return Err(GraduateIncomeParseError::TooLarge);
    }
    let mut records = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let Some(fields) = row.as_object() else {
            return Err(GraduateIncomeParseError::MissingField { row: index });
        };
        let id = {
            let primary = income_text(fields, "id");
            if primary.is_empty() {
                let fallback = income_text(fields, "ffrq");
                if fallback.is_empty() {
                    format!("row-{index}")
                } else {
                    format!("{fallback}-{index}")
                }
            } else {
                primary
            }
        };
        let name = ["dfytmc", "ffxm", "xmmc", "zlmc"]
            .iter()
            .map(|key| income_text(fields, key))
            .find(|v| !v.is_empty())
            .ok_or(GraduateIncomeParseError::MissingField { row: index })?;
        records.push(GraduateIncomeRecord {
            id,
            year: income_text(fields, "ffnf"),
            month: income_text(fields, "ffyf"),
            date: income_text(fields, "ffrq"),
            year_month: income_text(fields, "ffrqChs"),
            name,
            department: income_text(fields, "xmssbmmc"),
            before_tax_cents: income_cents(fields, "yfje", index)?,
            after_tax_cents: income_cents(fields, "sfje", index)?,
            tax_cents: income_cents(fields, "ksje", index)?,
        });
    }
    let total = object.get("total").and_then(|total| match total {
        serde_json::Value::Number(number) => number.as_u64(),
        serde_json::Value::String(text) => text.trim().parse::<u64>().ok(),
        _ => None,
    });
    Ok(GraduateIncomePage { records, total })
}

fn income_text(fields: &serde_json::Map<String, serde_json::Value>, key: &str) -> String {
    match fields.get(key) {
        Some(serde_json::Value::String(value)) => bounded(value),
        Some(serde_json::Value::Number(number)) => bounded(&number.to_string()),
        _ => String::new(),
    }
}

fn income_cents(
    fields: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    row: usize,
) -> Result<Option<i64>, GraduateIncomeParseError> {
    json_cents(fields, key).map_err(|_| GraduateIncomeParseError::InvalidAmount { row })
}

/// Keeps one field inside the bounded public shape.
fn bounded(value: &str) -> String {
    value.trim().chars().take(MAX_TEXT_CHARS).collect()
}

fn is_html_content_type(content_type: Option<&str>) -> bool {
    content_type.is_none_or(|value| {
        let mime = value.split(';').next().unwrap_or_default().trim();
        mime.eq_ignore_ascii_case("text/html") || mime.eq_ignore_ascii_case("application/xhtml+xml")
    })
}

fn is_json_content_type(content_type: Option<&str>) -> bool {
    content_type.is_none_or(|value| {
        let mime = value.split(';').next().unwrap_or_default().trim();
        mime.eq_ignore_ascii_case("application/json")
            || mime.eq_ignore_ascii_case("text/json")
            || mime.eq_ignore_ascii_case("text/plain")
            || mime.eq_ignore_ascii_case("text/html")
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

fn normalize_mapping_root(base_url: Url) -> Result<Url, BankPaymentAdapterError> {
    match normalize_mapping_root_generic(base_url) {
        Ok(url) => Ok(url),
        Err(GraduateIncomeAdapterError::InvalidBaseUrl) => {
            Err(BankPaymentAdapterError::InvalidBaseUrl)
        }
        Err(_) => Err(BankPaymentAdapterError::InvalidBaseUrl),
    }
}

fn normalize_mapping_root_generic(base_url: Url) -> Result<Url, GraduateIncomeAdapterError> {
    if !matches!(base_url.scheme(), "http" | "https")
        || base_url.host_str().is_none()
        || !base_url.username().is_empty()
        || base_url.password().is_some()
        || base_url.query().is_some()
        || base_url.fragment().is_some()
        || !safe_base_path(base_url.path())
    {
        return Err(GraduateIncomeAdapterError::InvalidBaseUrl);
    }
    let path = base_url.path().trim_end_matches('/');
    let path = opaque_mapping_root(path).unwrap_or_else(|| {
        if path.is_empty() {
            "/".to_owned()
        } else {
            format!("{path}/")
        }
    });
    let mut base_url = base_url;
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

fn resolve_location(response_url: &Url, location: &str) -> Result<Url, BankPaymentAdapterError> {
    if location.chars().any(char::is_control) || invalid_percent_encoding(location) {
        return Err(BankPaymentAdapterError::UnexpectedOrigin);
    }
    let target = Url::parse(location)
        .or_else(|_| response_url.join(location))
        .map_err(|_| BankPaymentAdapterError::UnexpectedOrigin)?;
    if !target.username().is_empty() || target.password().is_some() {
        return Err(BankPaymentAdapterError::UnexpectedOrigin);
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
        && path.len() <= MAX_PATH_CHARS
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


// ============================================================================
// Extended read-only campus finance, billing, aid, and insurance queries
// ============================================================================

/// Read-only tuition payment query endpoint (`交费信息查询`).
pub const TUITION_PAYMENT_INFO_URL: &str = "https://jxxxfw.cic.tsinghua.edu.cn/search.do2?id=218";

/// Read-only bound bank account query endpoint (`绑定银行账号查询`).
pub const BANK_ACCOUNT_INFO_URL: &str = "https://jxxxfw.cic.tsinghua.edu.cn/search.do2?id=244";

/// Read-only dormitory fee bill query endpoint (`住宿费账单查询`).
pub const DORM_FEE_INFO_URL: &str = "https://jxxxfw.cic.tsinghua.edu.cn/search.do2?id=246";

/// Read-only stipend / financial aid query endpoint (`助学金查询`).
pub const STIPEND_AID_QUERY_URL: &str = "http://zxjcx.tsinghua.edu.cn:8081/zxjcx/roam.jsp";

/// Read-only graduate income summary detail endpoint (`研究生收入明细汇总`).
pub const GRADUATE_INCOME_SUMMARY_URL: &str =
    "http://zzjl.graduate.tsinghua.edu.cn/f/yjsjzxt/v_yjszzjl_yjscwdfmx_dscx/beforeDscxXsxxDetailWx";

/// Read-only student medical insurance query endpoint (`学生医疗保险信息`).
pub const MEDICAL_INSURANCE_INFO_URL: &str = "http://zhjw.cic.tsinghua.edu.cn/ylbxcicmain.do";

/// Read-only comprehensive finance portal login/summary entry (`财务信息综合查询`).
pub const FINANCE_COMPREHENSIVE_SUMMARY_URL: &str =
    "http://cwcx.tsinghua.edu.cn/api/user/tsinghuaLogin";

/// Failure modes for extended read-only finance/billing queries.
#[derive(Debug, Error)]
pub enum FinanceQueryError {
    #[error("invalid finance endpoint URL")]
    InvalidUrl,
    #[error("finance session expired or redirected to login")]
    SessionExpired,
    #[error("finance endpoint returned unexpected HTTP status {status}")]
    HttpStatus { status: StatusCode },
    #[error("finance response body exceeded size limit")]
    BodyTooLarge,
    #[error("finance response body was empty")]
    EmptyBody,
    #[error("failed to parse finance JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to parse finance response: {0}")]
    Parse(String),
}

impl FinanceQueryError {
    /// Returns `true` when the failure indicates an unauthenticated or expired session.
    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::SessionExpired)
    }
}

/// One ordered key-value pair extracted from an HTML summary table, definition list,
/// or JSON overview object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValueEntry {
    pub key: String,
    pub value: String,
}

/// One multi-column HTML table preserved in header/row form across layout changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuredTable {
    pub caption: Option<String>,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl StructuredTable {
    /// Converts each row into an ordered `header -> cell` map without panicking
    /// when row lengths differ from the header length.
    pub fn row_maps(&self) -> Vec<BTreeMap<String, String>> {
        self.rows
            .iter()
            .map(|row| {
                let mut map = BTreeMap::new();
                for (index, cell) in row.iter().enumerate() {
                    let key = self
                        .headers
                        .get(index)
                        .map(|h| h.trim())
                        .filter(|h| !h.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("col_{}", index + 1));
                    map.insert(key, cell.clone());
                }
                map
            })
            .collect()
    }
}

/// One tuition payment bill or receipt row (`交费信息查询`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TuitionPaymentRecord {
    pub academic_year: Option<String>,
    pub item_name: Option<String>,
    pub payable_cents: Option<i64>,
    pub paid_cents: Option<i64>,
    pub unpaid_cents: Option<i64>,
    pub status: Option<String>,
    pub payment_date: Option<String>,
    pub fields: BTreeMap<String, String>,
}

/// Parsed response for `交费信息查询` (`jxxxfw.cic.tsinghua.edu.cn/search.do2?id=218`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TuitionPaymentInfo {
    pub title: Option<String>,
    pub summary_fields: Vec<KeyValueEntry>,
    pub records: Vec<TuitionPaymentRecord>,
    pub tables: Vec<StructuredTable>,
}

/// One bound bank account row (`绑定银行账号查询`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundBankAccountRecord {
    pub account_type: Option<String>,
    pub bank_name: Option<String>,
    /// Masked card/account number (never stores the raw unmasked number).
    pub masked_account_number: Option<String>,
    pub account_holder: Option<String>,
    pub status: Option<String>,
    /// Structured table columns with any sensitive card/account number masked.
    pub fields: BTreeMap<String, String>,
}

/// Parsed response for `绑定银行账号查询` (`jxxxfw.cic.tsinghua.edu.cn/search.do2?id=244`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankAccountInfo {
    pub title: Option<String>,
    pub summary_fields: Vec<KeyValueEntry>,
    pub accounts: Vec<BoundBankAccountRecord>,
    pub tables: Vec<StructuredTable>,
}

/// One dormitory fee billing row (`住宿费账单查询`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DormFeeRecord {
    pub academic_year: Option<String>,
    pub building_or_room: Option<String>,
    pub item_name: Option<String>,
    pub payable_cents: Option<i64>,
    pub paid_cents: Option<i64>,
    pub unpaid_cents: Option<i64>,
    pub status: Option<String>,
    pub payment_date: Option<String>,
    pub fields: BTreeMap<String, String>,
}

/// Parsed response for `住宿费账单查询` (`jxxxfw.cic.tsinghua.edu.cn/search.do2?id=246`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DormFeeInfo {
    pub title: Option<String>,
    pub summary_fields: Vec<KeyValueEntry>,
    pub records: Vec<DormFeeRecord>,
    pub tables: Vec<StructuredTable>,
}

/// One stipend / financial aid disbursement row (`助学金查询`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StipendAidRecord {
    pub academic_year: Option<String>,
    pub semester: Option<String>,
    pub project_name: Option<String>,
    pub category: Option<String>,
    pub amount_cents: Option<i64>,
    pub issue_date: Option<String>,
    pub status: Option<String>,
    pub fields: BTreeMap<String, String>,
}

/// Parsed response for `助学金查询` (`zxjcx.tsinghua.edu.cn:8081/zxjcx/roam.jsp`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StipendAidInfo {
    pub title: Option<String>,
    pub summary_fields: Vec<KeyValueEntry>,
    pub records: Vec<StipendAidRecord>,
    pub tables: Vec<StructuredTable>,
}

/// One line item in the graduate income summary (`研究生收入明细汇总`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduateIncomeSummaryItem {
    pub year_month: Option<String>,
    pub category: Option<String>,
    pub department: Option<String>,
    pub before_tax_cents: Option<i64>,
    pub tax_cents: Option<i64>,
    pub after_tax_cents: Option<i64>,
    pub fields: BTreeMap<String, String>,
}

/// Parsed response for `研究生收入明细汇总`
/// (`zzjl.graduate.tsinghua.edu.cn/f/yjsjzxt/v_yjszzjl_yjscwdfmx_dscx/beforeDscxXsxxDetailWx`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduateIncomeSummary {
    pub title: Option<String>,
    pub student_name: Option<String>,
    pub student_id: Option<String>,
    pub department: Option<String>,
    pub total_before_tax_cents: Option<i64>,
    pub total_tax_cents: Option<i64>,
    pub total_after_tax_cents: Option<i64>,
    pub summary_fields: Vec<KeyValueEntry>,
    pub items: Vec<GraduateIncomeSummaryItem>,
    pub tables: Vec<StructuredTable>,
}

/// One student medical insurance record (`学生医疗保险信息`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicalInsuranceRecord {
    pub insurance_year: Option<String>,
    pub plan_name: Option<String>,
    pub status: Option<String>,
    pub fee_cents: Option<i64>,
    pub effective_period: Option<String>,
    pub hospital_or_clinic: Option<String>,
    pub fields: BTreeMap<String, String>,
}

/// Parsed response for `学生医疗保险信息` (`zhjw.cic.tsinghua.edu.cn/ylbxcicmain.do`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicalInsuranceInfo {
    pub title: Option<String>,
    pub summary_fields: Vec<KeyValueEntry>,
    pub records: Vec<MedicalInsuranceRecord>,
    pub tables: Vec<StructuredTable>,
}

/// One portal navigation or entry link discovered on the comprehensive finance summary page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinancePortalLink {
    pub label: String,
    pub href: String,
}

/// Parsed response for `财务信息综合查询` (`cwcx.tsinghua.edu.cn/api/user/tsinghuaLogin`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinanceComprehensiveSummary {
    pub title: Option<String>,
    pub authenticated: bool,
    pub user_name: Option<String>,
    pub user_id: Option<String>,
    pub department: Option<String>,
    pub entry_url: Option<String>,
    pub status_code: Option<String>,
    pub message: Option<String>,
    pub summary_fields: Vec<KeyValueEntry>,
    pub links: Vec<FinancePortalLink>,
    pub tables: Vec<StructuredTable>,
}

impl FinanceComprehensiveSummary {
    /// Returns `true` when the parsed summary contains at least one non-empty
    /// identity attribute, key-value field, portal link, or structured table.
    pub fn has_meaningful_data(&self) -> bool {
        !self.summary_fields.is_empty()
            || !self.links.is_empty()
            || !self.tables.is_empty()
            || self.user_name.is_some()
            || self.user_id.is_some()
            || self.department.is_some()
    }
}

/// Masks a sensitive bank card or bank account number while keeping a short
/// prefix and suffix for recognition (e.g. `6222020200012345678` -> `6222***********5678`).
pub fn mask_bank_card_number(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let compact: Vec<char> = trimmed
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '-')
        .collect();
    let len = compact.len();
    if len == 0 {
        return String::new();
    }
    if len <= 2 {
        return "****".to_owned();
    }
    if len < 6 {
        let suffix: String = compact[len - 2..].iter().collect();
        return format!("{}{}", "*".repeat(len - 2), suffix);
    }
    let (head, tail) = if len >= 10 { (4, 4) } else { (2, 2) };
    let prefix: String = compact[..head].iter().collect();
    let suffix: String = compact[len - tail..].iter().collect();
    let mask_len = len.saturating_sub(head + tail).max(4);
    format!("{prefix}{}{suffix}", "*".repeat(mask_len))
}

// --- Read-only HTTP fetchers (strictly GET, reusing caller's CampusHttpTransport cookies) ---

/// Fetches `交费信息查询` from the canonical read-only endpoint.
pub async fn fetch_tuition_payment_info(
    transport: &CampusHttpTransport,
) -> Result<TuitionPaymentInfo, FinanceQueryError> {
    fetch_tuition_payment_info_from_url(transport, TUITION_PAYMENT_INFO_URL).await
}

/// Fetches `交费信息查询` from a custom or WebVPN-roamed read-only URL.
pub async fn fetch_tuition_payment_info_from_url(
    transport: &CampusHttpTransport,
    url: &str,
) -> Result<TuitionPaymentInfo, FinanceQueryError> {
    let fetched = fetch_finance_endpoint_body(transport, url, true).await?;
    parse_tuition_payment_info_html(&fetched.body)
}

/// Fetches `绑定银行账号查询` from the canonical read-only endpoint.
pub async fn fetch_bank_account_info(
    transport: &CampusHttpTransport,
) -> Result<BankAccountInfo, FinanceQueryError> {
    fetch_bank_account_info_from_url(transport, BANK_ACCOUNT_INFO_URL).await
}

/// Fetches `绑定银行账号查询` from a custom or WebVPN-roamed read-only URL.
pub async fn fetch_bank_account_info_from_url(
    transport: &CampusHttpTransport,
    url: &str,
) -> Result<BankAccountInfo, FinanceQueryError> {
    let fetched = fetch_finance_endpoint_body(transport, url, true).await?;
    parse_bank_account_info_html(&fetched.body)
}

/// Fetches `住宿费账单查询` from the canonical read-only endpoint.
pub async fn fetch_dorm_fee_info(
    transport: &CampusHttpTransport,
) -> Result<DormFeeInfo, FinanceQueryError> {
    fetch_dorm_fee_info_from_url(transport, DORM_FEE_INFO_URL).await
}

/// Fetches `住宿费账单查询` from a custom or WebVPN-roamed read-only URL.
pub async fn fetch_dorm_fee_info_from_url(
    transport: &CampusHttpTransport,
    url: &str,
) -> Result<DormFeeInfo, FinanceQueryError> {
    let fetched = fetch_finance_endpoint_body(transport, url, true).await?;
    parse_dorm_fee_info_html(&fetched.body)
}

/// Fetches `助学金查询` from the canonical read-only endpoint.
pub async fn fetch_stipend_aid_query(
    transport: &CampusHttpTransport,
) -> Result<StipendAidInfo, FinanceQueryError> {
    fetch_stipend_aid_query_from_url(transport, STIPEND_AID_QUERY_URL).await
}

/// Fetches `助学金查询` from a custom or WebVPN-roamed read-only URL.
pub async fn fetch_stipend_aid_query_from_url(
    transport: &CampusHttpTransport,
    url: &str,
) -> Result<StipendAidInfo, FinanceQueryError> {
    let fetched = fetch_finance_endpoint_body(transport, url, true).await?;
    parse_stipend_aid_html(&fetched.body)
}

/// Fetches `研究生收入明细汇总` from the canonical read-only endpoint.
pub async fn fetch_graduate_income_summary(
    transport: &CampusHttpTransport,
) -> Result<GraduateIncomeSummary, FinanceQueryError> {
    fetch_graduate_income_summary_from_url(transport, GRADUATE_INCOME_SUMMARY_URL).await
}

/// Fetches `研究生收入明细汇总` from a custom or WebVPN-roamed read-only URL.
pub async fn fetch_graduate_income_summary_from_url(
    transport: &CampusHttpTransport,
    url: &str,
) -> Result<GraduateIncomeSummary, FinanceQueryError> {
    let fetched = fetch_finance_endpoint_body(transport, url, false).await?;
    parse_graduate_income_summary_body(&fetched.body)
}

/// Fetches `学生医疗保险信息` from the canonical read-only endpoint.
pub async fn fetch_medical_insurance_info(
    transport: &CampusHttpTransport,
) -> Result<MedicalInsuranceInfo, FinanceQueryError> {
    fetch_medical_insurance_info_from_url(transport, MEDICAL_INSURANCE_INFO_URL).await
}

/// Fetches `学生医疗保险信息` from a custom or WebVPN-roamed read-only URL.
pub async fn fetch_medical_insurance_info_from_url(
    transport: &CampusHttpTransport,
    url: &str,
) -> Result<MedicalInsuranceInfo, FinanceQueryError> {
    let fetched = fetch_finance_endpoint_body(transport, url, true).await?;
    parse_medical_insurance_info_html(&fetched.body)
}

/// Fetches `财务信息综合查询` entry & overview from the canonical read-only endpoint.
pub async fn fetch_finance_comprehensive_summary(
    transport: &CampusHttpTransport,
) -> Result<FinanceComprehensiveSummary, FinanceQueryError> {
    fetch_finance_comprehensive_summary_from_url(transport, FINANCE_COMPREHENSIVE_SUMMARY_URL).await
}

/// Fetches `财务信息综合查询` entry & overview from a custom or WebVPN-roamed read-only URL.
pub async fn fetch_finance_comprehensive_summary_from_url(
    transport: &CampusHttpTransport,
    url: &str,
) -> Result<FinanceComprehensiveSummary, FinanceQueryError> {
    let fetched = fetch_finance_endpoint_body(transport, url, false).await?;
    parse_finance_comprehensive_summary_body(&fetched.body, Some(&fetched.final_url))
}

struct FetchedFinanceBody {
    body: String,
    final_url: String,
}

async fn fetch_finance_endpoint_body(
    transport: &CampusHttpTransport,
    url: &str,
    prefer_gbk_fallback: bool,
) -> Result<FetchedFinanceBody, FinanceQueryError> {
    if url.trim().is_empty() || url.chars().any(char::is_control) {
        return Err(FinanceQueryError::InvalidUrl);
    }
    let parsed_url = Url::parse(url).map_err(|_| FinanceQueryError::InvalidUrl)?;
    if !matches!(parsed_url.scheme(), "http" | "https")
        || parsed_url.host_str().is_none()
        || !parsed_url.username().is_empty()
        || parsed_url.password().is_some()
    {
        return Err(FinanceQueryError::InvalidUrl);
    }

    // Strictly HTTP GET only: never issue POST/PUT/DELETE or trigger payments.
    // Follow up to 8 non-login GET redirects (e.g., INFO roam -> one-time token SSO).
    let mut current_url = parsed_url;
    let mut hops = 0usize;
    let mut transient_retries = 0usize;
    let mut visited_urls = std::collections::HashSet::<String>::new();
    let (response, final_url, content_type) = loop {
        visited_urls.insert(current_url.as_str().to_owned());
        let request = transport.client().get(current_url.clone());
        let response = match transport.send(request).await {
            Ok(resp) => resp,
            Err(error) => {
                if transient_retries < 1 && is_transient_finance_transport_error(&error) {
                    transient_retries += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    continue;
                }
                return Err(FinanceQueryError::Transport(TransportError::Request(error)));
            }
        };

        let status = response.status();
        let resp_url = response.url().clone();
        let next_location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|loc| Url::parse(loc).or_else(|_| resp_url.join(loc)).ok());
        let location_looks_like_login = next_location
            .as_ref()
            .is_some_and(|target| looks_like_login_url(target));

        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_login_url(&resp_url)
            || location_looks_like_login
        {
            return Err(FinanceQueryError::SessionExpired);
        }

        if status.is_redirection() {
            if let Some(target) = next_location {
                if hops < 8
                    && matches!(target.scheme(), "http" | "https")
                    && !visited_urls.contains(target.as_str())
                {
                    hops += 1;
                    current_url = target;
                    continue;
                }
            }
            return Err(FinanceQueryError::HttpStatus { status });
        }

        if matches!(
            status,
            StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
        ) && transient_retries < 1
        {
            transient_retries += 1;
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            continue;
        }

        if !status.is_success() {
            return Err(FinanceQueryError::HttpStatus { status });
        }

        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        break (response, resp_url, content_type);
    };

    let fallback_charset = default_finance_charset(content_type.as_deref(), prefer_gbk_fallback);
    let body = response
        .text_with_charset(fallback_charset)
        .await
        .map_err(|error| FinanceQueryError::Transport(TransportError::Decode(error)))?;

    if body.len() > MAX_HTML_BYTES {
        return Err(FinanceQueryError::BodyTooLarge);
    }
    if body.trim().is_empty() {
        return Err(FinanceQueryError::EmptyBody);
    }

    let trimmed = body.trim_start();
    if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
        match campus_html::classify_page(&body) {
            PageClass::Login | PageClass::Expired => {
                return Err(FinanceQueryError::SessionExpired);
            }
            PageClass::Unknown => {}
        }
    }

    Ok(FetchedFinanceBody {
        body,
        final_url: final_url.to_string(),
    })
}

fn is_transient_finance_transport_error(err: &reqwest::Error) -> bool {
    !err.is_timeout() && (err.is_connect() || err.is_request())
}

fn default_finance_charset(content_type: Option<&str>, prefer_gbk_fallback: bool) -> &'static str {
    if let Some(ct) = content_type {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("utf-8") || lower.contains("utf8") || lower.contains("application/json") {
            return "utf-8";
        }
        if lower.contains("gbk") || lower.contains("gb2312") || lower.contains("gb18030") {
            return "gbk";
        }
    }
    if prefer_gbk_fallback {
        "gbk"
    } else {
        "utf-8"
    }
}

// --- Domain Parsers ---

/// Parses `交费信息查询` HTML (handles both key-value and multi-column row tables).
pub fn parse_tuition_payment_info_html(html: &str) -> Result<TuitionPaymentInfo, FinanceQueryError> {
    ensure_not_login_html(html)?;
    let extracted = extract_html_tables_and_kv(html);
    let mut records = Vec::new();
    for table in &extracted.tables {
        for map in table.row_maps() {
            if map.values().all(|v| v.trim().is_empty()) {
                continue;
            }
            records.push(TuitionPaymentRecord {
                academic_year: first_matching_field(&map, &["学年", "年度", "收费年度", "学期", "year"]),
                item_name: first_matching_field(
                    &map,
                    &["收费项目", "费用项目", "项目名称", "费用名称", "项目", "item"],
                ),
                payable_cents: first_matching_cents(
                    &map,
                    &["应交", "应收", "应缴", "账单金额", "标准金额", "payable"],
                ),
                paid_cents: first_matching_cents(
                    &map,
                    &["实交", "实收", "已交", "已缴", "实缴", "paid"],
                ),
                unpaid_cents: first_matching_cents(
                    &map,
                    &["欠费", "未交", "未缴", "欠缴", "余额", "unpaid"],
                ),
                status: first_matching_field(&map, &["交费状态", "缴费状态", "状态", "status"]),
                payment_date: first_matching_field(
                    &map,
                    &["交费日期", "缴费日期", "交费时间", "缴费时间", "日期", "时间", "date"],
                ),
                fields: map,
            });
        }
    }
    Ok(TuitionPaymentInfo {
        title: extracted.title,
        summary_fields: extracted.key_values,
        records,
        tables: extracted.tables,
    })
}

/// Parses `绑定银行账号查询` HTML and masks sensitive bank card/account numbers.
pub fn parse_bank_account_info_html(html: &str) -> Result<BankAccountInfo, FinanceQueryError> {
    ensure_not_login_html(html)?;
    let extracted = extract_html_tables_and_kv(html);

    let summary_fields: Vec<KeyValueEntry> = extracted
        .key_values
        .into_iter()
        .map(|entry| {
            let value = if is_sensitive_card_field(&entry.key) {
                mask_bank_card_number(&entry.value)
            } else {
                entry.value
            };
            KeyValueEntry {
                key: entry.key,
                value,
            }
        })
        .collect();

    let mut accounts = Vec::new();
    let mut masked_tables = Vec::with_capacity(extracted.tables.len());

    for table in extracted.tables {
        let sensitive_cols: Vec<bool> = table
            .headers
            .iter()
            .map(|h| is_sensitive_card_field(h))
            .collect();
        let masked_rows: Vec<Vec<String>> = table
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .enumerate()
                    .map(|(idx, cell)| {
                        if sensitive_cols.get(idx).copied().unwrap_or(false) {
                            mask_bank_card_number(cell)
                        } else {
                            cell.clone()
                        }
                    })
                    .collect()
            })
            .collect();

        let masked_table = StructuredTable {
            caption: table.caption,
            headers: table.headers,
            rows: masked_rows,
        };

        for map in masked_table.row_maps() {
            if map.values().all(|v| v.trim().is_empty()) {
                continue;
            }
            let masked_account_number = map
                .iter()
                .find(|(k, v)| is_sensitive_card_field(k) && !v.trim().is_empty())
                .map(|(_, v)| v.clone());
            accounts.push(BoundBankAccountRecord {
                account_type: first_matching_field(
                    &map,
                    &["账号类型", "卡类型", "银行卡类型", "用途", "类型", "type"],
                ),
                bank_name: first_matching_field(
                    &map,
                    &["开户银行", "开户行", "银行名称", "所属银行", "银行", "bank"],
                ),
                masked_account_number,
                account_holder: first_matching_field(
                    &map,
                    &["户名", "开户名", "持卡人", "姓名", "holder", "name"],
                ),
                status: first_matching_field(&map, &["绑定状态", "生效状态", "状态", "status"]),
                fields: map,
            });
        }

        masked_tables.push(masked_table);
    }

    // Fallback: if the page rendered a single bound bank account purely as a KV table,
    // synthesize one structured BoundBankAccountRecord from summary_fields.
    if accounts.is_empty() && !summary_fields.is_empty() {
        let kv_map = kv_to_map(&summary_fields);
        let masked_account_number = kv_map
            .iter()
            .find(|(k, v)| is_sensitive_card_field(k) && !v.trim().is_empty())
            .map(|(_, v)| v.clone());
        let bank_name = first_matching_field(
            &kv_map,
            &["开户银行", "开户行", "银行名称", "所属银行", "银行", "bank"],
        );
        if masked_account_number.is_some() || bank_name.is_some() {
            accounts.push(BoundBankAccountRecord {
                account_type: first_matching_field(
                    &kv_map,
                    &["账号类型", "卡类型", "银行卡类型", "用途", "类型", "type"],
                ),
                bank_name,
                masked_account_number,
                account_holder: first_matching_field(
                    &kv_map,
                    &["户名", "开户名", "持卡人", "姓名", "holder", "name"],
                ),
                status: first_matching_field(&kv_map, &["绑定状态", "生效状态", "状态", "status"]),
                fields: kv_map,
            });
        }
    }

    Ok(BankAccountInfo {
        title: extracted.title,
        summary_fields,
        accounts,
        tables: masked_tables,
    })
}

/// Parses `住宿费账单查询` HTML (handles both key-value and multi-column row tables).
pub fn parse_dorm_fee_info_html(html: &str) -> Result<DormFeeInfo, FinanceQueryError> {
    ensure_not_login_html(html)?;
    let extracted = extract_html_tables_and_kv(html);
    let mut records = Vec::new();
    for table in &extracted.tables {
        for map in table.row_maps() {
            if map.values().all(|v| v.trim().is_empty()) {
                continue;
            }
            records.push(DormFeeRecord {
                academic_year: first_matching_field(&map, &["学年", "年度", "学期", "计费周期", "year"]),
                building_or_room: first_matching_field(
                    &map,
                    &["楼宇", "宿舍", "房间", "楼号", "房号", "床位", "住址", "room", "building"],
                ),
                item_name: first_matching_field(
                    &map,
                    &["收费项目", "费用项目", "项目名称", "费用名称", "项目", "item"],
                ),
                payable_cents: first_matching_cents(
                    &map,
                    &["应交", "应收", "应缴", "账单金额", "住宿费", "payable"],
                ),
                paid_cents: first_matching_cents(
                    &map,
                    &["实交", "实收", "已交", "已缴", "实缴", "paid"],
                ),
                unpaid_cents: first_matching_cents(
                    &map,
                    &["欠费", "未交", "未缴", "欠缴", "余额", "unpaid"],
                ),
                status: first_matching_field(&map, &["缴费状态", "交费状态", "账单状态", "状态", "status"]),
                payment_date: first_matching_field(
                    &map,
                    &["缴费日期", "交费日期", "缴费时间", "日期", "时间", "date"],
                ),
                fields: map,
            });
        }
    }
    Ok(DormFeeInfo {
        title: extracted.title,
        summary_fields: extracted.key_values,
        records,
        tables: extracted.tables,
    })
}

/// Parses `助学金查询` HTML (`zxjcx.tsinghua.edu.cn:8081/zxjcx/roam.jsp`).
pub fn parse_stipend_aid_html(html: &str) -> Result<StipendAidInfo, FinanceQueryError> {
    ensure_not_login_html(html)?;
    let extracted = extract_html_tables_and_kv(html);
    let mut records = Vec::new();
    for table in &extracted.tables {
        for map in table.row_maps() {
            if map.values().all(|v| v.trim().is_empty()) {
                continue;
            }
            records.push(StipendAidRecord {
                academic_year: first_matching_field(&map, &["学年", "年度", "年份", "year"]),
                semester: first_matching_field(&map, &["学期", "月份", "发放月份", "semester"]),
                project_name: first_matching_field(
                    &map,
                    &["助学金名称", "资助项目", "项目名称", "奖项名称", "名称", "项目", "project"],
                ),
                category: first_matching_field(&map, &["类别", "等级", "类型", "资助类别", "category"]),
                amount_cents: first_matching_cents(
                    &map,
                    &["发放金额", "资助金额", "助学金额", "实发金额", "金额", "amount"],
                ),
                issue_date: first_matching_field(
                    &map,
                    &["发放日期", "发放时间", "到账时间", "日期", "时间", "date"],
                ),
                status: first_matching_field(&map, &["发放状态", "审核状态", "状态", "status"]),
                fields: map,
            });
        }
    }
    Ok(StipendAidInfo {
        title: extracted.title,
        summary_fields: extracted.key_values,
        records,
        tables: extracted.tables,
    })
}

/// Parses `研究生收入明细汇总` response body (supports both HTML and JSON payloads).
pub fn parse_graduate_income_summary_body(
    body: &str,
) -> Result<GraduateIncomeSummary, FinanceQueryError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(FinanceQueryError::EmptyBody);
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return parse_graduate_income_summary_json(trimmed);
    }

    ensure_not_login_html(body)?;
    let extracted = extract_html_tables_and_kv(body);
    let kv_map = kv_to_map(&extracted.key_values);

    let mut items = Vec::new();
    for table in &extracted.tables {
        for map in table.row_maps() {
            if map.values().all(|v| v.trim().is_empty()) {
                continue;
            }
            items.push(GraduateIncomeSummaryItem {
                year_month: first_matching_field(
                    &map,
                    &["发放年月", "年月", "发放时间", "发放日期", "月份", "时间", "date"],
                ),
                category: first_matching_field(
                    &map,
                    &["项目名称", "发放项目", "资助类别", "资助项目", "明细", "名称", "类别"],
                ),
                department: first_matching_field(&map, &["发放单位", "院系", "部门", "单位"]),
                before_tax_cents: first_matching_cents(&map, &["应发", "税前", "发放金额", "金额"]),
                tax_cents: first_matching_cents(&map, &["扣税", "代扣税", "税额", "税金"]),
                after_tax_cents: first_matching_cents(&map, &["实发", "税后", "到账金额"]),
                fields: map,
            });
        }
    }

    let total_before_tax_cents = first_matching_cents(
        &kv_map,
        &["应发合计", "应发总额", "税前合计", "应发金额", "收入合计"],
    )
    .or_else(|| sum_optional_cents(items.iter().filter_map(|i| i.before_tax_cents)));
    let total_tax_cents =
        first_matching_cents(&kv_map, &["扣税合计", "扣税总额", "税额合计", "扣税金额"])
            .or_else(|| sum_optional_cents(items.iter().filter_map(|i| i.tax_cents)));
    let total_after_tax_cents = first_matching_cents(
        &kv_map,
        &["实发合计", "实发总额", "税后合计", "实发金额", "合计"],
    )
    .or_else(|| sum_optional_cents(items.iter().filter_map(|i| i.after_tax_cents)));

    Ok(GraduateIncomeSummary {
        title: extracted.title,
        student_name: first_matching_field(&kv_map, &["姓名", "学生姓名", "name"]),
        student_id: first_matching_field(&kv_map, &["学号", "证件号", "student_id", "xh"]),
        department: first_matching_field(&kv_map, &["院系", "所在院系", "部门", "单位"]),
        total_before_tax_cents,
        total_tax_cents,
        total_after_tax_cents,
        summary_fields: extracted.key_values,
        items,
        tables: extracted.tables,
    })
}

fn parse_graduate_income_summary_json(
    json_text: &str,
) -> Result<GraduateIncomeSummary, FinanceQueryError> {
    let value: Value = serde_json::from_str(json_text)?;
    let root = value
        .get("data")
        .or_else(|| value.get("result"))
        .unwrap_or(&value);

    let mut summary_fields = Vec::new();
    let mut kv_map = BTreeMap::new();
    if let Some(obj) = root.as_object() {
        for (k, v) in obj {
            if let Some(scalar) = json_scalar_to_string(v) {
                summary_fields.push(KeyValueEntry {
                    key: k.clone(),
                    value: scalar.clone(),
                });
                kv_map.insert(k.clone(), scalar);
            }
        }
    }

    let list = root
        .as_array()
        .or_else(|| root.get("rows").and_then(Value::as_array))
        .or_else(|| root.get("list").and_then(Value::as_array))
        .or_else(|| root.get("items").and_then(Value::as_array))
        .or_else(|| root.get("records").and_then(Value::as_array))
        .or_else(|| value.get("rows").and_then(Value::as_array));

    let mut items = Vec::new();
    if let Some(rows) = list {
        for row in rows {
            let Some(obj) = row.as_object() else {
                continue;
            };
            let mut fields = BTreeMap::new();
            for (k, v) in obj {
                if let Some(scalar) = json_scalar_to_string(v) {
                    fields.insert(k.clone(), scalar);
                }
            }
            items.push(GraduateIncomeSummaryItem {
                year_month: first_matching_field(
                    &fields,
                    &["ffny", "ffsj", "year_month", "发放年月", "年月", "date"],
                ),
                category: first_matching_field(
                    &fields,
                    &["ffxm", "zzmc", "name", "category", "项目名称", "资助类别"],
                ),
                department: first_matching_field(
                    &fields,
                    &["ffdw", "dwmc", "department", "发放单位", "院系"],
                ),
                before_tax_cents: first_matching_cents(
                    &fields,
                    &["yfje", "before_tax", "应发", "税前"],
                ),
                tax_cents: first_matching_cents(&fields, &["ksje", "tax", "扣税", "税额"]),
                after_tax_cents: first_matching_cents(
                    &fields,
                    &["sfje", "after_tax", "实发", "税后"],
                ),
                fields,
            });
        }
    }

    let total_before_tax_cents = first_matching_cents(
        &kv_map,
        &["total_before_tax", "yfhj", "yfje", "应发合计", "应发总额"],
    )
    .or_else(|| sum_optional_cents(items.iter().filter_map(|i| i.before_tax_cents)));
    let total_tax_cents =
        first_matching_cents(&kv_map, &["total_tax", "kshj", "ksje", "扣税合计"])
            .or_else(|| sum_optional_cents(items.iter().filter_map(|i| i.tax_cents)));
    let total_after_tax_cents = first_matching_cents(
        &kv_map,
        &["total_after_tax", "sfhj", "sfje", "实发合计", "实发总额"],
    )
    .or_else(|| sum_optional_cents(items.iter().filter_map(|i| i.after_tax_cents)));

    Ok(GraduateIncomeSummary {
        title: first_matching_field(&kv_map, &["title", "标题"]),
        student_name: first_matching_field(&kv_map, &["xm", "name", "studentName", "姓名"]),
        student_id: first_matching_field(&kv_map, &["xh", "studentId", "userNo", "学号"]),
        department: first_matching_field(&kv_map, &["yxmc", "dwmc", "department", "院系"]),
        total_before_tax_cents,
        total_tax_cents,
        total_after_tax_cents,
        summary_fields,
        items,
        tables: Vec::new(),
    })
}

/// Parses `学生医疗保险信息` HTML (`zhjw.cic.tsinghua.edu.cn/ylbxcicmain.do`).
pub fn parse_medical_insurance_info_html(
    html: &str,
) -> Result<MedicalInsuranceInfo, FinanceQueryError> {
    ensure_not_login_html(html)?;
    let extracted = extract_html_tables_and_kv(html);
    let mut records = Vec::new();
    for table in &extracted.tables {
        for map in table.row_maps() {
            if map.values().all(|v| v.trim().is_empty()) {
                continue;
            }
            records.push(MedicalInsuranceRecord {
                insurance_year: first_matching_field(
                    &map,
                    &["参保年度", "保险年度", "学年", "年度", "year"],
                ),
                plan_name: first_matching_field(
                    &map,
                    &["险种", "医保类型", "保险名称", "参保类型", "方案", "plan"],
                ),
                status: first_matching_field(
                    &map,
                    &["参保状态", "缴费状态", "保单状态", "状态", "status"],
                ),
                fee_cents: first_matching_cents(
                    &map,
                    &["个人缴费", "保费", "缴费金额", "应缴", "金额", "fee"],
                ),
                effective_period: first_matching_field(
                    &map,
                    &["保障期限", "有效期限", "参保期限", "生效日期", "期限", "period"],
                ),
                hospital_or_clinic: first_matching_field(
                    &map,
                    &["定点医院", "医疗机构", "医院", "hospital"],
                ),
                fields: map,
            });
        }
    }
    Ok(MedicalInsuranceInfo {
        title: extracted.title,
        summary_fields: extracted.key_values,
        records,
        tables: extracted.tables,
    })
}

/// Parses `财务信息综合查询` (`cwcx.tsinghua.edu.cn/api/user/tsinghuaLogin`) JSON or HTML body.
pub fn parse_finance_comprehensive_summary_body(
    body: &str,
    final_url: Option<&str>,
) -> Result<FinanceComprehensiveSummary, FinanceQueryError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(FinanceQueryError::EmptyBody);
    }

    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let value: Value = serde_json::from_str(trimmed)?;
        let status_code = value
            .get("code")
            .or_else(|| value.get("status"))
            .or_else(|| value.get("errcode"))
            .and_then(json_scalar_to_string);
        let message = value
            .get("msg")
            .or_else(|| value.get("message"))
            .or_else(|| value.get("errmsg"))
            .and_then(json_scalar_to_string);
        let explicit_success = value.get("success").and_then(Value::as_bool);
        let authenticated = explicit_success.unwrap_or_else(|| {
            matches!(
                status_code.as_deref(),
                Some("0" | "200" | "ok" | "OK" | "success" | "true")
            ) || value.get("data").is_some_and(|d| !d.is_null())
        });

        let data = value.get("data").unwrap_or(&value);
        let mut summary_fields = Vec::new();
        let mut kv_map = BTreeMap::new();
        let mut links = Vec::new();

        collect_json_summary(data, &mut summary_fields, &mut kv_map, &mut links);

        let entry_url = first_matching_field(
            &kv_map,
            &["redirectUrl", "entryUrl", "homeUrl", "portalUrl", "url", "href"],
        )
        .or_else(|| final_url.map(str::to_owned));

        return Ok(FinanceComprehensiveSummary {
            title: first_matching_field(&kv_map, &["title", "systemName", "appName"])
                .or_else(|| Some("财务信息综合查询".to_owned())),
            authenticated,
            user_name: first_matching_field(
                &kv_map,
                &["userName", "realName", "xm", "name", "姓名"],
            ),
            user_id: first_matching_field(
                &kv_map,
                &["userNo", "studentId", "staffId", "xh", "zjh", "学号", "证件号"],
            ),
            department: first_matching_field(
                &kv_map,
                &["deptName", "department", "orgName", "dwmc", "院系", "部门"],
            ),
            entry_url,
            status_code,
            message,
            summary_fields,
            links,
            tables: Vec::new(),
        });
    }

    ensure_not_login_html(body)?;
    let extracted = extract_html_tables_and_kv(body);
    let kv_map = kv_to_map(&extracted.key_values);
    let links = extract_portal_links(body);

    Ok(FinanceComprehensiveSummary {
        title: extracted
            .title
            .or_else(|| Some("财务信息综合查询".to_owned())),
        authenticated: true,
        user_name: first_matching_field(&kv_map, &["姓名", "用户姓名", "用户名", "name"]),
        user_id: first_matching_field(&kv_map, &["学号", "工号", "证件号", "编号", "id"]),
        department: first_matching_field(&kv_map, &["院系", "部门", "单位", "department"]),
        entry_url: final_url.map(str::to_owned),
        status_code: None,
        message: None,
        summary_fields: extracted.key_values,
        links,
        tables: extracted.tables,
    })
}

// --- Generic HTML Table & Key-Value Extraction Helpers ---

struct ExtractedHtmlContent {
    title: Option<String>,
    key_values: Vec<KeyValueEntry>,
    tables: Vec<StructuredTable>,
}

fn selector_cached<'a>(cell: &'a OnceLock<Selector>, pattern: &str) -> &'a Selector {
    cell.get_or_init(|| Selector::parse(pattern).expect("static CSS selector must be valid"))
}

fn ensure_not_login_html(html: &str) -> Result<(), FinanceQueryError> {
    if html.trim().is_empty() {
        return Err(FinanceQueryError::EmptyBody);
    }
    match campus_html::classify_page(html) {
        PageClass::Login | PageClass::Expired => return Err(FinanceQueryError::SessionExpired),
        PageClass::Unknown => {}
    }
    if html.contains("统一身份认证")
        || html.contains("用户电子身份服务系统")
        || html.contains("oauth.tsinghua.edu.cn/lb-auth")
        || html.contains(r#"name="j_password""#)
        || html.contains("name='j_password'")
        || html.contains("请重新登录")
        || html.contains("登录已超时")
        || html.contains("会话已过期")
    {
        return Err(FinanceQueryError::SessionExpired);
    }
    Ok(())
}

fn extract_html_tables_and_kv(html: &str) -> ExtractedHtmlContent {
    static TITLE_SEL: OnceLock<Selector> = OnceLock::new();
    static HEADING_SEL: OnceLock<Selector> = OnceLock::new();
    static TABLE_SEL: OnceLock<Selector> = OnceLock::new();
    static CAPTION_SEL: OnceLock<Selector> = OnceLock::new();
    static THEAD_TR_SEL: OnceLock<Selector> = OnceLock::new();
    static TR_SEL: OnceLock<Selector> = OnceLock::new();
    static CELL_SEL: OnceLock<Selector> = OnceLock::new();
    static DL_SEL: OnceLock<Selector> = OnceLock::new();
    static DT_DD_SEL: OnceLock<Selector> = OnceLock::new();
    static CARD_SEL: OnceLock<Selector> = OnceLock::new();

    let document = Html::parse_document(html);

    let title = document
        .select(selector_cached(&TITLE_SEL, "title"))
        .chain(document.select(selector_cached(&HEADING_SEL, "h1, h2, h3")))
        .map(element_normalized_text)
        .find(|t| !t.is_empty());

    let table_sel = selector_cached(&TABLE_SEL, "table");
    let caption_sel = selector_cached(&CAPTION_SEL, "caption");
    let thead_tr_sel = selector_cached(&THEAD_TR_SEL, "thead tr");
    let tr_sel = selector_cached(&TR_SEL, "tr");
    let cell_sel = selector_cached(&CELL_SEL, "th, td");

    let mut key_values = Vec::new();
    let mut tables = Vec::new();

    for table in document.select(table_sel) {
        // Skip outer layout wrapper tables that contain nested <table> elements.
        if table.select(table_sel).next().is_some() {
            continue;
        }

        let caption = table
            .select(caption_sel)
            .next()
            .map(element_normalized_text)
            .filter(|s| !s.is_empty());

        let has_thead = table.select(thead_tr_sel).next().is_some();
        let mut parsed_rows: Vec<Vec<(bool, String)>> = Vec::new();
        for tr in table.select(tr_sel) {
            let cells: Vec<(bool, String)> = tr
                .select(cell_sel)
                .map(|cell| {
                    let is_th = cell.value().name().eq_ignore_ascii_case("th");
                    (is_th, element_normalized_text(cell))
                })
                .collect();
            if cells.iter().any(|(_, text)| !text.is_empty()) {
                parsed_rows.push(cells);
            }
        }

        if parsed_rows.is_empty() {
            continue;
        }

        if !has_thead && is_key_value_table(&parsed_rows) {
            for row in parsed_rows {
                let mut iter = row.into_iter();
                while let Some((_, raw_key)) = iter.next() {
                    let key = clean_label(&raw_key);
                    if let Some((_, value)) = iter.next() {
                        if !key.is_empty() {
                            key_values.push(KeyValueEntry { key, value });
                        }
                    }
                }
            }
            continue;
        }

        // Multi-column row table.
        let header_row_idx = if has_thead {
            Some(0)
        } else if let Some(idx) = parsed_rows.iter().position(|row| {
            row.len() >= 2 && row.iter().filter(|(is_th, _)| *is_th).count() * 2 >= row.len()
        }) {
            Some(idx)
        } else if parsed_rows.len() >= 2 && parsed_rows[0].len() >= 2 {
            Some(0)
        } else {
            None
        };

        if let Some(h_idx) = header_row_idx {
            let headers: Vec<String> = parsed_rows[h_idx]
                .iter()
                .map(|(_, text)| clean_label(text))
                .collect();
            let mut rows = Vec::new();
            for row in parsed_rows.iter().skip(h_idx + 1) {
                let texts: Vec<String> = row.iter().map(|(_, text)| text.clone()).collect();
                if texts.is_empty() || is_empty_state_row(&texts) {
                    continue;
                }
                if texts.len() == 1 && headers.len() >= 2 {
                    continue;
                }
                rows.push(texts);
            }
            if !headers.is_empty() {
                tables.push(StructuredTable {
                    caption,
                    headers,
                    rows,
                });
            }
        } else {
            // Single-row fallback: if it has key-value pairs separated by colon, capture them.
            for row in parsed_rows {
                for (_, text) in row {
                    if let Some((k, v)) = split_inline_kv(&text) {
                        key_values.push(KeyValueEntry { key: k, value: v });
                    }
                }
            }
        }
    }

    // Extract <dl><dt>...</dt><dd>...</dd></dl> pairs.
    for dl in document.select(selector_cached(&DL_SEL, "dl")) {
        let mut current_key: Option<String> = None;
        for child in dl.select(selector_cached(&DT_DD_SEL, "dt, dd")) {
            let tag = child.value().name();
            let text = element_normalized_text(child);
            if tag.eq_ignore_ascii_case("dt") {
                let key = clean_label(&text);
                current_key = if key.is_empty() { None } else { Some(key) };
            } else if tag.eq_ignore_ascii_case("dd") {
                if let Some(key) = current_key.take() {
                    key_values.push(KeyValueEntry { key, value: text });
                }
            }
        }
    }

    // Mobile / WeChat card fallback when no tables or <dl> key-values were extracted.
    if key_values.is_empty() && tables.is_empty() {
        for el in document.select(selector_cached(
            &CARD_SEL,
            ".weui-cell, .detail-item, .info-item, li, p",
        )) {
            let text = element_normalized_text(el);
            if let Some((k, v)) = split_inline_kv(&text) {
                key_values.push(KeyValueEntry { key: k, value: v });
            }
        }
    }

    ExtractedHtmlContent {
        title,
        key_values,
        tables,
    }
}

fn is_key_value_table(rows: &[Vec<(bool, String)>]) -> bool {
    if rows.is_empty() {
        return false;
    }

    // Pattern A: rows alternate `th, td` pairs (2, 4, or 6 columns).
    let alternating_th_td_rows = rows
        .iter()
        .filter(|row| {
            row.len() >= 2
                && row.len() % 2 == 0
                && row
                    .chunks_exact(2)
                    .all(|pair| pair[0].0 && !pair[1].0)
        })
        .count();
    if alternating_th_td_rows * 10 >= rows.len() * 7 && alternating_th_td_rows > 0 {
        return true;
    }

    // Pattern B: 2-column table with no `th` header row where column 0 looks like field labels.
    let all_two_col = rows.iter().all(|row| row.len() == 2);
    let first_row_is_header = rows[0].iter().all(|(is_th, _)| *is_th);
    if all_two_col && !first_row_is_header {
        let colon_label_rows = rows
            .iter()
            .filter(|row| row[0].1.ends_with(':') || row[0].1.ends_with('：'))
            .count();
        if colon_label_rows > 0 && colon_label_rows * 2 >= rows.len() {
            return true;
        }
    }

    false
}

fn is_empty_state_row(cells: &[String]) -> bool {
    let joined = cells.join(" ");
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        return true;
    }
    matches!(
        trimmed,
        "暂无数据" | "暂无记录" | "无数据" | "无记录" | "没有记录" | "查无数据" | "没有找到相关记录"
    )
}

fn element_normalized_text(element: ElementRef<'_>) -> String {
    let raw: String = element.text().collect();
    normalize_cell_text(&raw)
}

fn normalize_cell_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_was_space = false;
    for ch in raw.chars() {
        if ch.is_whitespace() || ch == '\u{00a0}' || ch == '\u{3000}' {
            if !out.is_empty() && !last_was_space {
                out.push(' ');
                last_was_space = true;
            }
        } else {
            out.push(ch);
            last_was_space = false;
        }
    }
    out.trim().to_owned()
}

fn clean_label(raw: &str) -> String {
    raw.trim()
        .trim_end_matches([':', '：'])
        .trim()
        .to_owned()
}

fn split_inline_kv(text: &str) -> Option<(String, String)> {
    let (k, v) = text.split_once('：').or_else(|| text.split_once(':'))?;
    let key = clean_label(k);
    let value = v.trim().to_owned();
    if key.is_empty() || key.chars().count() > 24 || value.is_empty() {
        return None;
    }
    Some((key, value))
}

fn kv_to_map(entries: &[KeyValueEntry]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for entry in entries {
        map.entry(entry.key.clone())
            .or_insert_with(|| entry.value.clone());
    }
    map
}

fn first_matching_field(map: &BTreeMap<String, String>, needles: &[&str]) -> Option<String> {
    for needle in needles {
        let needle_lower = needle.to_ascii_lowercase();
        for (k, v) in map {
            if v.trim().is_empty() {
                continue;
            }
            let k_lower = k.to_ascii_lowercase();
            if k_lower == needle_lower || k_lower.contains(&needle_lower) {
                return Some(v.trim().to_owned());
            }
        }
    }
    None
}

fn first_matching_cents(map: &BTreeMap<String, String>, needles: &[&str]) -> Option<i64> {
    for needle in needles {
        let needle_lower = needle.to_ascii_lowercase();
        for (k, v) in map {
            let k_lower = k.to_ascii_lowercase();
            if k_lower == needle_lower || k_lower.contains(&needle_lower) {
                if let Some(cents) = parse_optional_amount_cents(v) {
                    return Some(cents);
                }
            }
        }
    }
    None
}

fn parse_optional_amount_cents(raw: &str) -> Option<i64> {
    let cleaned = raw
        .trim()
        .replace(['¥', '￥', ',', ' '], "")
        .replace("RMB", "")
        .replace("CNY", "")
        .replace('元', "");
    if cleaned.is_empty() {
        return None;
    }
    exact_cents(&cleaned)
}

fn sum_optional_cents<I: Iterator<Item = i64>>(iter: I) -> Option<i64> {
    let mut sum = 0i64;
    let mut count = 0usize;
    for v in iter {
        sum = sum.checked_add(v)?;
        count += 1;
    }
    if count == 0 { None } else { Some(sum) }
}

fn is_sensitive_card_field(label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    let excluded = ["类型", "状态", "名称", "银行", "户名", "开户行", "type", "status", "name", "bank"];
    if excluded.iter().any(|word| lower.contains(word))
        && !lower.contains("账号")
        && !lower.contains("卡号")
        && !lower.contains("account_no")
        && !lower.contains("card_no")
    {
        return false;
    }
    // Explicitly exclude "账号类型" / "银行卡类型" / "账号状态"
    if (lower.contains("类型") || lower.contains("状态") || lower.contains("用途"))
        && (lower.contains("账号") || lower.contains("卡"))
    {
        return false;
    }
    lower.contains("卡号")
        || lower.contains("账号")
        || lower.contains("银行卡")
        || lower.contains("cardno")
        || lower.contains("card_no")
        || lower.contains("accountno")
        || lower.contains("account_no")
}

fn is_sensitive_json_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("cookie")
        || lower.contains("ticket")
}

fn json_scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn collect_json_summary(
    value: &Value,
    summary_fields: &mut Vec<KeyValueEntry>,
    kv_map: &mut BTreeMap<String, String>,
    links: &mut Vec<FinancePortalLink>,
) {
    match value {
        Value::Object(obj) => {
            // Check if this object represents a portal menu/link entry.
            let label = obj
                .get("name")
                .or_else(|| obj.get("title"))
                .or_else(|| obj.get("menuName"))
                .or_else(|| obj.get("label"))
                .and_then(Value::as_str);
            let href = obj
                .get("url")
                .or_else(|| obj.get("href"))
                .or_else(|| obj.get("path"))
                .and_then(Value::as_str);
            if let (Some(l), Some(h)) = (label, href) {
                if !l.trim().is_empty() && !h.trim().is_empty() {
                    links.push(FinancePortalLink {
                        label: l.trim().to_owned(),
                        href: h.trim().to_owned(),
                    });
                }
            }

            for (k, v) in obj {
                if is_sensitive_json_key(k) {
                    continue;
                }
                if let Some(scalar) = json_scalar_to_string(v) {
                    let display_val = if is_sensitive_card_field(k) {
                        mask_bank_card_number(&scalar)
                    } else {
                        scalar
                    };
                    summary_fields.push(KeyValueEntry {
                        key: k.clone(),
                        value: display_val.clone(),
                    });
                    kv_map.entry(k.clone()).or_insert(display_val);
                } else if v.is_object() || v.is_array() {
                    collect_json_summary(v, summary_fields, kv_map, links);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_json_summary(item, summary_fields, kv_map, links);
            }
        }
        _ => {}
    }
}

fn extract_portal_links(html: &str) -> Vec<FinancePortalLink> {
    static LINK_SEL: OnceLock<Selector> = OnceLock::new();
    let document = Html::parse_document(html);
    let mut links = Vec::new();
    for a in document.select(selector_cached(&LINK_SEL, "a[href]")) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let href = href.trim();
        if href.is_empty() || href.starts_with('#') || href.to_ascii_lowercase().starts_with("javascript:") {
            continue;
        }
        let label = element_normalized_text(a);
        if !label.is_empty() {
            links.push(FinancePortalLink {
                label,
                href: href.to_owned(),
            });
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn masks_bank_card_numbers_safely() {
        assert_eq!(
            mask_bank_card_number("6222020200012345678"),
            "6222***********5678"
        );
        assert_eq!(
            mask_bank_card_number("6222 0202 0001 5678"),
            "6222********5678"
        );
        assert_eq!(mask_bank_card_number("12345678"), "12****78");
        assert_eq!(mask_bank_card_number("12345"), "***45");
        assert_eq!(mask_bank_card_number("12"), "****");
        assert_eq!(mask_bank_card_number("   "), "");
    }

    #[test]
    fn parses_tuition_payment_info_both_kv_and_table() {
        let html = r#"
            <html><head><title>交费信息查询</title></head><body>
            <table>
              <tr><th>学号</th><td>2024010001</td><th>姓名</th><td>张三</td></tr>
            </table>
            <table>
              <thead>
                <tr><th>学年</th><th>收费项目</th><th>应交金额</th><th>实交金额</th><th>欠费金额</th><th>交费状态</th><th>交费日期</th></tr>
              </thead>
              <tbody>
                <tr><td>2024-2025</td><td>学费</td><td>5,000.00元</td><td>5,000.00元</td><td>0.00</td><td>已交清</td><td>2024-09-01</td></tr>
                <tr><td>2025-2026</td><td>学费</td><td>5000.00</td><td>0.00</td><td>5000.00</td><td>未交费</td><td></td></tr>
              </tbody>
            </table>
            </body></html>
        "#;
        let info = parse_tuition_payment_info_html(html).expect("tuition HTML should parse");
        assert_eq!(info.title.as_deref(), Some("交费信息查询"));
        assert_eq!(info.summary_fields.len(), 2);
        assert_eq!(info.records.len(), 2);
        assert_eq!(info.records[0].academic_year.as_deref(), Some("2024-2025"));
        assert_eq!(info.records[0].item_name.as_deref(), Some("学费"));
        assert_eq!(info.records[0].payable_cents, Some(500_000));
        assert_eq!(info.records[0].paid_cents, Some(500_000));
        assert_eq!(info.records[0].unpaid_cents, Some(0));
        assert_eq!(info.records[1].unpaid_cents, Some(500_000));
    }

    #[test]
    fn parses_bank_account_info_and_masks_card_numbers() {
        let html = r#"
            <html><head><title>绑定银行账号查询</title></head><body>
            <table>
              <tr><th>姓名</th><td>李四</td><th>银行账号</th><td>6222020200012345678</td></tr>
            </table>
            <table>
              <tr><th>账号类型</th><th>开户银行</th><th>银行卡号</th><th>状态</th></tr>
              <tr><td>交费卡</td><td>中国工商银行</td><td>6222020200012345678</td><td>生效</td></tr>
              <tr><td>补助卡</td><td>中国银行</td><td>6217850000123456</td><td>生效</td></tr>
            </table>
            </body></html>
        "#;
        let info = parse_bank_account_info_html(html).expect("bank account HTML should parse");
        assert_eq!(info.accounts.len(), 2);
        assert_eq!(info.accounts[0].account_type.as_deref(), Some("交费卡"));
        assert_eq!(info.accounts[0].bank_name.as_deref(), Some("中国工商银行"));
        assert_eq!(
            info.accounts[0].masked_account_number.as_deref(),
            Some("6222***********5678")
        );
        assert_eq!(
            info.accounts[0].fields.get("银行卡号").map(String::as_str),
            Some("6222***********5678")
        );
        // Ensure raw card number never leaks into summary_fields or tables
        let serialized = serde_json::to_string(&info).expect("serialize");
        assert!(!serialized.contains("6222020200012345678"));
        assert!(!serialized.contains("6217850000123456"));
    }

    #[test]
    fn parses_bank_account_info_kv_only_layout() {
        let html = r#"
            <html><body>
            <table>
              <tr><td>开户银行：</td><td>中国建设银行</td></tr>
              <tr><td>银行账号：</td><td>6217000010023456789</td></tr>
              <tr><td>账号类型：</td><td>代发卡</td></tr>
            </table>
            </body></html>
        "#;
        let info = parse_bank_account_info_html(html).expect("kv-only bank HTML should parse");
        assert_eq!(info.accounts.len(), 1);
        assert_eq!(info.accounts[0].bank_name.as_deref(), Some("中国建设银行"));
        assert_eq!(
            info.accounts[0].masked_account_number.as_deref(),
            Some("6217***********6789")
        );
    }

    #[test]
    fn parses_dorm_fee_info_with_nested_layout_table() {
        let html = r#"
            <html><head><title>住宿费账单查询</title></head><body>
            <table class="outer-wrapper"><tr><td>
              <table>
                <tr><th>学年</th><th>宿舍楼宇</th><th>应交金额</th><th>已交金额</th><th>欠费金额</th><th>缴费状态</th></tr>
                <tr><td>2025-2026</td><td>紫荆2号楼 301</td><td>750.00</td><td>750.00</td><td>0.00</td><td>已缴费</td></tr>
              </table>
            </td></tr></table>
            </body></html>
        "#;
        let info = parse_dorm_fee_info_html(html).expect("dorm fee HTML should parse");
        assert_eq!(info.records.len(), 1);
        assert_eq!(
            info.records[0].building_or_room.as_deref(),
            Some("紫荆2号楼 301")
        );
        assert_eq!(info.records[0].payable_cents, Some(75_000));
        assert_eq!(info.records[0].paid_cents, Some(75_000));
        assert_eq!(info.records[0].status.as_deref(), Some("已缴费"));
    }

    #[test]
    fn parses_stipend_aid_html_and_skips_empty_placeholder_row() {
        let html = r#"
            <html><head><title>助学金查询</title></head><body>
            <table>
              <tr><th>学年</th><th>学期</th><th>助学金名称</th><th>发放金额</th><th>发放日期</th><th>发放状态</th></tr>
              <tr><td>2025-2026</td><td>秋季</td><td>国家助学金</td><td>1500.00</td><td>2025-10-15</td><td>已发放</td></tr>
            </table>
            <table>
              <tr><th>学年</th><th>项目名称</th><th>金额</th></tr>
              <tr><td colspan="3">暂无数据</td></tr>
            </table>
            </body></html>
        "#;
        let info = parse_stipend_aid_html(html).expect("stipend HTML should parse");
        assert_eq!(info.records.len(), 1);
        assert_eq!(info.records[0].project_name.as_deref(), Some("国家助学金"));
        assert_eq!(info.records[0].amount_cents, Some(150_000));
        assert_eq!(info.records[0].issue_date.as_deref(), Some("2025-10-15"));
    }

    #[test]
    fn parses_graduate_income_summary_html_and_json() {
        let html = r#"
            <html><head><title>研究生收入明细汇总</title></head><body>
            <dl>
              <dt>姓名</dt><dd>王五</dd>
              <dt>学号</dt><dd>2024310001</dd>
              <dt>所在院系</dt><dd>计算机系</dd>
            </dl>
            <table>
              <tr><th>发放年月</th><th>项目名称</th><th>发放单位</th><th>应发金额</th><th>扣税金额</th><th>实发金额</th></tr>
              <tr><td>2025-11</td><td>助研津贴</td><td>计算机系</td><td>3000.00</td><td>0.00</td><td>3000.00</td></tr>
              <tr><td>2025-12</td><td>学业奖学金</td><td>研工部</td><td>2000.00</td><td>100.00</td><td>1900.00</td></tr>
            </table>
            </body></html>
        "#;
        let summary =
            parse_graduate_income_summary_body(html).expect("graduate summary HTML should parse");
        assert_eq!(summary.student_name.as_deref(), Some("王五"));
        assert_eq!(summary.student_id.as_deref(), Some("2024310001"));
        assert_eq!(summary.items.len(), 2);
        assert_eq!(summary.total_before_tax_cents, Some(500_000));
        assert_eq!(summary.total_tax_cents, Some(10_000));
        assert_eq!(summary.total_after_tax_cents, Some(490_000));

        let json = r#"{
            "data": {
                "xm": "王五",
                "xh": "2024310001",
                "yxmc": "计算机系",
                "rows": [
                    {"ffny": "2025-11", "ffxm": "助研津贴", "ffdw": "计算机系", "yfje": "3000.00", "ksje": "0.00", "sfje": "3000.00"}
                ]
            }
        }"#;
        let json_summary =
            parse_graduate_income_summary_body(json).expect("graduate summary JSON should parse");
        assert_eq!(json_summary.student_name.as_deref(), Some("王五"));
        assert_eq!(json_summary.items.len(), 1);
        assert_eq!(json_summary.total_after_tax_cents, Some(300_000));
    }

    #[test]
    fn parses_medical_insurance_info_html() {
        let html = r#"
            <html><head><title>学生医疗保险信息</title></head><body>
            <table>
              <tr><th>学号</th><td>2024010001</td><th>医保卡状态</th><td>正常</td></tr>
            </table>
            <table>
              <tr><th>参保年度</th><th>险种</th><th>参保状态</th><th>个人缴费</th><th>保障期限</th><th>定点医院</th></tr>
              <tr><td>2025</td><td>城乡居民基本医疗保险</td><td>已参保</td><td>400.00</td><td>2025-01-01至2025-12-31</td><td>清华大学医院</td></tr>
            </table>
            </body></html>
        "#;
        let info =
            parse_medical_insurance_info_html(html).expect("medical insurance HTML should parse");
        assert_eq!(info.summary_fields.len(), 2);
        assert_eq!(info.records.len(), 1);
        assert_eq!(info.records[0].insurance_year.as_deref(), Some("2025"));
        assert_eq!(info.records[0].fee_cents, Some(40_000));
        assert_eq!(
            info.records[0].hospital_or_clinic.as_deref(),
            Some("清华大学医院")
        );
    }

    #[test]
    fn parses_finance_comprehensive_summary_json_and_html() {
        let json = r#"{
            "code": 0,
            "msg": "ok",
            "data": {
                "userName": "张三",
                "userNo": "2024010001",
                "deptName": "计算机系",
                "token": "SUPER_SECRET_TOKEN_SHOULD_NOT_APPEAR",
                "redirectUrl": "http://cwcx.tsinghua.edu.cn/home",
                "menus": [
                    {"name": "交费查询", "url": "/tuition"},
                    {"name": "酬金查询", "url": "/income"}
                ]
            }
        }"#;
        let summary = parse_finance_comprehensive_summary_body(json, None)
            .expect("finance JSON should parse");
        assert!(summary.authenticated);
        assert_eq!(summary.user_name.as_deref(), Some("张三"));
        assert_eq!(summary.user_id.as_deref(), Some("2024010001"));
        assert_eq!(summary.department.as_deref(), Some("计算机系"));
        assert_eq!(
            summary.entry_url.as_deref(),
            Some("http://cwcx.tsinghua.edu.cn/home")
        );
        assert_eq!(summary.links.len(), 2);
        let serialized = serde_json::to_string(&summary).expect("serialize");
        assert!(!serialized.contains("SUPER_SECRET_TOKEN_SHOULD_NOT_APPEAR"));

        let html = r#"
            <html><head><title>财务信息综合查询</title></head><body>
            <p>姓名：张三</p>
            <p>学号：2024010001</p>
            <a href="/fee">交费明细</a>
            </body></html>
        "#;
        let html_summary = parse_finance_comprehensive_summary_body(
            html,
            Some("http://cwcx.tsinghua.edu.cn/portal"),
        )
        .expect("finance HTML should parse");
        assert!(html_summary.authenticated);
        assert_eq!(html_summary.user_name.as_deref(), Some("张三"));
        assert_eq!(html_summary.links.len(), 1);
    }

    #[test]
    fn detects_expired_session_html() {
        let login_html =
            r#"<html><head><title>统一身份认证</title></head><body><form action="/login"><input name="j_password"></form></body></html>"#;
        let err = parse_tuition_payment_info_html(login_html).expect_err("must detect login page");
        assert!(err.is_session_expired());
    }

    #[tokio::test]
    async fn fetch_reuses_cookies_uses_get_and_decodes_gbk() {
        // GBK bytes for:
        // "<html><head><title>交费信息</title></head><body><table><tr><th>学年</th><th>项目</th><th>应交金额</th></tr><tr><td>2025</td><td>学费</td><td>5000.00</td></tr></table></body></html>"
        // Using exact GBK encodings:
        // 交=\xBD\xBB 费=\xB7\xD1 信=\xD0\xC5 息=\xCF\xA2
        // 学=\xD1\xA7 年=\xC4\xEA 项=\xCF\xEE 目=\xC4\xBF
        // 应=\xD3\xA6 金=\xBD\xF0 额=\xB6\xEE
        let mut gbk_body = Vec::new();
        gbk_body.extend_from_slice(b"<html><head><title>");
        gbk_body.extend_from_slice(&[0xBD, 0xBB, 0xB7, 0xD1, 0xD0, 0xC5, 0xCF, 0xA2]);
        gbk_body.extend_from_slice(b"</title></head><body><table><tr><th>");
        gbk_body.extend_from_slice(&[0xD1, 0xA7, 0xC4, 0xEA]);
        gbk_body.extend_from_slice(b"</th><th>");
        gbk_body.extend_from_slice(&[0xCF, 0xEE, 0xC4, 0xBF]);
        gbk_body.extend_from_slice(b"</th><th>");
        gbk_body.extend_from_slice(&[0xD3, 0xA6, 0xBD, 0xBB, 0xBD, 0xF0, 0xB6, 0xEE]);
        gbk_body.extend_from_slice(b"</th></tr><tr><td>2025</td><td>");
        gbk_body.extend_from_slice(&[0xD1, 0xA7, 0xB7, 0xD1]);
        gbk_body.extend_from_slice(b"</td><td>5000.00</td></tr></table></body></html>");

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local_addr");
        let body_clone = gbk_body.clone();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut req_buf = [0u8; 4096];
            let n = socket.read(&mut req_buf).await.expect("read");
            let req_text = String::from_utf8_lossy(&req_buf[..n]).to_string();
            assert!(req_text.starts_with("GET "), "must be strictly GET");
            assert!(
                req_text.to_ascii_lowercase().contains("cookie: jsessionid=roam123"),
                "must reuse transport cookies: {req_text}"
            );

            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=gbk\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body_clone.len()
            );
            socket.write_all(header.as_bytes()).await.expect("write header");
            socket.write_all(&body_clone).await.expect("write body");
        });

        let transport = CampusHttpTransport::new("thukit-test/1.0").expect("transport");
        let url_str = format!("http://{addr}/search.do2?id=218");
        let parsed = Url::parse(&url_str).expect("url");
        transport.cookie_jar().add_cookie_str("JSESSIONID=roam123; Path=/", &parsed);

        let info = fetch_tuition_payment_info_from_url(&transport, &url_str)
            .await
            .expect("fetch should decode GBK HTML");
        server.await.expect("server task");

        assert_eq!(info.title.as_deref(), Some("交费信息"));
        assert_eq!(info.records.len(), 1);
        assert_eq!(info.records[0].academic_year.as_deref(), Some("2025"));
        assert_eq!(info.records[0].item_name.as_deref(), Some("学费"));
        assert_eq!(info.records[0].payable_cents, Some(500_000));
    }

    #[test]
    fn parses_bank_receipts_with_td_headers_thead_and_nested_layout_table() {
        let html = r#"
            <html><body>
            <table class="layout">
              <tr><td>
                <strong>2025年03月基金会银行代发结果</strong>
                <table class="data">
                  <thead>
                    <tr>
                      <td>代发部门</td><td>代发项目</td><td>代发用途</td>
                      <td>代发说明</td><td>开户银行</td><td>计税时间</td>
                      <td>应发金额</td><td>扣税金额</td><td>实发金额</td>
                    </tr>
                  </thead>
                  <tbody>
                    <tr>
                      <td>计算机系</td><td>助研津贴</td><td>研究生补助</td>
                      <td>3月津贴</td><td>中国银行</td><td>2025-03-15</td>
                      <td>2000.00</td><td>0.00</td><td>2000.00</td>
                    </tr>
                    <tr><td colspan="9">合计：2000.00</td></tr>
                  </tbody>
                </table>
              </td></tr>
            </table>
            </body></html>
        "#;
        let ledger = parse_bank_receipts_html(html).expect("nested td/thead payroll table should parse");
        assert_eq!(ledger.months.len(), 1);
        assert_eq!(ledger.months[0].month, "2025年03月");
        assert_eq!(ledger.months[0].receipts.len(), 1);
        assert_eq!(ledger.months[0].receipts[0].department, "计算机系");
        assert_eq!(ledger.months[0].receipts[0].project, "助研津贴");
        assert_eq!(ledger.months[0].receipts[0].actual_cents, Some(200_000));
    }

    #[test]
    fn parse_bank_years_prefers_year_select_and_skips_placeholders() {
        let html = r#"
            <html><body>
            <select name="type"><option value="all">全部</option><option value="1">工资</option></select>
            <select name="year">
                <option value="">请选择</option>
                <option value="全部">全部</option>
                <option value="2025">2025</option>
                <option value="2024">2024</option>
            </select>
            </body></html>
        "#;
        let years = parse_bank_years_html(html).expect("years should parse");
        assert_eq!(years, vec!["2025".to_owned(), "2024".to_owned()]);
    }

    #[test]
    fn parse_bank_years_ignores_khyh_bank_selector_when_no_year_select() {
        let html = r#"
            <html><body>
            <div align="center"><strong>对不起，没有您的银行代发数据！</strong></div>
            <form name="bankForm" action="khyh.do" method="POST">
              <select name="khyh">
                <option value="BJSY"> 北京银行 </option>
                <option value="JSYH"> 中国建设银行 </option>
              </select>
            </form>
            </body></html>
        "#;
        let years = parse_bank_years_html(html).expect("empty bank page should parse");
        assert!(years.is_empty(), "must not treat khyh bank options as years: {years:?}");
    }

    #[test]
    fn parses_live_yhdf_search_html_with_nbsp_totals_and_grand_total_table() {
        let html = r#"
            <html><body>
            <table width="90%" border="0"><tbody><tr><td align="right"><a href="jssm.html">计税说明</a></td></tr></tbody></table>
            <div align="center"><strong>某同学----2026年12月银行代发结果
              </strong></div>
            <div align="center"><table width="100%" border="1">
              <tbody><tr>
                <td><div align="center"><strong><font size="2">序号</font></strong></div></td>
                <td><div align="center"><strong><font size="2">代发部门</font></strong></div></td>
                <td><div align="center"><strong><font size="2">代发项目</font></strong></div></td>
                <td><div align="center"><strong><font size="2">代发用途</font></strong></div></td>
                <td><div align="center"><strong><font size="2">代发说明</font></strong></div></td>
                <td><div align="center"><strong><font size="2">开户银行</font></strong></div></td>
                <td><div align="center"><strong><font size="2">计税时间</font></strong></div></td>
                <td><div align="center"><strong><font size="2">应发金额</font></strong></div></td>
                <td><div align="center"><strong><font size="2">扣税金额</font></strong></div></td>
                <td><div align="center"><strong><font size="2">实发金额</font></strong></div></td>
                <td><div align="center"><strong><font size="2">存折金额</font></strong></div></td>
                <td><div align="center"><strong><font size="2">现金金额</font></strong></div></td>
              </tr>
              <tr>
                <td><font size="2">1</font></td>
                <td><font size="2">483&nbsp;自强书院</font></td>
                <td><font size="2">110000001&nbsp;专项经费</font></td>
                <td><font size="2">助教津贴</font></td>
                <td><font size="2">自强书院&nbsp;</font></td>
                <td><font size="2">中国银行&nbsp;</font></td>
                <td><font size="2">20261215 13:25:15</font></td>
                <td><div align="right"><font size="2">3200.00
                </font></div></td>
                <td><div align="right"><font size="2">0.00
                </font></div></td>
                <td><div align="right"><font size="2">3200.00
                </font></div></td>
                <td><div align="right"><font size="2" color="blue">3200.00
                    &nbsp;
                </font></div></td>
                <td><div align="right"><font size="2" color="blue">0.00
                </font></div></td>
              </tr>
              <tr>
                <td colspan="7"><div align="center"><strong><font size="2">合计金额</font></strong></div></td>
                <td><div align="right"><font size="2">3200.00</font></div></td>
                <td><div align="right"><font size="2">0.00</font></div></td>
                <td><div align="right"><font size="2">3200.00</font></div></td>
                <td><div align="right"><font size="2">3200.00</font></div></td>
                <td><div align="right"><font size="2">0.00</font></div></td>
              </tr>
              </tbody></table></div>
            <div align="center"><strong>您所选择的查询月份银行代发总合计 </strong></div>
            <table width="60%" border="1">
              <tbody><tr>
                <td><strong>应发金额总合计</strong></td>
                <td><strong>扣税金额总合计</strong></td>
                <td><strong>实发金额总合计</strong></td>
              </tr>
              <tr>
                <td>3200.00</td><td>0.00</td><td>3200.00</td>
              </tr></tbody>
            </table>
            </body></html>
        "#;
        let ledger = parse_bank_receipts_html(html).expect("live yhdf search.do html should parse");
        assert_eq!(ledger.months.len(), 1);
        assert_eq!(ledger.months[0].month, "2026年12月");
        assert_eq!(ledger.months[0].receipts.len(), 1);
        let row = &ledger.months[0].receipts[0];
        assert_eq!(row.department, "483 自强书院");
        assert_eq!(row.usage, "助教津贴");
        assert_eq!(row.bank, "中国银行");
        assert_eq!(row.total_cents, Some(320_000));
        assert_eq!(row.actual_cents, Some(320_000));
        assert_eq!(row.deposit_cents, Some(320_000));
        assert_eq!(row.cash_cents, Some(0));
    }

    #[test]
    fn parse_graduate_income_json_handles_data_wrapper_and_fallback_keys() {
        let json = r#"{
            "data": {
                "list": [
                    {
                        "ffnf": "2025",
                        "ffyf": "03",
                        "ffrq": "2025-03-15",
                        "ffrqChs": "2025年03月",
                        "ffxm": "博士生岗位助学金",
                        "xmssbmmc": "计算机系",
                        "yfje": "3000.00",
                        "sfje": "3000.00",
                        "ksje": "0.00"
                    }
                ],
                "total": 1
            }
        }"#;
        let page = parse_graduate_income_json(json).expect("data.list wrapper should parse");
        assert_eq!(page.records.len(), 1);
        assert_eq!(page.records[0].name, "博士生岗位助学金");
        assert_eq!(page.records[0].after_tax_cents, Some(300_000));
        assert!(!page.records[0].id.is_empty());
    }
}
