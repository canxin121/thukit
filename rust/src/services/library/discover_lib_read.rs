//! Tsinghua University Library "ShuiMu Search" (水木搜索) & "My Library" (我的图书馆)
//! adapter for `https://discover.lib.tsinghua.edu.cn/`.
//!
//! ## Verified Live Architecture
//!
//! `https://discover.lib.tsinghua.edu.cn/` redirects (`302`) to `/tsinghua/` (a Vue SPA)
//! backed by the `/tsinghuasearch/primo/*` proxy in front of Ex Libris Primo VE / Alma
//! (institution code `86THU`):
//!
//! * **Public catalog search** (guest JWT):
//!   1. `POST /tsinghuasearch/primo/jwt` returns a guest Primo Explore JWT wrapped in an
//!      inner JSON-quoted string (`{"code": 200, "msg": "请求成功", "data": "\"<jwt>\""}`).
//!   2. `GET /tsinghuasearch/primo/scopes` returns the configured search scopes
//!      (`default_scope`, `print_scope`, `online_scope`, `thumain_scope`, `thuhum_scope`,
//!      `thuother_scope`, `thu_guji`).
//!   3. `POST /tsinghuasearch/primo/listData` (form-encoded with
//!      `PrimoAuthorization: Bearer <jwt>`) returns paginated PNX catalog hits,
//!      availability, call numbers, and library holdings.
//! * **Authenticated "我的图书馆"** (user JWT via SAML/SSO `/tsinghuasearch/primo/samlTicket`
//!   + `/tsinghuasearch/primo/pds_handle` or `/tsinghuasearch/primo/auth`, passed via
//!   `PrimoAuthorization: Bearer <user_jwt>`):
//!   - `GET  /tsinghuasearch/primo/counters?lang=zh_CN` — account summary counters
//!   - `POST /tsinghuasearch/primo/loans` — current (`type=active`) or historical loans
//!   - `POST /tsinghuasearch/primo/renew_selected_loans` — renew chosen loan IDs
//!   - `POST /tsinghuasearch/primo/renew_all_loans` — renew all renewable loan IDs
//!   - `POST /tsinghuasearch/primo/requests` — active holds / reservation requests
//!   - `POST /tsinghuasearch/primo/cancel_requests` — cancel a hold request
//!   - `POST /tsinghuasearch/primo/fines` — unpaid fines / fees
//!
//! ## Transport & Compression Note
//!
//! The live `/tsinghuasearch/primo/*` endpoints return `Content-Encoding: gzip`
//! unconditionally (even on HTTP/1.0 or `Accept-Encoding: identity`). Because
//! `thukit-engine`'s `reqwest` dependency does not enable the `gzip` feature,
//! this module delegates uncompressed responses to [`crate::telemetry::timing::read_text`]
//! and transparently inflates gzip payloads in pure Rust (RFC 1952 / RFC 1951) when
//! `Content-Encoding: gzip` is present.

use std::{
    collections::BTreeMap,
    sync::RwLock,
    time::Duration,
};

use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, CONTENT_ENCODING, CONTENT_TYPE, HeaderName, HeaderValue},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for Tsinghua Library ShuiMu Search.
pub const DISCOVER_LIB_BASE_URL: &str = "https://discover.lib.tsinghua.edu.cn";

/// Guest Primo Explore JWT bootstrap endpoint (`POST`).
pub const DISCOVER_JWT_PATH: &str = "/tsinghuasearch/primo/jwt";
/// Search scope catalog endpoint (`GET`).
pub const DISCOVER_SCOPES_PATH: &str = "/tsinghuasearch/primo/scopes";
/// Catalog search endpoint (`POST`, `application/x-www-form-urlencoded`).
pub const DISCOVER_LIST_DATA_PATH: &str = "/tsinghuasearch/primo/listData";
/// Real-time availability endpoint (`POST`).
pub const DISCOVER_RTA_PATH: &str = "/tsinghuasearch/primo/rta";
/// Primo localization / library & collection Chinese label table (`POST`).
pub const DISCOVER_TRANSLATIONS_PATH: &str = "/tsinghuasearch/primo/translations";
/// Alma OpenURL resolver base for real-time physical copy counts and shelf maps.
pub const ALMA_OPENURL_BASE: &str =
    "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl";

/// Authenticated "我的图书馆" counters endpoint (`GET`).
pub const DISCOVER_COUNTERS_PATH: &str = "/tsinghuasearch/primo/counters";
/// Authenticated loans list endpoint (`POST`, form-encoded).
pub const DISCOVER_LOANS_PATH: &str = "/tsinghuasearch/primo/loans";
/// Authenticated selected-loan renewal endpoint (`POST`, JSON map `{loan_id: true}`).
pub const DISCOVER_RENEW_SELECTED_PATH: &str = "/tsinghuasearch/primo/renew_selected_loans";
/// Authenticated renew-all endpoint (`POST`, JSON map `{loan_id: true}`).
pub const DISCOVER_RENEW_ALL_PATH: &str = "/tsinghuasearch/primo/renew_all_loans";
/// Authenticated holds / requests endpoint (`POST`, form-encoded).
pub const DISCOVER_REQUESTS_PATH: &str = "/tsinghuasearch/primo/requests";
/// Authenticated cancel-hold endpoint (`POST`, JSON body).
pub const DISCOVER_CANCEL_REQUESTS_PATH: &str = "/tsinghuasearch/primo/cancel_requests";
/// Authenticated fines / fees endpoint (`POST`, form-encoded).
pub const DISCOVER_FINES_PATH: &str = "/tsinghuasearch/primo/fines";

/// Header carrying the Primo Explore JWT (`Bearer <token>`).
pub const PRIMO_AUTHORIZATION_HEADER: &str = "PrimoAuthorization";
/// SAML SP login entry path on `discover.lib.tsinghua.edu.cn`.
pub const DISCOVER_SAML_LOGIN_PATH: &str = "/samlsp/redirectLogin";
/// SAML ticket-to-JWT exchange endpoint (`GET`, query `ticket=...`).
pub const DISCOVER_SAML_TICKET_PATH: &str = "/tsinghuasearch/primo/samlTicket";
/// Legacy PDS handle-to-JWT exchange endpoint (`POST`, form `pds_handle=...`).
pub const DISCOVER_PDS_HANDLE_PATH: &str = "/tsinghuasearch/primo/pds_handle";
/// Candidate SSO login entry paths on `discover.lib.tsinghua.edu.cn`.
pub const DISCOVER_LIB_SSO_ENTRY_PATHS: &[&str] = &[
    "/samlsp/redirectLogin?service=https%3A%2F%2Fdiscover.lib.tsinghua.edu.cn%2Ftransition%3FtargetUrl%3Dhttps%253A%252F%252Fdiscover.lib.tsinghua.edu.cn%252Ftsinghua%252F",
];

/// Default combined search scope (print + electronic / Primo Central).
pub const DEFAULT_SEARCH_SCOPE: &str = "default_scope";
/// Physical print-holdings search scope (`86THU_ALMAP`).
pub const PRINT_SEARCH_SCOPE: &str = "print_scope";

const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_COMPRESSED_BYTES: usize = 4 * 1024 * 1024;
const MAX_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

/// Search options for [`DiscoverLibAdapter::search_catalog`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverSearchOptions {
    /// Primo scope ID (e.g. `"default_scope"`, `"print_scope"`, `"online_scope"`).
    pub scope: String,
    /// Sort order (`"rank"`, `"date_d"`, `"date_a"`, `"title"`, `"author"`).
    pub sort: String,
    /// Optional single facet inclusion filter (e.g. `"facet_rtype,exact,books"`).
    pub q_include: String,
    /// Zero-based result offset.
    pub offset: u32,
    /// Number of records per page (1..=50).
    pub page_size: u32,
}

impl Default for DiscoverSearchOptions {
    fn default() -> Self {
        Self {
            scope: DEFAULT_SEARCH_SCOPE.to_owned(),
            sort: "rank".to_owned(),
            q_include: String::new(),
            offset: 0,
            page_size: 10,
        }
    }
}

/// One search scope returned by `GET /tsinghuasearch/primo/scopes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverScope {
    pub scope_id: String,
    pub tab: String,
    pub types: String,
    pub locations: String,
    #[serde(default)]
    pub label: Option<String>,
}

/// One physical holding location attached to a catalog record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverHolding {
    pub library_code: String,
    #[serde(default)]
    pub library_name: Option<String>,
    pub main_location: String,
    pub sub_location: String,
    pub sub_location_code: String,
    #[serde(default)]
    pub sub_location_name: Option<String>,
    pub call_number: String,
    pub availability_status: String,
}

/// One online full-text or database access link attached to a Discover search hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverOnlineLink {
    pub label: String,
    pub url: String,
}

/// One book, journal, or electronic resource hit from `POST /tsinghuasearch/primo/listData`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverBookHit {
    pub record_id: String,
    #[serde(default)]
    pub mms_id: Option<String>,
    #[serde(default)]
    pub getit_url: Option<String>,
    #[serde(default)]
    pub online_access: bool,
    #[serde(default)]
    pub online_url: Option<String>,
    #[serde(default)]
    pub online_links: Vec<DiscoverOnlineLink>,
    #[serde(default)]
    pub detail_url: Option<String>,
    pub title: String,
    pub creators: Vec<String>,
    pub contributors: Vec<String>,
    pub publisher: Option<String>,
    pub creation_date: Option<String>,
    pub resource_type: Option<String>,
    pub edition: Option<String>,
    pub language: Option<String>,
    pub isbns: Vec<String>,
    pub issns: Vec<String>,
    pub availability: Vec<String>,
    pub call_number: Option<String>,
    pub location: Option<String>,
    pub holdings: Vec<DiscoverHolding>,
}

/// One physical holding row from Alma's `getit` OpenURL `TABLE_DATA_item_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmaHoldingCopy {
    pub library_name: String,
    pub location_name: String,
    pub call_number: String,
    pub availability_text: String,
    #[serde(default)]
    pub total_copies: Option<u32>,
    #[serde(default)]
    pub available_copies: Option<u32>,
    #[serde(default)]
    pub requests_count: Option<u32>,
    #[serde(default)]
    pub map_url: Option<String>,
}

/// Aggregated physical holdings report from Alma's `getit` OpenURL resolver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmaHoldingsReport {
    pub mms_id: String,
    pub getit_url: String,
    pub total_copies: u32,
    pub available_copies: u32,
    pub requests_count: u32,
    pub items: Vec<AlmaHoldingCopy>,
}

/// One paginated response from `POST /tsinghuasearch/primo/listData`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoverSearchPage {
    pub query: String,
    pub scope: String,
    pub offset: u32,
    pub page_size: u32,
    pub total: u64,
    pub first: Option<u64>,
    pub last: Option<u64>,
    pub hits: Vec<DiscoverBookHit>,
}

/// Account counters from `GET /tsinghuasearch/primo/counters`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryAccountCounters {
    pub loans: u64,
    pub requests: u64,
    pub fines: u64,
    pub raw_actions: BTreeMap<String, u64>,
}

/// One current or historical loan record from `POST /tsinghuasearch/primo/loans`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryLoanRecord {
    pub loan_id: String,
    pub title: String,
    pub author: Option<String>,
    /// Normalized `YYYY-MM-DD` loan date when 8 digits, otherwise raw string.
    pub loan_date: Option<String>,
    /// Normalized `YYYY-MM-DD` due date when 8 digits, otherwise raw string.
    pub due_date: Option<String>,
    /// Normalized `HH:MM` due hour when 4 digits, otherwise raw string.
    pub due_hour: Option<String>,
    /// Return timestamp for loan history records.
    pub return_time: Option<String>,
    pub location: Option<String>,
    pub call_number: Option<String>,
    pub renewable: bool,
    pub renewed: Option<bool>,
    pub loan_status: Option<String>,
    pub barcode: Option<String>,
    pub mms_id: Option<String>,
}

/// Paginated loans result from `POST /tsinghuasearch/primo/loans`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryLoanPage {
    pub loans: Vec<LibraryLoanRecord>,
    pub has_more: bool,
    pub offset: u32,
    pub bulk: u32,
}

/// Outcome for one loan inside a renewal batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryRenewItem {
    pub loan_id: String,
    pub renewed: bool,
    pub loan_status: Option<String>,
    pub new_due_date: Option<String>,
}

/// Batch renewal result from `POST /tsinghuasearch/primo/renew_selected_loans`
/// or `POST /tsinghuasearch/primo/renew_all_loans`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryRenewResult {
    pub items: Vec<LibraryRenewItem>,
    pub renewed_count: usize,
    pub failed_count: usize,
}

/// One hold / reservation request from `POST /tsinghuasearch/primo/requests`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryHoldRecord {
    pub request_id: String,
    pub title: String,
    pub author: Option<String>,
    pub request_date: Option<String>,
    pub hold_status: Option<String>,
    pub pickup_location: Option<String>,
    pub institution_name: Option<String>,
}

/// One unpaid fine / fee record from `POST /tsinghuasearch/primo/fines`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryFineRecord {
    pub fine_id: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub fine_date: Option<String>,
    pub fine_status: Option<String>,
    /// Amount string as returned by Primo/Alma (e.g. `"2.50"`).
    pub amount: String,
    pub institution_name: Option<String>,
}

/// Errors returned by [`DiscoverLibAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum DiscoverLibError {
    #[error("invalid discover library base URL: {0}")]
    InvalidBaseUrl(String),

    #[error("invalid discover library request input: {0}")]
    InvalidInput(&'static str),

    #[error("discover library HTTP request failed")]
    Transport(#[source] TransportError),

    #[error("discover library returned HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("discover library session is not authenticated or has expired")]
    SessionExpired,

    #[error("discover library API error (code {code}): {message}")]
    ApiError { code: i64, message: String },

    #[error("discover library response exceeded size limit")]
    ResponseTooLarge,

    #[error("failed to decompress gzip response: {0}")]
    Decompress(String),

    #[error("failed to parse discover library payload: {0}")]
    Parse(String),
}

impl DiscoverLibError {
    /// Returns `true` when the failure indicates a missing or expired user JWT.
    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::SessionExpired)
    }
}

/// Async client wrapping [`CampusHttpTransport`] for Tsinghua Library ShuiMu Search
/// and My Library.
pub struct DiscoverLibAdapter {
    transport: CampusHttpTransport,
    base_url: Url,
    jwt: RwLock<Option<String>>,
}

impl DiscoverLibAdapter {
    /// Creates an adapter targeting `https://discover.lib.tsinghua.edu.cn`.
    pub fn new() -> Result<Self, DiscoverLibError> {
        let transport = CampusHttpTransport::with_timeout(DEFAULT_USER_AGENT, DEFAULT_TIMEOUT)
            .map_err(DiscoverLibError::Transport)?;
        Self::with_transport(transport, DISCOVER_LIB_BASE_URL)
    }

    /// Creates an adapter using a caller-supplied [`CampusHttpTransport`] and base URL.
    pub fn with_transport(
        transport: CampusHttpTransport,
        base_url: &str,
    ) -> Result<Self, DiscoverLibError> {
        let parsed = Url::parse(base_url.trim_end_matches('/'))
            .map_err(|err| DiscoverLibError::InvalidBaseUrl(err.to_string()))?;
        Ok(Self {
            transport,
            base_url: parsed,
            jwt: RwLock::new(None),
        })
    }

    /// Returns a reference to the underlying [`CampusHttpTransport`].
    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Returns the configured base URL.
    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// Installs an authenticated (or guest) `primoExploreJwt` token.
    pub fn set_jwt(&self, token: impl Into<String>) {
        let cleaned = token.into().trim().trim_matches('"').to_owned();
        if let Ok(mut guard) = self.jwt.write() {
            *guard = if cleaned.is_empty() {
                None
            } else {
                Some(cleaned)
            };
        }
    }

    /// Returns whether a non-empty Primo JWT is currently loaded on this adapter.
    pub fn has_jwt(&self) -> bool {
        self.jwt
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|t| !t.trim().is_empty()))
            .unwrap_or(false)
    }

    /// Clears the cached JWT token.
    pub fn clear_jwt(&self) {
        if let Ok(mut guard) = self.jwt.write() {
            *guard = None;
        }
    }

    /// Returns a clone of the currently configured JWT, if any.
    pub fn jwt(&self) -> Option<String> {
        self.jwt.read().ok().and_then(|guard| guard.clone())
    }

    /// Fetches and caches a guest Primo Explore JWT from `POST /tsinghuasearch/primo/jwt`.
    pub async fn fetch_guest_jwt(&self) -> Result<String, DiscoverLibError> {
        let url = self.endpoint(DISCOVER_JWT_PATH)?;
        let request = self
            .transport
            .client()
            .post(url)
            .header(ACCEPT, "application/json");
        let body = self.send_and_read(request).await?;
        let token = parse_guest_jwt(&body)?;
        self.set_jwt(token.clone());
        Ok(token)
    }

    /// Fetches and caches Primo's Chinese localization map for `86THU.library.*`,
    /// `86THU.collection.*`, and `thu.scopes.option.*` keys.
    pub async fn fetch_translations_cached(&self) -> Option<BTreeMap<String, String>> {
        if self.base_url.as_str().trim_end_matches('/') != DISCOVER_LIB_BASE_URL {
            return None;
        }
        let use_global_cache = true;
        if use_global_cache {
            if let Some(cached) = global_translations_cache()
                .read()
                .ok()
                .and_then(|g| g.clone())
            {
                return Some(cached);
            }
        }
        let url = self.endpoint(DISCOVER_TRANSLATIONS_PATH).ok()?;
        let request = self
            .transport
            .client()
            .post(url)
            .header(ACCEPT, "application/json")
            .form(&[("lang", "zh_CN")]);
        let body = self.send_and_read(request).await.ok()?;
        let parsed = parse_translations(&body).ok()?;
        if use_global_cache {
            if let Ok(mut guard) = global_translations_cache().write() {
                *guard = Some(parsed.clone());
            }
        }
        Some(parsed)
    }

    /// Lists available search scopes from `GET /tsinghuasearch/primo/scopes`.
    pub async fn list_scopes(&self) -> Result<Vec<DiscoverScope>, DiscoverLibError> {
        let url = self.endpoint(DISCOVER_SCOPES_PATH)?;
        let request = self
            .transport
            .client()
            .get(url)
            .header(ACCEPT, "application/json");
        let body = self.send_and_read(request).await?;
        let mut scopes = parse_scopes(&body)?;
        if let Some(translations) = self.fetch_translations_cached().await {
            apply_translations_to_scopes(&mut scopes, &translations);
        }
        Ok(scopes)
    }

    /// Fetches exact physical copy counts, Chinese shelf locations, and layout map
    /// URLs from Alma's public `getit` OpenURL resolver.
    pub async fn alma_holdings(
        &self,
        mms_id_or_url: &str,
    ) -> Result<AlmaHoldingsReport, DiscoverLibError> {
        let trimmed = mms_id_or_url.trim();
        if trimmed.is_empty() {
            return Err(DiscoverLibError::InvalidInput(
                "mms_id or getit_url cannot be empty",
            ));
        }
        let (mms_id, getit_url) = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            let extracted = extract_mms_id_from_str(trimmed).unwrap_or_default();
            (extracted, trimmed.to_owned())
        } else {
            let mms = normalize_mms_id(trimmed)
                .ok_or(DiscoverLibError::InvalidInput("invalid mms_id"))?;
            let url = build_alma_getit_url(&mms);
            (mms, url)
        };
        let parsed_url = Url::parse(&getit_url)
            .map_err(|err| DiscoverLibError::InvalidBaseUrl(err.to_string()))?;
        let html = self.send_and_read_public_html(&parsed_url).await?;
        Ok(parse_alma_holdings_html(&html, &mms_id, &getit_url))
    }

    /// Searches the public catalog via `POST /tsinghuasearch/primo/listData`.
    ///
    /// Automatically bootstraps a guest JWT via [`Self::fetch_guest_jwt`] if no JWT is
    /// currently installed.
    pub async fn search_catalog(
        &self,
        keyword: &str,
        options: &DiscoverSearchOptions,
    ) -> Result<DiscoverSearchPage, DiscoverLibError> {
        let trimmed = keyword.trim();
        if trimmed.is_empty() {
            return Err(DiscoverLibError::InvalidInput("search keyword cannot be empty"));
        }
        if options.page_size == 0 || options.page_size > 50 {
            return Err(DiscoverLibError::InvalidInput("page_size must be between 1 and 50"));
        }
        let had_cached_jwt = self.jwt().is_some();
        let token = match self.jwt() {
            Some(existing) => existing,
            None => self.fetch_guest_jwt().await?,
        };
        let search_expr = format_primo_search_expr(trimmed);
        let form = [
            ("search", search_expr),
            ("sort", options.sort.clone()),
            ("scope", options.scope.clone()),
            ("qInclude", options.q_include.clone()),
            ("offset", options.offset.to_string()),
            ("pageSize", options.page_size.to_string()),
        ];

        let url = self.endpoint(DISCOVER_LIST_DATA_PATH)?;
        let request = self
            .attach_jwt(self.transport.client().post(url.clone()), &token)?
            .header(ACCEPT, "application/json")
            .form(&form);
        let first_attempt = match self.send_and_read(request).await {
            Ok(body) => parse_search_page(&body, trimmed, options),
            Err(err) => Err(err),
        };
        let mut page = if had_cached_jwt
            && matches!(&first_attempt, Err(err) if err.is_session_expired())
        {
            self.clear_jwt();
            let fresh_token = self.fetch_guest_jwt().await?;
            let retry_request = self
                .attach_jwt(self.transport.client().post(url), &fresh_token)?
                .header(ACCEPT, "application/json")
                .form(&form);
            let retry_body = self.send_and_read(retry_request).await?;
            parse_search_page(&retry_body, trimmed, options)?
        } else {
            first_attempt?
        };
        if let Some(translations) = self.fetch_translations_cached().await {
            apply_translations_to_search_page(&mut page, &translations);
        }
        Ok(page)
    }

    /// Fetches authenticated "我的图书馆" summary counters (`GET /tsinghuasearch/primo/counters`).
    pub async fn account_counters(
        &self,
        lang: &str,
    ) -> Result<LibraryAccountCounters, DiscoverLibError> {
        let had_cached_jwt = self.jwt().is_some();
        let token = self.require_user_jwt().await?;
        let lang = if lang.trim().is_empty() { "zh_CN" } else { lang.trim() };
        let url = self.endpoint(DISCOVER_COUNTERS_PATH)?;
        let request = self
            .attach_jwt(self.transport.client().get(url.clone()), &token)?
            .header(ACCEPT, "application/json")
            .query(&[("lang", lang)]);
        let first_attempt = match self.send_and_read(request).await {
            Ok(body) => parse_account_counters(&body),
            Err(err) => Err(err),
        };
        if had_cached_jwt && matches!(&first_attempt, Err(err) if err.is_session_expired()) {
            self.clear_user_jwt_cookie();
            let fresh_token = self.authenticate_via_saml().await?;
            let retry_request = self
                .attach_jwt(self.transport.client().get(url), &fresh_token)?
                .header(ACCEPT, "application/json")
                .query(&[("lang", lang)]);
            let retry_body = self.send_and_read(retry_request).await?;
            return parse_account_counters(&retry_body);
        }
        first_attempt
    }

    /// Fetches currently active loans (`POST /tsinghuasearch/primo/loans`, `type=active`).
    ///
    /// Note that Primo's loan pagination uses 1-based `offset` (e.g. `1`, `11`, ...).
    pub async fn current_loans(
        &self,
        offset: u32,
        bulk: u32,
    ) -> Result<LibraryLoanPage, DiscoverLibError> {
        self.fetch_loans("active", offset, bulk).await
    }

    /// Fetches historical loans (`POST /tsinghuasearch/primo/loans`, `type=history`).
    pub async fn loan_history(
        &self,
        offset: u32,
        bulk: u32,
    ) -> Result<LibraryLoanPage, DiscoverLibError> {
        self.fetch_loans("history", offset, bulk).await
    }

    async fn fetch_loans(
        &self,
        loan_type: &str,
        offset: u32,
        bulk: u32,
    ) -> Result<LibraryLoanPage, DiscoverLibError> {
        if bulk == 0 || bulk > 100 {
            return Err(DiscoverLibError::InvalidInput("bulk must be between 1 and 100"));
        }
        let had_cached_jwt = self.jwt().is_some();
        let token = self.require_user_jwt().await?;
        let effective_offset = offset.max(1);
        let form = [
            ("lang", "zh_CN".to_owned()),
            ("offset", effective_offset.to_string()),
            ("bulk", bulk.to_string()),
            ("type", loan_type.to_owned()),
        ];
        let url = self.endpoint(DISCOVER_LOANS_PATH)?;
        let request = self
            .attach_jwt(self.transport.client().post(url.clone()), &token)?
            .header(ACCEPT, "application/json")
            .form(&form);
        let first_attempt = match self.send_and_read(request).await {
            Ok(body) => parse_loans_page(&body, effective_offset, bulk),
            Err(err) => Err(err),
        };
        if had_cached_jwt && matches!(&first_attempt, Err(err) if err.is_session_expired()) {
            self.clear_user_jwt_cookie();
            let fresh_token = self.authenticate_via_saml().await?;
            let retry_request = self
                .attach_jwt(self.transport.client().post(url), &fresh_token)?
                .header(ACCEPT, "application/json")
                .form(&form);
            let retry_body = self.send_and_read(retry_request).await?;
            return parse_loans_page(&retry_body, effective_offset, bulk);
        }
        first_attempt
    }

    /// Renews the specified loan IDs (`POST /tsinghuasearch/primo/renew_selected_loans`).
    pub async fn renew_selected_loans(
        &self,
        loan_ids: &[String],
    ) -> Result<LibraryRenewResult, DiscoverLibError> {
        self.renew_loans_at(DISCOVER_RENEW_SELECTED_PATH, loan_ids).await
    }

    /// Renews all provided renewable loan IDs (`POST /tsinghuasearch/primo/renew_all_loans`).
    pub async fn renew_all_loans(
        &self,
        loan_ids: &[String],
    ) -> Result<LibraryRenewResult, DiscoverLibError> {
        self.renew_loans_at(DISCOVER_RENEW_ALL_PATH, loan_ids).await
    }

    async fn renew_loans_at(
        &self,
        path: &str,
        loan_ids: &[String],
    ) -> Result<LibraryRenewResult, DiscoverLibError> {
        let mut payload = Map::new();
        for loan_id in loan_ids {
            let trimmed = loan_id.trim();
            if !trimmed.is_empty() {
                payload.insert(trimmed.to_owned(), Value::Bool(true));
            }
        }
        if payload.is_empty() {
            return Err(DiscoverLibError::InvalidInput("at least one loan_id is required"));
        }
        let token = self.require_user_jwt().await?;
        let url = self.endpoint(path)?;
        let request = self
            .attach_jwt(self.transport.client().post(url), &token)?
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .json(&Value::Object(payload));
        let body = self.send_and_read(request).await?;
        parse_renew_result(&body)
    }

    /// Lists active holds / reservation requests (`POST /tsinghuasearch/primo/requests`).
    pub async fn holds(&self) -> Result<Vec<LibraryHoldRecord>, DiscoverLibError> {
        let had_cached_jwt = self.jwt().is_some();
        let token = self.require_user_jwt().await?;
        let url = self.endpoint(DISCOVER_REQUESTS_PATH)?;
        let request = self
            .attach_jwt(self.transport.client().post(url.clone()), &token)?
            .header(ACCEPT, "application/json")
            .form(&[("lang", "zh_CN")]);
        let first_attempt = match self.send_and_read(request).await {
            Ok(body) => parse_holds(&body),
            Err(err) => Err(err),
        };
        if had_cached_jwt && matches!(&first_attempt, Err(err) if err.is_session_expired()) {
            self.clear_user_jwt_cookie();
            let fresh_token = self.authenticate_via_saml().await?;
            let retry_request = self
                .attach_jwt(self.transport.client().post(url), &fresh_token)?
                .header(ACCEPT, "application/json")
                .form(&[("lang", "zh_CN")]);
            let retry_body = self.send_and_read(retry_request).await?;
            return parse_holds(&retry_body);
        }
        first_attempt
    }

    /// Cancels one active hold request (`POST /tsinghuasearch/primo/cancel_requests`).
    pub async fn cancel_hold(&self, request_id: &str) -> Result<(), DiscoverLibError> {
        let trimmed = request_id.trim();
        if trimmed.is_empty() {
            return Err(DiscoverLibError::InvalidInput("request_id cannot be empty"));
        }
        let token = self.require_user_jwt().await?;
        let url = self.endpoint(DISCOVER_CANCEL_REQUESTS_PATH)?;
        let body_json = serde_json::json!({
            "request_id": trimmed,
            "request_type": "holds",
        });
        let request = self
            .attach_jwt(self.transport.client().post(url), &token)?
            .header(ACCEPT, "application/json")
            .json(&body_json);
        let body = self.send_and_read(request).await?;
        let _ = parse_envelope_data(&body)?;
        Ok(())
    }

    /// Lists unpaid fines and fees (`POST /tsinghuasearch/primo/fines`).
    pub async fn fines(&self) -> Result<Vec<LibraryFineRecord>, DiscoverLibError> {
        let had_cached_jwt = self.jwt().is_some();
        let token = self.require_user_jwt().await?;
        let url = self.endpoint(DISCOVER_FINES_PATH)?;
        let request = self
            .attach_jwt(self.transport.client().post(url.clone()), &token)?
            .header(ACCEPT, "application/json")
            .form(&[("lang", "zh_CN")]);
        let first_attempt = match self.send_and_read(request).await {
            Ok(body) => parse_fines(&body),
            Err(err) => Err(err),
        };
        if had_cached_jwt && matches!(&first_attempt, Err(err) if err.is_session_expired()) {
            self.clear_user_jwt_cookie();
            let fresh_token = self.authenticate_via_saml().await?;
            let retry_request = self
                .attach_jwt(self.transport.client().post(url), &fresh_token)?
                .header(ACCEPT, "application/json")
                .form(&[("lang", "zh_CN")]);
            let retry_body = self.send_and_read(retry_request).await?;
            return parse_fines(&retry_body);
        }
        first_attempt
    }

    /// Exchanges a SAML login `ticket` from `/transition?ticket=...` for an authenticated
    /// user Primo Explore JWT via `GET /tsinghuasearch/primo/samlTicket`.
    pub async fn exchange_saml_ticket(&self, ticket: &str) -> Result<String, DiscoverLibError> {
        let trimmed = ticket.trim();
        if trimmed.is_empty() {
            return Err(DiscoverLibError::SessionExpired);
        }
        let url = self.endpoint(DISCOVER_SAML_TICKET_PATH)?;
        let request = self
            .transport
            .client()
            .get(url)
            .header(ACCEPT, "application/json")
            .query(&[("ticket", trimmed)]);
        let body = self.send_and_read(request).await?;
        let token = parse_user_auth_jwt(&body)?;
        self.cache_user_jwt(&token);
        Ok(token)
    }

    /// Exchanges a legacy `pds_handle` from `/transition?pds_handle=...` for an authenticated
    /// user Primo Explore JWT via `POST /tsinghuasearch/primo/pds_handle`.
    pub async fn exchange_pds_handle(&self, pds_handle: &str) -> Result<String, DiscoverLibError> {
        let trimmed = pds_handle.trim();
        if trimmed.is_empty() {
            return Err(DiscoverLibError::SessionExpired);
        }
        let url = self.endpoint(DISCOVER_PDS_HANDLE_PATH)?;
        let request = self
            .transport
            .client()
            .post(url)
            .header(ACCEPT, "application/json")
            .form(&[("pds_handle", trimmed)]);
        let body = self.send_and_read(request).await?;
        let token = parse_user_auth_jwt(&body)?;
        self.cache_user_jwt(&token);
        Ok(token)
    }

    /// Executes the live SAML2 HTTP-POST SSO flow on `discover.lib.tsinghua.edu.cn`
    /// using the runtime's single shared [`IdentityExecutionClient`] and device
    /// `fingerprint` whenever `idp.tsinghua.edu.cn` redirects to `id.tsinghua.edu.cn`:
    /// `/samlsp/redirectLogin?service=.../transition?targetUrl=...` -> `/samlsp/user.html`
    /// (`SAMLRequest` POST) -> `idp.tsinghua.edu.cn` (Shibboleth LS probe + shared-broker
    /// `checkSingle` if needed + `SAMLResponse` POST to `/samlsp/saml/SSO`) ->
    /// `/transition?ticket=...` -> `GET /tsinghuasearch/primo/samlTicket?ticket=...`.
    pub async fn authenticate_via_saml_with_identity(
        &self,
        identity: &crate::identity_execution::IdentityExecutionClient,
        fingerprint: &str,
    ) -> Result<String, DiscoverLibError> {
        self.authenticate_via_saml_inner(Some((identity, fingerprint)))
            .await
    }

    /// Executes the SAML2 HTTP-POST SSO flow without an attached identity broker.
    ///
    /// If the flow redirects to `id.tsinghua.edu.cn`, this method fails closed
    /// with [`DiscoverLibError::SessionExpired`] instead of constructing an
    /// ad-hoc `IdentityClient` or submitting a fingerprint-less `checkSingle`.
    /// Callers owning a `CampusRuntime` must use [`Self::authenticate_via_saml_with_identity`].
    pub async fn authenticate_via_saml(&self) -> Result<String, DiscoverLibError> {
        self.authenticate_via_saml_inner(None).await
    }

    async fn authenticate_via_saml_inner(
        &self,
        sso: Option<(&crate::identity_execution::IdentityExecutionClient, &str)>,
    ) -> Result<String, DiscoverLibError> {
        let target_url = self.endpoint("/tsinghua/")?;
        let mut transition_url = self.endpoint("/transition")?;
        transition_url
            .query_pairs_mut()
            .append_pair("targetUrl", target_url.as_str());
        let mut current_url = self.endpoint(DISCOVER_SAML_LOGIN_PATH)?;
        current_url
            .query_pairs_mut()
            .append_pair("service", transition_url.as_str());

        let mut pending_post: Option<Vec<(String, String)>> = None;
        let mut submitted_check_single = false;
        let mut visited_get_urls = std::collections::HashSet::<String>::new();

        for _hop in 0..25 {
            if let Some(token) = self.try_resolve_jwt_from_url(&current_url).await? {
                return Ok(token);
            }

            let sent_post = pending_post.take();
            if sent_post.is_some() {
                // Submitting a SAML/Shibboleth form advances server-side flow state,
                // so previously visited GET URLs may legitimately be revisited.
                visited_get_urls.clear();
            } else {
                // Shibboleth's external-auth callback (`/idp/Authn/External/info?ticket=...`)
                // redirects back to the same `/idp/profile/SAML2/POST/SSO?execution=e1s2`
                // URL visited before external auth. Clear the GET-cycle set on that
                // state-advancing callback while still breaking pure GET redirect cycles.
                let path_lower = current_url.path().to_ascii_lowercase();
                if path_lower.contains("/authn/external")
                    || (path_lower.contains("/idp/")
                        && current_url
                            .query_pairs()
                            .any(|(k, _)| k.eq_ignore_ascii_case("ticket")))
                {
                    visited_get_urls.clear();
                } else if !visited_get_urls.insert(current_url.as_str().to_owned()) {
                    break;
                }
            }
            let req = if let Some(ref form_pairs) = sent_post {
                self.transport
                    .client()
                    .post(current_url.clone())
                    .form(form_pairs)
                    .build()
            } else {
                self.transport.client().get(current_url.clone()).build()
            }
            .map_err(|err| DiscoverLibError::Transport(TransportError::Request(err)))?;

            let response = match self
                .transport
                .execute_once(self.transport.client(), req)
                .await
            {
                Ok(resp) => resp,
                Err(_) => break,
            };

            let status = response.status();
            let resp_url = response.url().clone();
            if let Some(token) = self.try_resolve_jwt_from_url(&resp_url).await? {
                return Ok(token);
            }

            if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
                let Some(loc) = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                else {
                    break;
                };
                let Ok(next) = resp_url.join(loc.trim()) else {
                    break;
                };
                if let Some(token) = self.try_resolve_jwt_from_url(&next).await? {
                    return Ok(token);
                }
                if !saml_hop_allowed(&self.base_url, &next) {
                    break;
                }
                if matches!(status.as_u16(), 307 | 308) {
                    pending_post = sent_post;
                }
                current_url = next;
                continue;
            }

            if !status.is_success() {
                break;
            }

            let Ok(body) = read_response_text(response).await else {
                break;
            };
            if let Some(jwt) = extract_primo_jwt_from_html(&body) {
                self.cache_user_jwt(&jwt);
                return Ok(jwt);
            }
            if let Some((action_url, form_pairs)) = extract_saml_post_form(&resp_url, &body) {
                if saml_hop_allowed(&self.base_url, &action_url) {
                    current_url = action_url;
                    pending_post = Some(form_pairs);
                    continue;
                }
                break;
            }

            if let Some((identity, fingerprint)) = sso {
                let identity_client = identity.client();
                if resp_url.origin() == identity_client.config().base_url.origin() {
                    let idp_origin = Url::parse("https://idp.tsinghua.edu.cn").ok();
                    if !submitted_check_single {
                        match crate::api::runtime::continue_shared_sso_check_single(
                            identity,
                            status,
                            resp_url.clone(),
                            body.clone(),
                            fingerprint,
                        )
                        .await
                        {
                            Ok(Some(post_resp)) => {
                                submitted_check_single = true;
                                visited_get_urls.clear();
                                if let Some(token) =
                                    self.try_resolve_jwt_from_url(&post_resp.final_url).await?
                                {
                                    return Ok(token);
                                }
                                if let Some((action_url, form_pairs)) =
                                    extract_saml_post_form(&post_resp.final_url, post_resp.body())
                                {
                                    if saml_hop_allowed(&self.base_url, &action_url) {
                                        current_url = action_url;
                                        pending_post = Some(form_pairs);
                                        continue;
                                    }
                                }
                                let next = post_resp
                                    .redirect_location
                                    .clone()
                                    .or_else(|| {
                                        idp_origin.as_ref().and_then(|idp| {
                                            identity_client.first_static_redirect_url_for_origin(
                                                &post_resp.final_url,
                                                post_resp.body(),
                                                idp,
                                            )
                                        })
                                    })
                                    .or_else(|| {
                                        crate::webview_session::extract_html_redirect_url(
                                            &post_resp.final_url,
                                            post_resp.body(),
                                        )
                                    });
                                if let Some(next_url) = next {
                                    if saml_hop_allowed(&self.base_url, &next_url) {
                                        current_url = next_url;
                                        continue;
                                    }
                                }
                            }
                            Err(_) => {
                                submitted_check_single = true;
                            }
                            Ok(None) => {}
                        }
                    }
                    if let Some(idp) = idp_origin.as_ref() {
                        if let Some(next_url) = identity_client
                            .first_static_redirect_url_for_origin(&resp_url, &body, idp)
                        {
                            if saml_hop_allowed(&self.base_url, &next_url) {
                                current_url = next_url;
                                continue;
                            }
                        }
                    }
                }
            } else if resp_url
                .host_str()
                .is_some_and(|h| h.eq_ignore_ascii_case("id.tsinghua.edu.cn"))
            {
                // Fail closed: never construct an ad-hoc IdentityClient or submit a
                // fingerprint-less checkSingle without the runtime's shared SSO broker.
                break;
            }

            if let Some(html_next) =
                crate::webview_session::extract_html_redirect_url(&resp_url, &body)
            {
                if html_next != resp_url && saml_hop_allowed(&self.base_url, &html_next) {
                    current_url = html_next;
                    continue;
                }
            }

            break;
        }

        if let Some(token) =
            extract_primo_jwt_from_cookies(self.transport.cookie_jar(), &self.base_url)
        {
            self.set_jwt(token.clone());
            return Ok(token);
        }

        Err(DiscoverLibError::SessionExpired)
    }

    async fn try_resolve_jwt_from_url(&self, url: &Url) -> Result<Option<String>, DiscoverLibError> {
        if let Some(jwt) = extract_primo_jwt_from_url(url) {
            self.cache_user_jwt(&jwt);
            return Ok(Some(jwt));
        }
        if let Some(ticket) = extract_saml_ticket_from_url(url) {
            let jwt = self.exchange_saml_ticket(&ticket).await?;
            return Ok(Some(jwt));
        }
        if let Some(handle) = extract_pds_handle_from_url(url) {
            let jwt = self.exchange_pds_handle(&handle).await?;
            return Ok(Some(jwt));
        }
        Ok(None)
    }

    fn cache_user_jwt(&self, token: &str) {
        let cleaned = token.trim().trim_matches('"');
        if cleaned.is_empty() {
            return;
        }
        self.set_jwt(cleaned.to_owned());
        let cookie_str = if self.base_url.scheme().eq_ignore_ascii_case("https") {
            format!("primoExploreJwt={cleaned}; Path=/; Secure")
        } else {
            format!("primoExploreJwt={cleaned}; Path=/")
        };
        self.transport
            .cookie_jar()
            .add_cookie_str(&cookie_str, &self.base_url);
    }

    fn clear_user_jwt_cookie(&self) {
        self.clear_jwt();
        self.transport
            .cookie_jar()
            .add_cookie_str("primoExploreJwt=; Path=/; Max-Age=0", &self.base_url);
    }

    async fn require_user_jwt(&self) -> Result<String, DiscoverLibError> {
        if let Some(token) = self.jwt() {
            return Ok(token);
        }
        if let Some(token) =
            extract_primo_jwt_from_cookies(self.transport.cookie_jar(), &self.base_url)
        {
            self.set_jwt(token.clone());
            return Ok(token);
        }
        self.authenticate_via_saml().await
    }

    fn endpoint(&self, path: &str) -> Result<Url, DiscoverLibError> {
        self.base_url
            .join(path)
            .map_err(|err| DiscoverLibError::InvalidBaseUrl(err.to_string()))
    }

    fn attach_jwt(
        &self,
        builder: reqwest::RequestBuilder,
        token: &str,
    ) -> Result<reqwest::RequestBuilder, DiscoverLibError> {
        let header_name = HeaderName::from_static("primoauthorization");
        let header_value = HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| DiscoverLibError::InvalidInput("JWT contains invalid header characters"))?;
        Ok(builder.header(header_name, header_value))
    }

    async fn send_and_read(
        &self,
        builder: reqwest::RequestBuilder,
    ) -> Result<String, DiscoverLibError> {
        let response = self
            .transport
            .send(builder)
            .await
            .map_err(|err| DiscoverLibError::Transport(TransportError::Request(err)))?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_loc = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|loc| final_url.join(loc.trim()).ok());
        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_discover_login_url(&final_url)
            || redirect_loc
                .as_ref()
                .is_some_and(looks_like_discover_login_url)
        {
            return Err(DiscoverLibError::SessionExpired);
        }
        let body = read_response_text(response).await?;
        if looks_like_html_body(&body) {
            return Err(DiscoverLibError::SessionExpired);
        }
        if status != StatusCode::OK {
            return Err(DiscoverLibError::HttpStatus { status });
        }
        Ok(body)
    }

    /// Sends an unauthenticated GET request expecting an HTML response (e.g. Alma's
    /// public `getit` OpenURL resolver). Never treats normal HTML bodies as
    /// `SessionExpired`, and retries once with a clean cookie-less client if the
    /// shared transport hits a stale-session redirect or 401/403.
    async fn send_and_read_public_html(&self, url: &Url) -> Result<String, DiscoverLibError> {
        let request = self
            .transport
            .client()
            .get(url.clone())
            .header(ACCEPT, "text/html,application/xhtml+xml");
        let response = self
            .transport
            .send(request)
            .await
            .map_err(|err| DiscoverLibError::Transport(TransportError::Request(err)))?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_loc = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|loc| final_url.join(loc.trim()).ok());
        let needs_clean_retry = status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_discover_login_url(&final_url)
            || redirect_loc
                .as_ref()
                .is_some_and(looks_like_discover_login_url);
        let response = if needs_clean_retry {
            let clean_client = reqwest::Client::builder()
                .user_agent(DEFAULT_USER_AGENT)
                .timeout(DEFAULT_TIMEOUT)
                .build()
                .map_err(|err| DiscoverLibError::Transport(TransportError::Request(err)))?;
            clean_client
                .get(url.clone())
                .header(ACCEPT, "text/html,application/xhtml+xml")
                .send()
                .await
                .map_err(|err| DiscoverLibError::Transport(TransportError::Request(err)))?
        } else {
            response
        };
        let final_status = response.status();
        if final_status != StatusCode::OK {
            return Err(DiscoverLibError::HttpStatus {
                status: final_status,
            });
        }
        read_response_text(response).await
    }
}

/// Formats a user keyword into Primo's `any,contains,"..."` search expression,
/// leaving expressions that already start with an explicit Primo field operator intact.
pub fn format_primo_search_expr(keyword: &str) -> String {
    let trimmed = keyword.trim();
    if trimmed.starts_with("any,")
        || trimmed.starts_with("title,")
        || trimmed.starts_with("creator,")
        || trimmed.starts_with("sub,")
        || trimmed.starts_with("isbn,")
        || trimmed.starts_with("issn,")
    {
        return trimmed.to_owned();
    }
    let sanitized = trimmed.replace('"', " ");
    format!("any,contains,\"{sanitized}\"")
}

/// Returns `true` when `token` looks like a compact three-segment JWT (`header.payload.sig`).
pub fn is_compact_jwt(token: &str) -> bool {
    let cleaned = token.trim().trim_matches('"');
    if cleaned.len() < 16 || cleaned.len() > 8192 {
        return false;
    }
    let mut parts = cleaned.split('.');
    let Some(h) = parts.next() else { return false; };
    let Some(p) = parts.next() else { return false; };
    let Some(s) = parts.next() else { return false; };
    if parts.next().is_some() || h.is_empty() || p.is_empty() || s.is_empty() {
        return false;
    }
    [h, p, s].iter().all(|seg| {
        seg.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'='))
    })
}

/// Extracts a Primo Explore JWT from URL query parameters or hash-fragment query parameters
/// (e.g., `?jwt=...`, `?primoExploreJwt=...`, `#/tsinghua?jwt=...`).
pub fn extract_primo_jwt_from_url(url: &Url) -> Option<String> {
    const KEYS: &[&str] = &["primoExploreJwt", "primo_jwt", "jwt", "token", "auth_token"];
    for (k, v) in url.query_pairs() {
        if KEYS.iter().any(|key| k.eq_ignore_ascii_case(key)) && is_compact_jwt(&v) {
            return Some(v.trim().to_owned());
        }
    }
    if let Some(frag) = url.fragment() {
        if let Some((_, query_part)) = frag.split_once('?') {
            for pair in query_part.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if KEYS.iter().any(|key| k.eq_ignore_ascii_case(key)) && is_compact_jwt(v) {
                        return Some(v.trim().to_owned());
                    }
                }
            }
        }
    }
    None
}

/// Extracts a Primo Explore JWT from an HTML/JS response body (e.g. inline
/// `primoExploreJwt`, `localStorage.setItem`, or redirect URL).
pub fn extract_primo_jwt_from_html(body: &str) -> Option<String> {
    let lower = body.to_ascii_lowercase();
    for needle in [
        "primoexplorejwt=",
        r#"primoexplorejwt":""#,
        r#"primoexplorejwt": ""#,
        "primoexplorejwt','",
        "primoexplorejwt', '",
        r#""jwt":""#,
        r#""jwt": ""#,
        "?jwt=",
        "&jwt=",
    ] {
        let mut offset = 0;
        while let Some(pos) = lower[offset..].find(needle) {
            let start = offset + pos + needle.len();
            if start < body.len() {
                let candidate: String = body[start..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '='))
                    .collect();
                if is_compact_jwt(&candidate) {
                    return Some(candidate);
                }
            }
            offset = start;
        }
    }
    None
}

/// Extracts an unexpired Primo Explore JWT cookie from the shared cookie jar.
pub fn extract_primo_jwt_from_cookies(
    jar: &crate::transport::CampusCookieStore,
    base_url: &Url,
) -> Option<String> {
    jar.with_cookie_store(|store| {
        store
            .iter_unexpired()
            .filter(|c| c.domain.matches(base_url))
            .find(|c| {
                let name = c.name();
                name.eq_ignore_ascii_case("primoExploreJwt")
                    || name.eq_ignore_ascii_case("primo_jwt")
                    || name.eq_ignore_ascii_case("jwt")
            })
            .map(|c| c.value().trim().trim_matches('"').to_owned())
            .filter(|v| !v.is_empty())
    })
    .ok()
    .flatten()
}

/// Extracts a SAML login `ticket` from a `/transition?ticket=...` (or hash-fragment) URL.
pub fn extract_saml_ticket_from_url(url: &Url) -> Option<String> {
    let path = url.path().to_ascii_lowercase();
    if !path.contains("transition") {
        return None;
    }
    for (k, v) in url.query_pairs() {
        if k.eq_ignore_ascii_case("ticket") {
            let cleaned = v.trim();
            if !cleaned.is_empty() && cleaned.len() <= 512 {
                return Some(cleaned.to_owned());
            }
        }
    }
    if let Some(frag) = url.fragment() {
        if let Some((_, query_part)) = frag.split_once('?') {
            for pair in query_part.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k.eq_ignore_ascii_case("ticket") {
                        let cleaned = v.trim();
                        if !cleaned.is_empty() && cleaned.len() <= 512 {
                            return Some(cleaned.to_owned());
                        }
                    }
                }
            }
        }
    }
    None
}

/// Extracts a legacy `pds_handle` query parameter from a `/transition?pds_handle=...` URL.
pub fn extract_pds_handle_from_url(url: &Url) -> Option<String> {
    for (k, v) in url.query_pairs() {
        if k.eq_ignore_ascii_case("pds_handle") {
            let cleaned = v.trim();
            if !cleaned.is_empty() && cleaned.len() <= 512 {
                return Some(cleaned.to_owned());
            }
        }
    }
    if let Some(frag) = url.fragment() {
        if let Some((_, query_part)) = frag.split_once('?') {
            for pair in query_part.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k.eq_ignore_ascii_case("pds_handle") {
                        let cleaned = v.trim();
                        if !cleaned.is_empty() && cleaned.len() <= 512 {
                            return Some(cleaned.to_owned());
                        }
                    }
                }
            }
        }
    }
    None
}

fn saml_hop_allowed(base_url: &Url, target: &Url) -> bool {
    let Some(target_host) = target.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    if target_host == "tsinghua.edu.cn" || target_host.ends_with(".tsinghua.edu.cn") {
        return true;
    }
    base_url
        .host_str()
        .is_some_and(|base_host| base_host.eq_ignore_ascii_case(&target_host))
}

/// Extracts an auto-submitted SAML2 / Shibboleth HTML `<form>` (`SAMLRequest`,
/// `SAMLResponse`, or `shib_idp_ls_supported`) and its input fields.
pub fn extract_saml_post_form(base_url: &Url, html: &str) -> Option<(Url, Vec<(String, String)>)> {
    if !html.contains("SAMLRequest")
        && !html.contains("SAMLResponse")
        && !html.contains("shib_idp_ls_supported")
    {
        return None;
    }
    let doc = scraper::Html::parse_document(html);
    let form_sel = scraper::Selector::parse("form").ok()?;
    let input_sel = scraper::Selector::parse("input").ok()?;
    for form in doc.select(&form_sel) {
        let mut pairs = Vec::new();
        let mut has_target = false;
        for inp in form.select(&input_sel) {
            if let Some(name) = inp.value().attr("name") {
                let val = inp.value().attr("value").unwrap_or("").to_owned();
                if ((name == "SAMLRequest" || name == "SAMLResponse") && !val.is_empty())
                    || name == "shib_idp_ls_supported"
                {
                    has_target = true;
                }
                pairs.push((name.to_owned(), val));
            }
        }
        if has_target {
            let action_raw = form.value().attr("action").unwrap_or("").trim();
            if action_raw.is_empty() {
                continue;
            }
            let action_url = Url::parse(action_raw)
                .or_else(|_| base_url.join(action_raw))
                .ok()?;
            return Some((action_url, pairs));
        }
    }
    None
}

/// Parses an authenticated user JWT from `/tsinghuasearch/primo/samlTicket` or
/// `/tsinghuasearch/primo/pds_handle` (`{"code":200,"data":{"returnflag":true,"jwt":"..."}}`).
pub fn parse_user_auth_jwt(body: &str) -> Result<String, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    if let Some(raw) = data.as_str() {
        let cleaned = raw.trim().trim_matches('"').trim();
        if is_compact_jwt(cleaned) {
            return Ok(cleaned.to_owned());
        }
    }
    let obj = data.as_object().ok_or_else(|| {
        DiscoverLibError::Parse("user auth payload data is not an object".to_owned())
    })?;
    if obj
        .get("returnflag")
        .and_then(Value::as_bool)
        .is_some_and(|ok| !ok)
    {
        return Err(DiscoverLibError::SessionExpired);
    }
    let jwt = str_field(obj, "jwt")
        .or_else(|| str_field(obj, "primoExploreJwt"))
        .or_else(|| str_field(obj, "token"))
        .ok_or(DiscoverLibError::SessionExpired)?;
    let cleaned = jwt.trim().trim_matches('"').trim();
    if !is_compact_jwt(cleaned) {
        return Err(DiscoverLibError::Parse(
            "user auth payload jwt is not a compact three-segment JWT".to_owned(),
        ));
    }
    Ok(cleaned.to_owned())
}

fn looks_like_discover_login_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    host == "id.tsinghua.edu.cn"
        || path.contains("/do/off/ui/auth/login")
        || path.contains("/shibboleth")
        || path.ends_with("/login")
}

fn looks_like_html_body(body: &str) -> bool {
    let trimmed = body.trim_start();
    trimmed.starts_with("<!DOCTYPE")
        || trimmed.starts_with("<!doctype")
        || trimmed.starts_with("<html")
        || trimmed.starts_with("<HTML")
}

/// Parses the guest JWT from `POST /tsinghuasearch/primo/jwt`.
pub fn parse_guest_jwt(body: &str) -> Result<String, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let raw = data
        .as_str()
        .ok_or_else(|| DiscoverLibError::Parse("jwt envelope data is not a string".to_owned()))?;
    let cleaned = raw.trim().trim_matches('"').trim();
    if cleaned.is_empty() || cleaned.split('.').count() != 3 {
        return Err(DiscoverLibError::Parse(
            "jwt payload is not a compact three-segment JWT".to_owned(),
        ));
    }
    Ok(cleaned.to_owned())
}

/// Parses available search scopes from `GET /tsinghuasearch/primo/scopes`.
pub fn parse_scopes(body: &str) -> Result<Vec<DiscoverScope>, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let arr = data
        .as_array()
        .ok_or_else(|| DiscoverLibError::Parse("scopes data is not an array".to_owned()))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or_else(|| DiscoverLibError::Parse("scope entry is not an object".to_owned()))?;
        let scope_id = str_field(obj, "scope-id")
            .or_else(|| str_field(obj, "scopeId"))
            .ok_or_else(|| DiscoverLibError::Parse("scope entry missing scope-id".to_owned()))?;
        let label = default_scope_label(&scope_id).map(str::to_owned);
        out.push(DiscoverScope {
            scope_id,
            tab: str_field(obj, "tab").unwrap_or_default(),
            types: str_field(obj, "types").unwrap_or_default(),
            locations: str_field(obj, "locations").unwrap_or_default(),
            label,
        });
    }
    Ok(out)
}

/// Parses a catalog search page from `POST /tsinghuasearch/primo/listData`.
pub fn parse_search_page(
    body: &str,
    query: &str,
    options: &DiscoverSearchOptions,
) -> Result<DiscoverSearchPage, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let obj = data
        .as_object()
        .ok_or_else(|| DiscoverLibError::Parse("listData payload is not an object".to_owned()))?;
    let info = obj.get("info").and_then(Value::as_object);
    let total = info
        .and_then(|m| value_to_u64(m.get("total")))
        .unwrap_or(0);
    let first = info.and_then(|m| value_to_u64(m.get("first")));
    let last = info.and_then(|m| value_to_u64(m.get("last")));

    let docs = obj
        .get("docs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut hits = Vec::with_capacity(docs.len());
    for doc in docs {
        if let Some(hit) = parse_book_hit(doc) {
            hits.push(hit);
        }
    }

    Ok(DiscoverSearchPage {
        query: query.to_owned(),
        scope: options.scope.clone(),
        offset: options.offset,
        page_size: options.page_size,
        total,
        first,
        last,
        hits,
    })
}

fn parse_book_hit(doc: &Value) -> Option<DiscoverBookHit> {
    let doc_obj = doc.as_object()?;
    let pnx = doc_obj.get("pnx").and_then(Value::as_object)?;
    let control = pnx.get("control").and_then(Value::as_object);
    let display = pnx.get("display").and_then(Value::as_object);
    let addata = pnx.get("addata").and_then(Value::as_object);
    let delivery = doc_obj.get("delivery").and_then(Value::as_object);

    let record_id = control
        .and_then(|c| first_string_in_array(c, "recordid"))
        .or_else(|| str_field(doc_obj, "@id"))?;
    let title = display
        .and_then(|d| first_string_in_array(d, "title"))
        .unwrap_or_default();

    let creators = display
        .map(|d| string_vec_field(d, "creator"))
        .unwrap_or_default();
    let contributors = display
        .map(|d| string_vec_field(d, "contributor"))
        .unwrap_or_default();
    let publisher = display.and_then(|d| first_string_in_array(d, "publisher"));
    let creation_date = display
        .and_then(|d| first_string_in_array(d, "creationdate"))
        .or_else(|| addata.and_then(|a| first_string_in_array(a, "date")));
    let resource_type = display.and_then(|d| first_string_in_array(d, "type"));
    let edition = display.and_then(|d| first_string_in_array(d, "edition"));
    let language = display.and_then(|d| first_string_in_array(d, "language"));
    let isbns = addata
        .map(|a| string_vec_field(a, "isbn"))
        .unwrap_or_default();
    let issns = addata
        .map(|a| string_vec_field(a, "issn"))
        .unwrap_or_default();

    let availability = delivery
        .map(|d| string_vec_field(d, "availability"))
        .unwrap_or_default();
    let delivery_categories = delivery
        .map(|d| string_vec_field(d, "deliveryCategory"))
        .unwrap_or_default();
    let context = str_field(doc_obj, "context").unwrap_or_default();
    let is_remote_cdi = context.eq_ignore_ascii_case("PC")
        || record_id.starts_with("TN_")
        || record_id.to_ascii_lowercase().starts_with("cdi_");
    let pnx_links = pnx.get("links").and_then(Value::as_object);
    let online_links = extract_online_links(pnx_links, delivery);
    let online_url = online_links.first().map(|l| l.url.clone());
    let online_access = online_url.is_some()
        || delivery_categories.iter().any(|c| {
            let lower = c.to_ascii_lowercase();
            lower.contains("alma-e") || lower.contains("remote") || lower.contains("online")
        })
        || availability.iter().any(|a| {
            let lower = a.to_ascii_lowercase();
            lower.contains("fulltext") || lower.contains("online")
        });
    let detail_url = build_discover_detail_url(&record_id, &context);
    let mms_id = delivery
        .and_then(|d| str_field(d, "almaOpenurl"))
        .and_then(|u| extract_mms_id_from_str(&u))
        .or_else(|| {
            control.and_then(|c| {
                let mut candidates = Vec::new();
                if !is_remote_cdi {
                    candidates.extend(string_vec_field(c, "sourcerecordid"));
                }
                candidates.extend(string_vec_field(c, "almaid"));
                pick_preferred_mms_id(&candidates)
            })
        })
        .or_else(|| {
            if is_remote_cdi {
                None
            } else {
                normalize_mms_id(&record_id)
            }
        });
    let getit_url = mms_id.as_deref().map(build_alma_getit_url);

    let mut holdings = Vec::new();
    if let Some(raw_holdings) = delivery
        .and_then(|d| d.get("holding"))
        .and_then(Value::as_array)
    {
        for raw in raw_holdings {
            if let Some(h) = parse_holding_object(raw) {
                holdings.push(h);
            }
        }
    }
    if holdings.is_empty() {
        if let Some(avail_libs) = display.map(|d| string_vec_field(d, "availlibrary")) {
            for raw in avail_libs {
                if let Some(h) = parse_availlibrary_subfield(&raw) {
                    holdings.push(h);
                }
            }
        }
    }

    let best = delivery
        .and_then(|d| d.get("bestlocation"))
        .and_then(parse_holding_object);

    let call_number = best
        .as_ref()
        .map(|b| b.call_number.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            holdings
                .iter()
                .find(|h| !h.call_number.is_empty())
                .map(|h| h.call_number.clone())
        });

    let location = best
        .as_ref()
        .map(format_holding_location)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            holdings
                .iter()
                .map(format_holding_location)
                .find(|s| !s.is_empty())
        });

    Some(DiscoverBookHit {
        record_id,
        mms_id,
        getit_url,
        online_access,
        online_url,
        online_links,
        detail_url,
        title,
        creators,
        contributors,
        publisher,
        creation_date,
        resource_type,
        edition,
        language,
        isbns,
        issns,
        availability,
        call_number,
        location,
        holdings,
    })
}

fn build_discover_detail_url(record_id: &str, context: &str) -> Option<String> {
    let trimmed = record_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let ctx = if !context.trim().is_empty() {
        context.trim()
    } else if trimmed.starts_with("TN_") || trimmed.to_ascii_lowercase().starts_with("cdi_") {
        "PC"
    } else {
        "L"
    };
    let mut url = Url::parse("https://discover.lib.tsinghua.edu.cn/primo-explore/fulldisplay").ok()?;
    url.query_pairs_mut()
        .append_pair("docid", trimmed)
        .append_pair("context", ctx)
        .append_pair("vid", "86THU")
        .append_pair("lang", "zh_CN");
    Some(url.into())
}

fn sanitize_online_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }
    if trimmed.starts_with("http://1.1.1.1") || trimmed.starts_with("https://1.1.1.1") {
        return None;
    }
    let cleaned = trimmed
        .replace("&user_ip={{userIp}}", "")
        .replace("user_ip={{userIp}}&", "")
        .replace("?user_ip={{userIp}}", "");
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn clean_primo_link_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let stripped = trimmed
        .strip_prefix("View_record_in_")
        .or_else(|| trimmed.strip_prefix("view_record_in_"))
        .unwrap_or(trimmed);
    let normalized = stripped.replace('_', " ").trim().to_owned();
    if normalized.is_empty() {
        String::new()
    } else {
        normalized
    }
}

fn parse_primo_linktorsrc_subfield(raw: &str) -> Option<DiscoverOnlineLink> {
    let mut url = None::<String>;
    let mut provider = None::<String>;
    let mut display_label = None::<String>;
    for part in raw.split("$$") {
        if part.len() < 2 {
            continue;
        }
        let code = part.as_bytes()[0] as char;
        let value = part[1..].trim();
        if value.is_empty() {
            continue;
        }
        match code {
            'U' => {
                if url.is_none() {
                    url = sanitize_online_url(value);
                }
            }
            'G' => {
                if provider.is_none() {
                    let clean = clean_primo_link_label(value);
                    if !clean.is_empty() {
                        provider = Some(clean);
                    }
                }
            }
            'E' => {
                if display_label.is_none() {
                    let clean = clean_primo_link_label(value);
                    if !clean.is_empty() {
                        display_label = Some(clean);
                    }
                }
            }
            _ => {}
        }
    }
    let url = url?;
    let label = provider
        .or(display_label)
        .unwrap_or_else(|| "在线访问原文".to_owned());
    Some(DiscoverOnlineLink { label, url })
}

fn push_unique_online_link(out: &mut Vec<DiscoverOnlineLink>, label: String, raw_url: &str) {
    if let Some(url) = sanitize_online_url(raw_url) {
        if !out.iter().any(|existing| existing.url == url) {
            let final_label = if label.trim().is_empty() {
                "在线访问全文".to_owned()
            } else {
                label.trim().to_owned()
            };
            out.push(DiscoverOnlineLink {
                label: final_label,
                url,
            });
        }
    }
}

fn extract_online_links(
    pnx_links: Option<&serde_json::Map<String, Value>>,
    delivery: Option<&serde_json::Map<String, Value>>,
) -> Vec<DiscoverOnlineLink> {
    let mut out: Vec<DiscoverOnlineLink> = Vec::new();

    // 1. Direct publisher / database links from pnx.links.linktorsrc & addlink.
    if let Some(links) = pnx_links {
        for key in ["linktorsrc", "addlink"] {
            for raw in string_vec_field(links, key) {
                if let Some(parsed) = parse_primo_linktorsrc_subfield(&raw) {
                    push_unique_online_link(&mut out, parsed.label, &parsed.url);
                }
            }
        }
    }

    // 2. Direct links from delivery.link (linkType containing linktorsrc/addlink).
    if let Some(deliv) = delivery {
        if let Some(links) = deliv.get("link").and_then(Value::as_array) {
            for entry in links.iter().filter_map(Value::as_object) {
                let link_type = str_field(entry, "linkType")
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !(link_type.contains("linktorsrc") || link_type.contains("addlink")) {
                    continue;
                }
                let Some(link_url) = str_field(entry, "linkURL") else {
                    continue;
                };
                let raw_label = str_field(entry, "displayLabel")
                    .or_else(|| str_field(entry, "hyperlinkText"))
                    .unwrap_or_default();
                let label = if raw_label.contains("$$") {
                    parse_primo_linktorsrc_subfield(&format!("$$U{link_url}{raw_label}"))
                        .map(|p| p.label)
                        .unwrap_or_else(|| "在线访问原文".to_owned())
                } else {
                    let clean = clean_primo_link_label(&raw_label);
                    if clean.is_empty() {
                        "在线访问原文".to_owned()
                    } else {
                        clean
                    }
                };
                push_unique_online_link(&mut out, label, &link_url);
            }
        }

        // 3. Direct / single-service URLs from delivery.availabilityLinksUrl.
        for raw_url in string_vec_field(deliv, "availabilityLinksUrl") {
            let label = if out.is_empty() {
                "在线访问全文".to_owned()
            } else {
                "水木在线获取（Alma）".to_owned()
            };
            push_unique_online_link(&mut out, label, &raw_url);
        }

        // 4. Online resolver links from delivery.GetIt1 (isLinktoOnline == true).
        if let Some(getit1) = deliv.get("GetIt1").and_then(Value::as_array) {
            for group in getit1.iter().filter_map(Value::as_object) {
                let Some(links) = group.get("links").and_then(Value::as_array) else {
                    continue;
                };
                for link_obj in links.iter().filter_map(Value::as_object) {
                    let is_online = link_obj
                        .get("isLinktoOnline")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if !is_online {
                        continue;
                    }
                    let Some(link_url) = str_field(link_obj, "link") else {
                        continue;
                    };
                    let label = if out.is_empty() {
                        "在线访问全文".to_owned()
                    } else {
                        "查看全部在线资源（Alma）".to_owned()
                    };
                    push_unique_online_link(&mut out, label, &link_url);
                }
            }
        }
    }

    out
}

fn parse_holding_object(value: &Value) -> Option<DiscoverHolding> {
    let obj = value.as_object()?;
    let main_location = str_field(obj, "mainLocation").unwrap_or_default();
    let sub_location = str_field(obj, "subLocation").unwrap_or_default();
    let sub_location_code = str_field(obj, "subLocationCode").unwrap_or_default();
    let library_code = str_field(obj, "libraryCode").unwrap_or_default();
    let call_number = clean_call_number(&str_field(obj, "callNumber").unwrap_or_default());
    let availability_status = str_field(obj, "availabilityStatus").unwrap_or_default();
    if main_location.is_empty()
        && sub_location.is_empty()
        && library_code.is_empty()
        && call_number.is_empty()
    {
        return None;
    }
    let library_name = default_library_label(&library_code, &main_location).map(str::to_owned);
    Some(DiscoverHolding {
        library_code,
        library_name,
        main_location,
        sub_location,
        sub_location_code,
        sub_location_name: None,
        call_number,
        availability_status,
    })
}

/// Parses Primo's `$$I...$$L...$$1...$$2(callNumber)$$Sstatus` encoded `availlibrary` string.
fn parse_availlibrary_subfield(raw: &str) -> Option<DiscoverHolding> {
    let mut library_code = String::new();
    let mut main_location = String::new();
    let mut sub_location = String::new();
    let mut sub_location_code = String::new();
    let mut call_number = String::new();
    let mut availability_status = String::new();

    for part in raw.split("$$").skip(1) {
        let mut chars = part.chars();
        let Some(code) = chars.next() else { continue };
        let val = chars.as_str().trim();
        match code {
            'L' => library_code = val.to_owned(),
            'Y' => main_location = val.to_owned(),
            '1' => sub_location = val.to_owned(),
            'Z' => sub_location_code = val.to_owned(),
            '2' => call_number = clean_call_number(val),
            'S' => availability_status = val.to_owned(),
            _ => {}
        }
    }

    if library_code.is_empty() && main_location.is_empty() && call_number.is_empty() {
        return None;
    }
    let library_name = default_library_label(&library_code, &main_location).map(str::to_owned);
    Some(DiscoverHolding {
        library_code,
        library_name,
        main_location,
        sub_location,
        sub_location_code,
        sub_location_name: None,
        call_number,
        availability_status,
    })
}

fn format_holding_location(h: &DiscoverHolding) -> String {
    if let Some(sub_name) = h.sub_location_name.as_deref().filter(|s| !s.trim().is_empty()) {
        return sub_name.trim().to_owned();
    }
    let main = h
        .library_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(h.main_location.as_str());
    match (main.is_empty(), h.sub_location.is_empty()) {
        (false, false) => format!("{main} / {}", h.sub_location),
        (false, true) => main.to_owned(),
        (true, false) => h.sub_location.clone(),
        (true, true) => h.library_code.clone(),
    }
}

fn global_translations_cache() -> &'static RwLock<Option<BTreeMap<String, String>>> {
    static CACHE: std::sync::OnceLock<RwLock<Option<BTreeMap<String, String>>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
}

fn default_scope_label(scope_id: &str) -> Option<&'static str> {
    match scope_id.trim() {
        "default_scope" => Some("清华馆藏"),
        "print_scope" => Some("纸本馆藏"),
        "online_scope" => Some("电子资源"),
        "thumain_scope" => Some("主馆"),
        "thuhum_scope" => Some("文科馆"),
        "thuother_scope" => Some("专业分馆"),
        "thu_guji" => Some("古籍特藏"),
        _ => None,
    }
}

fn default_library_label(library_code: &str, main_location: &str) -> Option<&'static str> {
    let key = if !main_location.trim().is_empty() {
        main_location.trim()
    } else {
        library_code.trim()
    };
    match key {
        "THUMAIN" | "86THU_THUMAIN" => Some("主馆"),
        "THURMT" | "86THU_THURMT" => Some("昌平远程书库"),
        "THUHUM" | "86THU_THUHUM" => Some("文科馆"),
        "THUFIN" | "86THU_THUFIN" => Some("金融馆"),
        "THULAW" | "86THU_THULAW" => Some("法律馆"),
        "THUART" | "86THU_THUART" => Some("美术馆"),
        "THUECON" | "86THU_THUECON" => Some("经管馆"),
        "THUARCH" | "86THU_THUARCH" => Some("建筑馆"),
        _ => None,
    }
}

/// Parses `POST /tsinghuasearch/primo/translations` retaining only `86THU.*` and
/// `thu.scopes.option.*` localization entries.
pub fn parse_translations(body: &str) -> Result<BTreeMap<String, String>, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let obj = data.as_object().ok_or_else(|| {
        DiscoverLibError::Parse("translations payload is not an object".to_owned())
    })?;
    let mut map = BTreeMap::new();
    for (k, v) in obj {
        if k.starts_with("86THU.library.")
            || k.starts_with("86THU.collection.")
            || k.starts_with("thu.scopes.option.")
        {
            if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                map.insert(k.clone(), s.to_owned());
            }
        }
    }
    Ok(map)
}

pub fn apply_translations_to_scopes(
    scopes: &mut [DiscoverScope],
    translations: &BTreeMap<String, String>,
) {
    for scope in scopes {
        let key = format!("thu.scopes.option.{}", scope.scope_id);
        if let Some(label) = translations.get(&key) {
            scope.label = Some(label.clone());
        } else if scope.label.is_none() {
            scope.label = default_scope_label(&scope.scope_id).map(str::to_owned);
        }
    }
}

pub fn apply_translations_to_search_page(
    page: &mut DiscoverSearchPage,
    translations: &BTreeMap<String, String>,
) {
    for hit in &mut page.hits {
        for h in &mut hit.holdings {
            if !h.library_code.is_empty() {
                let lib_key = format!("86THU.library.{}", h.library_code);
                if let Some(name) = translations.get(&lib_key) {
                    h.library_name = Some(name.clone());
                }
            }
            let sub_code = if !h.sub_location_code.is_empty() {
                h.sub_location_code.as_str()
            } else {
                h.sub_location.as_str()
            };
            if !sub_code.is_empty() {
                let col_key = format!("86THU.collection.{sub_code}");
                if let Some(name) = translations.get(&col_key) {
                    h.sub_location_name = Some(name.clone());
                }
            }
        }
        if let Some(first_loc) = hit
            .holdings
            .iter()
            .map(format_holding_location)
            .find(|s| !s.is_empty())
        {
            hit.location = Some(first_loc);
        }
    }
}

fn pick_preferred_mms_id(candidates: &[String]) -> Option<String> {
    let mut fallback: Option<String> = None;
    for raw in candidates {
        if let Some(id) = normalize_mms_id(raw) {
            // In Tsinghua Alma, `21...` identifies physical inventory entities while `51...`
            // identifies electronic portfolios. Prefer physical holdings for dedup records.
            if id.starts_with("21") {
                return Some(id);
            }
            if fallback.is_none() {
                fallback = Some(id);
            }
        }
    }
    fallback
}

fn normalize_mms_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    for prefix in ["86THU_ALMA_CN", "alma", "ALMA"] {
        if let Some(stripped) = trimmed.strip_prefix(prefix) {
            let digits: String = stripped.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.len() >= 8 {
                return Some(digits);
            }
        }
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) && trimmed.len() >= 8 {
        return Some(trimmed.to_owned());
    }
    extract_mms_id_from_str(trimmed)
}

fn extract_mms_id_from_str(raw: &str) -> Option<String> {
    for marker in [
        "86THU_INST:",
        "86THU_ALMA_CN",
        "rft.mms_id=",
        "mmsId=",
        "$$V",
        "alma",
        "ALMA",
    ] {
        if let Some(pos) = raw.find(marker) {
            let rest = &raw[pos + marker.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.len() >= 8 {
                return Some(digits);
            }
        }
    }
    None
}

pub fn build_alma_getit_url(mms_id: &str) -> String {
    format!(
        "{ALMA_OPENURL_BASE}?ctx_enc=info:ofi/enc:UTF-8&ctx_id=10_1&ctx_ver=Z39.88-2004&url_ctx_fmt=info:ofi/fmt:kev:mtx:ctx&url_ver=Z39.88-2004&rfr_id=info:sid/primo.exlibrisgroup.com-86THU_ALMA_CN&rft_dat=ie=86THU_INST:{mms_id},language=chi,view=86THU&svc_dat=getit&req.skin=86THU_LCL2"
    )
}

fn strip_html_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn extract_element_by_class(html: &str, class_needle: &str, closing_tag: &str) -> String {
    let Some(class_pos) = html.find(class_needle) else {
        return String::new();
    };
    let after_class = &html[class_pos..];
    let Some(gt_rel) = after_class.find('>') else {
        return String::new();
    };
    let content_start = &after_class[gt_rel + 1..];
    let Some(end_rel) = content_start.find(closing_tag) else {
        return String::new();
    };
    strip_html_tags(&content_start[..end_rel])
}

fn extract_span_by_class(row_html: &str, class_needle: &str) -> String {
    extract_element_by_class(row_html, class_needle, "</span>")
}

fn extract_hidden_input_u32(html: &str, id_needle: &str) -> Option<u32> {
    let id_pattern = format!("id=\"{id_needle}\"");
    let pos = html.find(&id_pattern)?;
    let after = &html[pos..];
    let tag_end = after.find('>')?;
    let tag = &after[..tag_end];
    let val_pos = tag.find("value=\"")?;
    let val_rest = &tag[val_pos + 7..];
    let val_end = val_rest.find('"')?;
    val_rest[..val_end].trim().parse::<u32>().ok()
}

fn is_item_status_available(status: &str) -> bool {
    let trimmed = status.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.contains("外借")
        || trimmed.contains("借出")
        || trimmed.contains("不可")
        || trimmed.contains("丢失")
        || trimmed.contains("装订")
        || trimmed.contains("加工")
        || lower.contains("on loan")
        || lower.contains("not available")
        || lower.contains("checked out")
        || lower.contains("missing")
    {
        return false;
    }
    trimmed.contains("在架")
        || trimmed.contains("可借")
        || trimmed.contains("在馆")
        || lower.contains("item in place")
        || lower.contains("available")
}

fn parse_availability_counts(availability_text: &str) -> (Option<u32>, Option<u32>, Option<u32>) {
    let available_copies = parse_number_before(availability_text, &["本在架", "available"]);
    // Match total copies from the first segment before the comma so we don't confuse "1 本在架" with total "1 本".
    let first_seg = availability_text
        .split([',', '，'])
        .next()
        .unwrap_or(availability_text);
    let total_copies =
        parse_number_before(first_seg, &["本", "copies", "copy"]).or(available_copies);
    let requests_count =
        parse_number_before(availability_text, &["个请求", "requests", "request"]);
    (total_copies, available_copies, requests_count)
}

fn extract_locate_map_url(row_html: &str) -> Option<String> {
    let pos = row_html.find("class=\"locate\"")?;
    let after = &row_html[pos..];
    let close = after.find('>')?;
    let tag = &after[..close];
    let href_pos = tag.find("href=\"")?;
    let href_rest = &tag[href_pos + 6..];
    let href_end = href_rest.find('"')?;
    let url = href_rest[..href_end].replace("&amp;", "&");
    if url.trim().is_empty() {
        None
    } else {
        Some(url.trim().to_owned())
    }
}

fn parse_number_before(text: &str, suffixes: &[&str]) -> Option<u32> {
    for suffix in suffixes {
        if let Some(pos) = text.find(suffix) {
            let prefix = text[..pos].trim_end();
            let digits_rev: String = prefix
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits_rev.is_empty() {
                let digits: String = digits_rev.chars().rev().collect();
                if let Ok(n) = digits.parse::<u32>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

/// Parses Alma's `TABLE_DATA_item_list` HTML into structured physical copy counts
/// and Chinese shelf locations.
pub fn parse_alma_holdings_html(
    html: &str,
    mms_id: &str,
    getit_url: &str,
) -> AlmaHoldingsReport {
    let mut items = Vec::new();
    let table_slice = html
        .find("TABLE_DATA_item_list")
        .map(|p| &html[p..])
        .unwrap_or(html);
    let body_slice = table_slice
        .find("<tbody>")
        .map(|p| &table_slice[p + 7..])
        .unwrap_or(table_slice);
    let body_slice = body_slice
        .find("</tbody>")
        .map(|p| &body_slice[..p])
        .unwrap_or(body_slice);

    let mut rest = body_slice;
    while let Some(tr_start) = rest.find("<tr") {
        let after_tr = &rest[tr_start..];
        let Some(tr_end) = after_tr.find("</tr>") else {
            break;
        };
        let row = &after_tr[..tr_end];
        rest = &after_tr[tr_end + 5..];

        let library_name = extract_span_by_class(row, "holdingLibraryName");
        let location_name = extract_span_by_class(row, "holdingLocationName");
        let call_number = clean_call_number(&extract_span_by_class(row, "holdingCallNumber"));
        let availability_text = extract_span_by_class(row, "holdingAvailabilityInfo");
        let map_url = extract_locate_map_url(row);

        if library_name.is_empty() && location_name.is_empty() && call_number.is_empty() {
            continue;
        }
        let (total_copies, available_copies, requests_count) =
            parse_availability_counts(&availability_text);

        items.push(AlmaHoldingCopy {
            library_name,
            location_name,
            call_number,
            availability_text,
            total_copies,
            available_copies,
            requests_count,
            map_url,
        });
    }

    // Single-holding records render Alma's expanded item-list view (`itemLibraryName`,
    // `itemLocationName`, `itemAccessionNumber`, optional `itemAvailabilityInfo`, plus
    // per-copy rows in `TABLE_DATA_item_list` with `itemStatus`) instead of a multi-holding
    // summary table.
    if items.is_empty() && !html.contains("getitNoHoldings") {
        let library_name = extract_span_by_class(html, "itemLibraryName");
        let location_name = extract_span_by_class(html, "itemLocationName");
        let call_number = clean_call_number(&extract_span_by_class(html, "itemAccessionNumber"));
        if !library_name.is_empty() || !location_name.is_empty() || !call_number.is_empty() {
            let map_url = extract_locate_map_url(html);
            let mut availability_text =
                extract_element_by_class(html, "itemAvailabilityInfo", "</li>");
            if availability_text.is_empty() {
                availability_text = extract_span_by_class(html, "itemAvailabilityInfo");
            }
            let (mut total_copies, mut available_copies, mut requests_count) =
                if !availability_text.is_empty() {
                    parse_availability_counts(&availability_text)
                } else {
                    (None, None, None)
                };

            if total_copies.is_none() || available_copies.is_none() {
                let mut item_rows: u32 = 0;
                let mut avail_rows: u32 = 0;
                let mut req_sum: u32 = 0;
                let mut item_rest = body_slice;
                while let Some(tr_start) = item_rest.find("<tr") {
                    let after_tr = &item_rest[tr_start..];
                    let Some(tr_end) = after_tr.find("</tr>") else {
                        break;
                    };
                    let row = &after_tr[..tr_end];
                    item_rest = &after_tr[tr_end + 5..];
                    let status = extract_span_by_class(row, "itemStatus");
                    let barcode = extract_span_by_class(row, "itemBarcode");
                    if status.is_empty() && barcode.is_empty() {
                        continue;
                    }
                    item_rows += 1;
                    if is_item_status_available(&status) {
                        avail_rows += 1;
                    }
                    if let Some(r) =
                        parse_number_before(&status, &["个请求", "requests", "request"])
                    {
                        req_sum += r;
                    }
                }
                let hidden_total = extract_hidden_input_u32(html, "totalRecordsCount");
                let computed_total = hidden_total.unwrap_or(0).max(item_rows);
                if computed_total > 0 {
                    total_copies = Some(total_copies.unwrap_or(computed_total));
                    available_copies = Some(available_copies.unwrap_or(avail_rows));
                    requests_count = Some(requests_count.unwrap_or(req_sum));
                    if availability_text.is_empty() {
                        availability_text = format!(
                            "({} 本, {} 本在架, {}个请求)",
                            total_copies.unwrap_or(computed_total),
                            available_copies.unwrap_or(avail_rows),
                            requests_count.unwrap_or(req_sum)
                        );
                    }
                }
            }

            items.push(AlmaHoldingCopy {
                library_name,
                location_name,
                call_number,
                availability_text,
                total_copies,
                available_copies,
                requests_count,
                map_url,
            });
        }
    }

    let total_copies = items.iter().filter_map(|i| i.total_copies).sum();
    let available_copies = items.iter().filter_map(|i| i.available_copies).sum();
    let requests_count = items.iter().filter_map(|i| i.requests_count).sum();

    AlmaHoldingsReport {
        mms_id: mms_id.to_owned(),
        getit_url: getit_url.to_owned(),
        total_copies,
        available_copies,
        requests_count,
        items,
    }
}

fn clean_call_number(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('(') && trimmed.ends_with(')') && trimmed.len() >= 2 {
        trimmed[1..trimmed.len() - 1].trim().to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Parses account counters from `GET /tsinghuasearch/primo/counters`.
pub fn parse_account_counters(body: &str) -> Result<LibraryAccountCounters, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let actions = data
        .pointer("/data/listofactions/action")
        .or_else(|| data.pointer("/listofactions/action"))
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DiscoverLibError::Parse("counters payload missing listofactions.action".to_owned())
        })?;

    let mut raw_actions = BTreeMap::new();
    for item in actions {
        let Some(obj) = item.as_object() else { continue };
        let Some(kind) = str_field(obj, "type") else { continue };
        let count = value_to_u64(obj.get("value")).unwrap_or(0);
        raw_actions.insert(kind, count);
    }

    let loans = raw_actions
        .get("Loans")
        .or_else(|| raw_actions.get("loans"))
        .copied()
        .unwrap_or(0);
    let requests = raw_actions
        .get("Requests")
        .or_else(|| raw_actions.get("requests"))
        .copied()
        .unwrap_or(0);
    let fines = raw_actions
        .get("Fines")
        .or_else(|| raw_actions.get("fines"))
        .copied()
        .unwrap_or(0);

    Ok(LibraryAccountCounters {
        loans,
        requests,
        fines,
        raw_actions,
    })
}

/// Parses a page of loans from `POST /tsinghuasearch/primo/loans`.
pub fn parse_loans_page(
    body: &str,
    offset: u32,
    bulk: u32,
) -> Result<LibraryLoanPage, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let Some(loans_obj) = data
        .pointer("/data/loans")
        .or_else(|| data.pointer("/loans"))
        .and_then(Value::as_object)
    else {
        // Primo returns `data: {"data": {"loans": null}}` or omits `loans` when
        // the authenticated user currently has zero active/historical loans.
        if data.is_object() {
            return Ok(LibraryLoanPage {
                loans: Vec::new(),
                has_more: false,
                offset,
                bulk,
            });
        }
        return Err(DiscoverLibError::Parse(
            "loans payload missing data.loans".to_owned(),
        ));
    };

    let has_more = loans_obj
        .get("showmore")
        .and_then(|v| {
            v.as_array()
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .or_else(|| v.as_str())
        })
        .is_some_and(|s| s.eq_ignore_ascii_case("Y"));

    let raw_list = loans_obj
        .get("loan")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut loans = Vec::with_capacity(raw_list.len());
    for item in raw_list {
        let Some(obj) = item.as_object() else { continue };
        let loan_id = str_field(obj, "loanid")
            .or_else(|| str_field(obj, "id"))
            .unwrap_or_default();
        let title = str_field(obj, "title").unwrap_or_default();
        let author = str_field(obj, "author").filter(|s| !s.is_empty());
        let loan_date = str_field(obj, "loandate").map(|s| format_yyyymmdd(&s));
        let due_date = str_field(obj, "duedate").map(|s| format_yyyymmdd(&s));
        let due_hour = str_field(obj, "duehour").map(|s| format_hhmm(&s));
        let return_time = str_field(obj, "returntime").filter(|s| !s.is_empty());
        let location = str_field(obj, "secondarylocationname")
            .or_else(|| str_field(obj, "mainlocationname"))
            .filter(|s| !s.is_empty());
        let call_number = str_field(obj, "callnumber")
            .map(|s| clean_call_number(&s))
            .filter(|s| !s.is_empty());
        let renewable = str_field(obj, "renew")
            .is_some_and(|s| s.eq_ignore_ascii_case("Y"));
        let renewed = str_field(obj, "renewed")
            .filter(|s| !s.is_empty())
            .map(|s| s.eq_ignore_ascii_case("Y"));
        let loan_status = str_field(obj, "loanstatus").filter(|s| !s.is_empty());
        let barcode = str_field(obj, "barcode").filter(|s| !s.is_empty());
        let mms_id = str_field(obj, "mmsid").filter(|s| !s.is_empty());

        loans.push(LibraryLoanRecord {
            loan_id,
            title,
            author,
            loan_date,
            due_date,
            due_hour,
            return_time,
            location,
            call_number,
            renewable,
            renewed,
            loan_status,
            barcode,
            mms_id,
        });
    }

    Ok(LibraryLoanPage {
        loans,
        has_more,
        offset,
        bulk,
    })
}

/// Parses a renewal response from `POST /tsinghuasearch/primo/renew_selected_loans`
/// or `POST /tsinghuasearch/primo/renew_all_loans`.
pub fn parse_renew_result(body: &str) -> Result<LibraryRenewResult, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let raw_list = data
        .pointer("/data/loans/loan")
        .or_else(|| data.pointer("/loans/loan"))
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DiscoverLibError::Parse("renew payload missing data.loans.loan".to_owned())
        })?;

    let mut items = Vec::with_capacity(raw_list.len());
    let mut renewed_count = 0usize;
    let mut failed_count = 0usize;

    for item in raw_list {
        let Some(obj) = item.as_object() else { continue };
        let loan_id = str_field(obj, "id")
            .or_else(|| str_field(obj, "loanid"))
            .unwrap_or_default();
        let renewed = str_field(obj, "renewed")
            .is_some_and(|s| s.eq_ignore_ascii_case("Y"));
        if renewed {
            renewed_count += 1;
        } else {
            failed_count += 1;
        }
        let loan_status = str_field(obj, "loanstatus").filter(|s| !s.is_empty());
        let new_due_date = str_field(obj, "newduedate")
            .or_else(|| str_field(obj, "duedate"))
            .filter(|s| !s.is_empty())
            .map(|s| format_yyyymmdd(&s));
        items.push(LibraryRenewItem {
            loan_id,
            renewed,
            loan_status,
            new_due_date,
        });
    }

    Ok(LibraryRenewResult {
        items,
        renewed_count,
        failed_count,
    })
}

/// Parses active holds / reservation requests from `POST /tsinghuasearch/primo/requests`.
pub fn parse_holds(body: &str) -> Result<Vec<LibraryHoldRecord>, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let raw_list = data
        .pointer("/data/holds/hold")
        .or_else(|| data.pointer("/holds/hold"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut holds = Vec::with_capacity(raw_list.len());
    for item in raw_list {
        let Some(obj) = item.as_object() else { continue };
        holds.push(LibraryHoldRecord {
            request_id: str_field(obj, "requestid").unwrap_or_default(),
            title: str_field(obj, "title").unwrap_or_default(),
            author: str_field(obj, "author").filter(|s| !s.is_empty()),
            request_date: str_field(obj, "requestdate")
                .filter(|s| !s.is_empty())
                .map(|s| format_yyyymmdd(&s)),
            hold_status: str_field(obj, "holdstatus").filter(|s| !s.is_empty()),
            pickup_location: str_field(obj, "pickuplocationname").filter(|s| !s.is_empty()),
            institution_name: str_field(obj, "ilsinstitutionname").filter(|s| !s.is_empty()),
        });
    }
    Ok(holds)
}

/// Parses unpaid fines / fees from `POST /tsinghuasearch/primo/fines`.
pub fn parse_fines(body: &str) -> Result<Vec<LibraryFineRecord>, DiscoverLibError> {
    let data = parse_envelope_data(body)?;
    let raw_list = data
        .pointer("/data/fines/fine")
        .or_else(|| data.pointer("/fines/fine"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut fines = Vec::with_capacity(raw_list.len());
    for item in raw_list {
        let Some(obj) = item.as_object() else { continue };
        let amount = obj
            .get("finesum")
            .map(|v| match v {
                Value::String(s) => s.trim().to_owned(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
            .unwrap_or_default();
        fines.push(LibraryFineRecord {
            fine_id: str_field(obj, "fineid").unwrap_or_default(),
            title: str_field(obj, "title").filter(|s| !s.is_empty()),
            description: str_field(obj, "description").filter(|s| !s.is_empty()),
            fine_date: str_field(obj, "finedate")
                .filter(|s| !s.is_empty())
                .map(|s| format_yyyymmdd(&s)),
            fine_status: str_field(obj, "finestatus").filter(|s| !s.is_empty()),
            amount,
            institution_name: str_field(obj, "ilsinstitutionname").filter(|s| !s.is_empty()),
        });
    }
    Ok(fines)
}

fn parse_envelope_data(body: &str) -> Result<Value, DiscoverLibError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| DiscoverLibError::Parse(err.to_string()))?;
    let obj = root
        .as_object()
        .ok_or_else(|| DiscoverLibError::Parse("response root is not a JSON object".to_owned()))?;
    let code = obj
        .get("code")
        .and_then(Value::as_i64)
        .ok_or_else(|| DiscoverLibError::Parse("response missing integer code".to_owned()))?;
    let msg = str_field(obj, "msg").unwrap_or_default();
    if code == 401 || msg.contains("未登录") || msg.to_ascii_lowercase().contains("unauthorized") {
        return Err(DiscoverLibError::SessionExpired);
    }
    if code != 200 {
        return Err(DiscoverLibError::ApiError { code, message: msg });
    }
    obj.get("data")
        .cloned()
        .filter(|v| !v.is_null())
        .ok_or_else(|| DiscoverLibError::Parse("response data field is missing or null".to_owned()))
}

fn format_yyyymmdd(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &trimmed[0..4], &trimmed[4..6], &trimmed[6..8])
    } else {
        trimmed.to_owned()
    }
}

fn format_hhmm(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 4 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}:{}", &trimmed[0..2], &trimmed[2..4])
    } else {
        trimmed.to_owned()
    }
}

fn str_field(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
}

fn first_string_in_array(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find_map(Value::as_str))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn string_vec_field(obj: &Map<String, Value>, key: &str) -> Vec<String> {
    obj.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn value_to_u64(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

async fn read_response_text(response: reqwest::Response) -> Result<String, DiscoverLibError> {
    let is_gzip = response
        .headers()
        .get(CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|enc| enc.to_ascii_lowercase().contains("gzip"));

    if !is_gzip {
        let text = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|err| DiscoverLibError::Transport(TransportError::Decode(err)))?;
        if text.len() > MAX_DECOMPRESSED_BYTES {
            return Err(DiscoverLibError::ResponseTooLarge);
        }
        return Ok(text);
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|err| DiscoverLibError::Transport(TransportError::Decode(err)))?;
    if bytes.len() > MAX_COMPRESSED_BYTES {
        return Err(DiscoverLibError::ResponseTooLarge);
    }
    let inflated = decompress_gzip(&bytes, MAX_DECOMPRESSED_BYTES)?;
    String::from_utf8(inflated)
        .map_err(|err| DiscoverLibError::Parse(format!("invalid UTF-8 after gunzip: {err}")))
}

// ---------------------------------------------------------------------------
// Minimal pure-Rust RFC 1952 (gzip) + RFC 1951 (DEFLATE) inflater.
// Needed because `discover.lib.tsinghua.edu.cn` forces `Content-Encoding: gzip`
// unconditionally while `thukit-engine` compiles `reqwest` without `gzip`.
// ---------------------------------------------------------------------------

/// Decompresses a standard single-member gzip byte slice into UTF-8/raw bytes.
pub fn decompress_gzip(input: &[u8], max_output: usize) -> Result<Vec<u8>, DiscoverLibError> {
    if input.len() < 18 || input[0] != 0x1f || input[1] != 0x8b {
        return Err(DiscoverLibError::Decompress("missing gzip magic bytes".to_owned()));
    }
    if input[2] != 8 {
        return Err(DiscoverLibError::Decompress("unsupported gzip compression method".to_owned()));
    }
    let flags = input[3];
    let mut pos = 10usize;

    if flags & 0x04 != 0 {
        // FEXTRA
        if pos + 2 > input.len() {
            return Err(DiscoverLibError::Decompress("truncated FEXTRA header".to_owned()));
        }
        let xlen = u16::from_le_bytes([input[pos], input[pos + 1]]) as usize;
        pos += 2 + xlen;
    }
    if flags & 0x08 != 0 {
        // FNAME
        while pos < input.len() && input[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flags & 0x10 != 0 {
        // FCOMMENT
        while pos < input.len() && input[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flags & 0x02 != 0 {
        // FHCRC
        pos += 2;
    }
    if pos + 8 > input.len() {
        return Err(DiscoverLibError::Decompress("truncated gzip header".to_owned()));
    }

    let deflate_slice = &input[pos..input.len() - 8];
    inflate_raw(deflate_slice, max_output)
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_len: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_len: 0,
        }
    }

    fn ensure_bits(&mut self, n: u32) -> Result<(), DiscoverLibError> {
        while self.bit_len < n {
            if self.byte_pos >= self.data.len() {
                return Err(DiscoverLibError::Decompress("unexpected end of deflate stream".to_owned()));
            }
            self.bit_buf |= (self.data[self.byte_pos] as u64) << self.bit_len;
            self.byte_pos += 1;
            self.bit_len += 8;
        }
        Ok(())
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, DiscoverLibError> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure_bits(n)?;
        let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bit_len -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let discard = self.bit_len % 8;
        self.bit_buf >>= discard;
        self.bit_len -= discard;
    }

    fn read_aligned_u16(&mut self) -> Result<u16, DiscoverLibError> {
        self.align_byte();
        let lo = self.read_bits(8)? as u8;
        let hi = self.read_bits(8)? as u8;
        Ok(u16::from_le_bytes([lo, hi]))
    }

    fn read_aligned_bytes(&mut self, len: usize, out: &mut Vec<u8>, max_output: usize) -> Result<(), DiscoverLibError> {
        self.align_byte();
        if out.len().saturating_add(len) > max_output {
            return Err(DiscoverLibError::ResponseTooLarge);
        }
        let mut remaining = len;
        while remaining > 0 && self.bit_len >= 8 {
            out.push((self.bit_buf & 0xff) as u8);
            self.bit_buf >>= 8;
            self.bit_len -= 8;
            remaining -= 1;
        }
        if self.byte_pos + remaining > self.data.len() {
            return Err(DiscoverLibError::Decompress("truncated stored block".to_owned()));
        }
        out.extend_from_slice(&self.data[self.byte_pos..self.byte_pos + remaining]);
        self.byte_pos += remaining;
        Ok(())
    }
}

struct HuffmanTree {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffmanTree {
    fn from_lengths(lengths: &[u8]) -> Result<Self, DiscoverLibError> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len as usize >= counts.len() {
                return Err(DiscoverLibError::Decompress("invalid Huffman code length".to_owned()));
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..16 {
            offsets[bits] = total;
            total = total.saturating_add(counts[bits]);
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[len as usize] as usize;
                symbols[idx] = sym as u16;
                offsets[len as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, DiscoverLibError> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for bits in 1..16 {
            code |= reader.read_bits(1)? as i32;
            let count = self.counts[bits] as i32;
            if code - count < first {
                return self
                    .symbols
                    .get((index + (code - first)) as usize)
                    .copied()
                    .ok_or_else(|| DiscoverLibError::Decompress("Huffman symbol out of range".to_owned()));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(DiscoverLibError::Decompress("invalid Huffman code".to_owned()))
    }
}

fn inflate_raw(data: &[u8], max_output: usize) -> Result<Vec<u8>, DiscoverLibError> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const CLEN_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    let mut reader = BitReader::new(data);
    let mut out = Vec::new();

    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;

        match btype {
            0 => {
                let len = reader.read_aligned_u16()?;
                let nlen = reader.read_aligned_u16()?;
                if len != !nlen {
                    return Err(DiscoverLibError::Decompress("stored block length mismatch".to_owned()));
                }
                reader.read_aligned_bytes(len as usize, &mut out, max_output)?;
            }
            1 | 2 => {
                let (litlen_tree, dist_tree) = if btype == 1 {
                    let mut lit_lens = vec![8u8; 288];
                    for v in &mut lit_lens[144..256] {
                        *v = 9;
                    }
                    for v in &mut lit_lens[256..280] {
                        *v = 7;
                    }
                    let dist_lens = vec![5u8; 32];
                    (
                        HuffmanTree::from_lengths(&lit_lens)?,
                        HuffmanTree::from_lengths(&dist_lens)?,
                    )
                } else {
                    let hlit = reader.read_bits(5)? as usize + 257;
                    let hdist = reader.read_bits(5)? as usize + 1;
                    let hclen = reader.read_bits(4)? as usize + 4;
                    let mut clens = [0u8; 19];
                    for &idx in &CLEN_ORDER[..hclen] {
                        clens[idx] = reader.read_bits(3)? as u8;
                    }
                    let clen_tree = HuffmanTree::from_lengths(&clens)?;
                    let total_codes = hlit + hdist;
                    let mut lengths = Vec::with_capacity(total_codes);
                    while lengths.len() < total_codes {
                        let sym = clen_tree.decode(&mut reader)?;
                        match sym {
                            0..=15 => lengths.push(sym as u8),
                            16 => {
                                let prev = *lengths.last().ok_or_else(|| {
                                    DiscoverLibError::Decompress("repeat with no previous length".to_owned())
                                })?;
                                let repeat = reader.read_bits(2)? as usize + 3;
                                lengths.resize(lengths.len() + repeat, prev);
                            }
                            17 => {
                                let repeat = reader.read_bits(3)? as usize + 3;
                                lengths.resize(lengths.len() + repeat, 0);
                            }
                            18 => {
                                let repeat = reader.read_bits(7)? as usize + 11;
                                lengths.resize(lengths.len() + repeat, 0);
                            }
                            _ => {
                                return Err(DiscoverLibError::Decompress(
                                    "invalid code-length symbol".to_owned(),
                                ));
                            }
                        }
                    }
                    if lengths.len() != total_codes {
                        return Err(DiscoverLibError::Decompress(
                            "code-length table overflow".to_owned(),
                        ));
                    }
                    (
                        HuffmanTree::from_lengths(&lengths[..hlit])?,
                        HuffmanTree::from_lengths(&lengths[hlit..])?,
                    )
                };

                loop {
                    let sym = litlen_tree.decode(&mut reader)?;
                    if sym < 256 {
                        if out.len() >= max_output {
                            return Err(DiscoverLibError::ResponseTooLarge);
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let len_idx = (sym - 257) as usize;
                        if len_idx >= LEN_BASE.len() {
                            return Err(DiscoverLibError::Decompress("invalid length symbol".to_owned()));
                        }
                        let length = LEN_BASE[len_idx] as usize
                            + reader.read_bits(LEN_EXTRA[len_idx])? as usize;
                        let dist_sym = dist_tree.decode(&mut reader)? as usize;
                        if dist_sym >= DIST_BASE.len() {
                            return Err(DiscoverLibError::Decompress("invalid distance symbol".to_owned()));
                        }
                        let distance = DIST_BASE[dist_sym] as usize
                            + reader.read_bits(DIST_EXTRA[dist_sym])? as usize;
                        if distance == 0 || distance > out.len() {
                            return Err(DiscoverLibError::Decompress("distance before start of output".to_owned()));
                        }
                        if out.len().saturating_add(length) > max_output {
                            return Err(DiscoverLibError::ResponseTooLarge);
                        }
                        for _ in 0..length {
                            let byte = out[out.len() - distance];
                            out.push(byte);
                        }
                    }
                }
            }
            _ => {
                return Err(DiscoverLibError::Decompress("reserved deflate block type".to_owned()));
            }
        }

        if bfinal != 0 {
            break;
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_guest_jwt_and_strips_inner_quotes() {
        let body = r#"{"code":200,"msg":"请求成功","data":"\"aaa.bbb.ccc\""}"#;
        let token = parse_guest_jwt(body).expect("guest jwt should parse");
        assert_eq!(token, "aaa.bbb.ccc");
    }

    #[test]
    fn parses_scopes_payload() {
        let body = r#"{
            "code": 200,
            "msg": "请求成功",
            "data": [
                {"types": "local", "tab": "default_tab", "scope-id": "print_scope", "locations": "scope:(86THU_ALMAP)"},
                {"types": "local,adaptor", "tab": "default_tab", "scope-id": "default_scope", "locations": "scope:(\"86THU\")"}
            ]
        }"#;
        let scopes = parse_scopes(body).expect("scopes should parse");
        assert_eq!(scopes.len(), 2);
        assert_eq!(scopes[0].scope_id, "print_scope");
        assert_eq!(scopes[1].scope_id, "default_scope");
    }

    #[test]
    fn parses_catalog_search_page_with_holdings_and_availlibrary_fallback() {
        let body = r#"{
            "code": 200,
            "msg": "请求成功",
            "data": {
                "info": {"total": 158, "first": "1", "last": "2"},
                "docs": [
                    {
                        "pnx": {
                            "control": {"recordid": ["dedupmrg1320581585"]},
                            "display": {
                                "title": ["Rust权威指南 = = The Rust programming language"],
                                "creator": ["克拉伯尼克, S. (Klabnik, Steve)"],
                                "contributor": ["尼科尔斯, C, (Nichols, Carol)"],
                                "publisher": ["北京 : 电子工业出版社"],
                                "creationdate": ["2025"],
                                "type": ["book"],
                                "edition": ["第2版."],
                                "language": ["chi"]
                            },
                            "addata": {"isbn": ["978-7-121-49473-4"]}
                        },
                        "delivery": {
                            "availability": ["not_restricted", "available_in_my_institution"],
                            "bestlocation": {
                                "libraryCode": "86THU_THUMAIN",
                                "mainLocation": "THUMAIN",
                                "subLocation": "mn227",
                                "subLocationCode": "mn227",
                                "callNumber": "(TP312-62 K630C2)",
                                "availabilityStatus": "available"
                            },
                            "holding": [
                                {
                                    "libraryCode": "86THU_THUMAIN",
                                    "mainLocation": "THUMAIN",
                                    "subLocation": "mn227",
                                    "subLocationCode": "mn227",
                                    "callNumber": "(TP312-62 K630C2)",
                                    "availabilityStatus": "available"
                                }
                            ]
                        }
                    },
                    {
                        "pnx": {
                            "control": {"recordid": ["rec-2"]},
                            "display": {
                                "title": ["Programming Rust"],
                                "type": ["book"],
                                "availlibrary": ["$$I86THU$$L86THU_THUMAIN$$1mn200$$2(TP312 B64)$$Savailable$$YTHUMAIN$$Zmn200"]
                            },
                            "addata": {}
                        },
                        "delivery": {
                            "availability": ["available_in_my_institution"]
                        }
                    }
                ]
            }
        }"#;
        let opts = DiscoverSearchOptions {
            scope: PRINT_SEARCH_SCOPE.to_owned(),
            page_size: 2,
            ..DiscoverSearchOptions::default()
        };
        let page = parse_search_page(body, "Rust", &opts).expect("search page should parse");
        assert_eq!(page.total, 158);
        assert_eq!(page.first, Some(1));
        assert_eq!(page.last, Some(2));
        assert_eq!(page.hits.len(), 2);

        let first = &page.hits[0];
        assert_eq!(first.record_id, "dedupmrg1320581585");
        assert_eq!(first.call_number.as_deref(), Some("TP312-62 K630C2"));
        assert_eq!(first.location.as_deref(), Some("主馆 / mn227"));
        assert_eq!(first.isbns, vec!["978-7-121-49473-4"]);

        let second = &page.hits[1];
        assert_eq!(second.call_number.as_deref(), Some("TP312 B64"));
        assert_eq!(second.location.as_deref(), Some("主馆 / mn200"));
        assert_eq!(second.holdings[0].availability_status, "available");
    }

    #[test]
    fn parses_loans_renewals_holds_fines_and_counters() {
        let loans_body = r#"{
            "code": 200,
            "msg": "请求成功",
            "data": {
                "data": {
                    "loans": {
                        "showmore": ["Y"],
                        "loan": [{
                            "loanid": "L1001",
                            "title": "Rust权威指南",
                            "author": "Steve Klabnik",
                            "loandate": "20261110",
                            "duedate": "20261220",
                            "duehour": "2359",
                            "secondarylocationname": "北馆二层",
                            "callnumber": "(TP312-62 K630C2)",
                            "renew": "Y",
                            "barcode": "B001",
                            "mmsid": "9910001"
                        }]
                    }
                }
            }
        }"#;
        let loan_page = parse_loans_page(loans_body, 1, 10).expect("loans should parse");
        assert!(loan_page.has_more);
        assert_eq!(loan_page.loans.len(), 1);
        assert_eq!(loan_page.loans[0].loan_date.as_deref(), Some("2026-11-10"));
        assert_eq!(loan_page.loans[0].due_date.as_deref(), Some("2026-12-20"));
        assert_eq!(loan_page.loans[0].due_hour.as_deref(), Some("23:59"));
        assert_eq!(loan_page.loans[0].call_number.as_deref(), Some("TP312-62 K630C2"));
        assert!(loan_page.loans[0].renewable);

        let renew_body = r#"{
            "code": 200,
            "msg": "请求成功",
            "data": {
                "data": {
                    "loans": {
                        "loan": [
                            {"id": "L1001", "renewed": "Y", "loanstatus": "续借成功", "newduedate": "20270120"},
                            {"id": "L1002", "renewed": "N", "loanstatus": "已达最大续借次数"}
                        ]
                    }
                }
            }
        }"#;
        let renew = parse_renew_result(renew_body).expect("renew result should parse");
        assert_eq!(renew.renewed_count, 1);
        assert_eq!(renew.failed_count, 1);
        assert_eq!(renew.items[0].new_due_date.as_deref(), Some("2027-01-20"));
        assert!(!renew.items[1].renewed);

        let holds_body = r#"{
            "code": 200,
            "msg": "请求成功",
            "data": {
                "data": {
                    "holds": {
                        "hold": [{
                            "requestid": "R2001",
                            "title": "算法导论",
                            "author": "Cormen",
                            "requestdate": "20261201",
                            "holdstatus": "等待中",
                            "pickuplocationname": "总馆北馆预约书架",
                            "ilsinstitutionname": "清华大学图书馆"
                        }]
                    }
                }
            }
        }"#;
        let holds = parse_holds(holds_body).expect("holds should parse");
        assert_eq!(holds.len(), 1);
        assert_eq!(holds[0].request_id, "R2001");
        assert_eq!(holds[0].request_date.as_deref(), Some("2026-12-01"));

        let fines_body = r#"{
            "code": 200,
            "msg": "请求成功",
            "data": {
                "data": {
                    "fines": {
                        "fine": [{
                            "fineid": "F3001",
                            "description": "逾期滞纳金",
                            "finedate": "20261205",
                            "finestatus": "未支付",
                            "finesum": "3.50",
                            "ilsinstitutionname": "清华大学图书馆"
                        }]
                    }
                }
            }
        }"#;
        let fines = parse_fines(fines_body).expect("fines should parse");
        assert_eq!(fines.len(), 1);
        assert_eq!(fines[0].fine_id, "F3001");
        assert_eq!(fines[0].amount, "3.50");
        assert_eq!(fines[0].fine_date.as_deref(), Some("2026-12-05"));

        let counters_body = r#"{
            "code": 200,
            "msg": "请求成功",
            "data": {
                "data": {
                    "listofactions": {
                        "action": [
                            {"type": "Loans", "value": "3"},
                            {"type": "Requests", "value": "1"},
                            {"type": "Fines", "value": "0"}
                        ]
                    }
                }
            }
        }"#;
        let counters = parse_account_counters(counters_body).expect("counters should parse");
        assert_eq!(counters.loans, 3);
        assert_eq!(counters.requests, 1);
        assert_eq!(counters.fines, 0);
    }

    #[test]
    fn classifies_unauthenticated_envelope_as_session_expired() {
        let body = r#"{"code":-1,"msg":"未登录","data":null}"#;
        let err = parse_loans_page(body, 1, 10).expect_err("should fail as session expired");
        assert!(err.is_session_expired());
    }

    #[test]
    fn decompresses_real_gzip_json() {
        // gzip of `{"code":200,"msg":"ok","data":[]}`
        let gz: &[u8] = &[
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0xab, 0x56, 0x4a, 0xce,
            0x4f, 0x49, 0x55, 0xb2, 0x32, 0x32, 0x30, 0xd0, 0x51, 0xca, 0x2d, 0x4e, 0x57, 0xb2,
            0x52, 0xca, 0xcf, 0x56, 0xd2, 0x51, 0x4a, 0x49, 0x2c, 0x49, 0x54, 0xb2, 0x8a, 0x8e,
            0xad, 0x05, 0x00, 0xd4, 0x8e, 0x4e, 0x34, 0x20, 0x00, 0x00, 0x00,
        ];
        let out = decompress_gzip(gz, 1024).expect("gzip should inflate");
        assert_eq!(String::from_utf8(out).unwrap(), r#"{"code":200,"msg":"ok","data":[]}"#);
    }

    #[test]
    fn formats_primo_search_expression() {
        assert_eq!(format_primo_search_expr("Rust"), "any,contains,\"Rust\"");
        assert_eq!(
            format_primo_search_expr("title,contains,\"Rust\""),
            "title,contains,\"Rust\""
        );
    }

    #[test]
    fn extracts_primo_jwt_from_url_fragment_html_and_cookies() {
        let sample_jwt = "eyJhbGciOiJIUzI1NiJ9.eyJ1c2VyIjoiMjAyNDAwMDAwMSJ9.c2lnbmF0dXJlMTIz";
        assert!(is_compact_jwt(sample_jwt));
        assert!(!is_compact_jwt("not-a-jwt"));

        let query_url = Url::parse(&format!(
            "https://discover.lib.tsinghua.edu.cn/tsinghua/?jwt={sample_jwt}"
        ))
        .unwrap();
        assert_eq!(
            extract_primo_jwt_from_url(&query_url).as_deref(),
            Some(sample_jwt)
        );

        let frag_url = Url::parse(&format!(
            "https://discover.lib.tsinghua.edu.cn/tsinghua/#/home?primoExploreJwt={sample_jwt}&lang=zh_CN"
        ))
        .unwrap();
        assert_eq!(
            extract_primo_jwt_from_url(&frag_url).as_deref(),
            Some(sample_jwt)
        );

        let html = format!(
            r#"<script>localStorage.setItem('primoExploreJwt','{sample_jwt}');</script>"#
        );
        assert_eq!(
            extract_primo_jwt_from_html(&html).as_deref(),
            Some(sample_jwt)
        );

        let transport = CampusHttpTransport::new("thukit-test/0.1").expect("transport");
        let base = Url::parse(DISCOVER_LIB_BASE_URL).unwrap();
        transport.cookie_jar().add_cookie_str(
            &format!("primoExploreJwt={sample_jwt}; Domain=discover.lib.tsinghua.edu.cn; Path=/"),
            &base,
        );
        assert_eq!(
            extract_primo_jwt_from_cookies(transport.cookie_jar(), &base).as_deref(),
            Some(sample_jwt)
        );
    }

    #[test]
    fn extracts_saml_ticket_and_pds_handle_from_transition_url() {
        let transition = Url::parse(
            "https://discover.lib.tsinghua.edu.cn/transition?targetUrl=https%3A%2F%2Fdiscover.lib.tsinghua.edu.cn%2Ftsinghua%2F&ticket=ST-123456-abcdef",
        )
        .unwrap();
        assert_eq!(
            extract_saml_ticket_from_url(&transition).as_deref(),
            Some("ST-123456-abcdef")
        );

        let non_transition = Url::parse(
            "https://discover.lib.tsinghua.edu.cn/other?ticket=ST-999",
        )
        .unwrap();
        assert_eq!(extract_saml_ticket_from_url(&non_transition), None);

        let pds_url = Url::parse(
            "https://discover.lib.tsinghua.edu.cn/transition?pds_handle=PDS-HANDLE-42",
        )
        .unwrap();
        assert_eq!(
            extract_pds_handle_from_url(&pds_url).as_deref(),
            Some("PDS-HANDLE-42")
        );
    }

    #[test]
    fn extracts_saml_post_form_with_html_entities_and_shib_ls() {
        let base = Url::parse("https://discover.lib.tsinghua.edu.cn/samlsp/user.html").unwrap();
        let saml_req_html = r#"
            <html><body onload="document.forms[0].submit()">
            <form action="https&#x3a;&#x2f;&#x2f;idp.tsinghua.edu.cn&#x2f;idp&#x2f;profile&#x2f;SAML2&#x2f;POST&#x2f;SSO" method="post">
                <input type="hidden" name="SAMLRequest" value="PD94bWw=" />
            </form></body></html>
        "#;
        let (action, pairs) =
            extract_saml_post_form(&base, saml_req_html).expect("SAMLRequest form should parse");
        assert_eq!(
            action.as_str(),
            "https://idp.tsinghua.edu.cn/idp/profile/SAML2/POST/SSO"
        );
        assert_eq!(pairs, vec![("SAMLRequest".to_owned(), "PD94bWw=".to_owned())]);

        let idp_base =
            Url::parse("https://idp.tsinghua.edu.cn/idp/profile/SAML2/POST/SSO?execution=e1s1")
                .unwrap();
        let shib_ls_html = r#"
            <html><body>
            <form action="/idp/profile/SAML2/POST/SSO?execution=e1s1" method="post">
                <input type="hidden" name="shib_idp_ls_supported" value="" />
                <input type="hidden" name="_eventId_proceed" value="" />
            </form></body></html>
        "#;
        let (ls_action, ls_pairs) =
            extract_saml_post_form(&idp_base, shib_ls_html).expect("Shib LS form should parse");
        assert_eq!(
            ls_action.as_str(),
            "https://idp.tsinghua.edu.cn/idp/profile/SAML2/POST/SSO?execution=e1s1"
        );
        assert_eq!(ls_pairs.len(), 2);
    }

    #[test]
    fn parses_user_auth_jwt_from_saml_ticket_envelope() {
        let sample_jwt = "eyJhbGciOiJIUzI1NiJ9.eyJ1c2VyIjoiMjAyNDAwMDAwMSJ9.c2lnbmF0dXJlMTIz";
        let ok_body = format!(
            r#"{{"code":200,"msg":"请求成功","data":{{"returnflag":true,"jwt":"{sample_jwt}","nickname":"Tester"}}}}"#
        );
        assert_eq!(
            parse_user_auth_jwt(&ok_body).expect("user auth jwt should parse"),
            sample_jwt
        );

        let failed_body =
            r#"{"code":200,"msg":"ok","data":{"returnflag":false,"message":"invalid ticket"}}"#;
        assert!(parse_user_auth_jwt(failed_body).unwrap_err().is_session_expired());
    }

    #[tokio::test]
    async fn saml_auth_breaks_redirect_cycles_immediately() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_server = hits.clone();
        let server = tokio::spawn(async move {
            for _ in 0..10 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 1024];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                hits_server.fetch_add(1, Ordering::SeqCst);
                let next_path = if req.contains("GET /step-b") {
                    "/samlsp/login"
                } else {
                    "/step-b"
                };
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://{addr}{next_path}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let transport = CampusHttpTransport::new("thukit-test").unwrap();
        let adapter =
            DiscoverLibAdapter::with_transport(transport, &format!("http://{addr}")).unwrap();
        let err = adapter.authenticate_via_saml().await.unwrap_err();
        assert!(err.is_session_expired());
        // Initial `/samlsp/login?service=...` -> `/step-b` -> `/samlsp/login` -> `/step-b` (cycle stopped!).
        assert!(
            hits.load(Ordering::SeqCst) <= 3,
            "expected redirect cycle to stop in <=3 hops, got {}",
            hits.load(Ordering::SeqCst)
        );
        server.abort();
    }

    #[tokio::test]
    async fn saml_auth_allows_shibboleth_execution_revisit_after_external_callback() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let sample_jwt = "eyJhbGciOiJIUzI1NiJ9.eyJ1c2VyIjoiMjAyNDAwMDAwMSJ9.c2lnbmF0dXJlMTIz";
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let e1s2_visits = Arc::new(AtomicUsize::new(0));
        let e1s2_server = e1s2_visits.clone();
        let server = tokio::spawn(async move {
            for _ in 0..16 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let resp = if first_line.starts_with("GET /samlsp/redirectLogin")
                    || first_line.starts_with("GET /samlsp/login")
                {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/samlsp/user.html\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else if first_line.starts_with("GET /samlsp/user.html") {
                    let body = format!(
                        r#"<html><body><form action="http://{addr}/idp/profile/SAML2/POST/SSO" method="post"><input type="hidden" name="SAMLRequest" value="REQ123"/></form></body></html>"#
                    );
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else if first_line.starts_with("POST /idp/profile/SAML2/POST/SSO ") {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/idp/profile/SAML2/POST/SSO?execution=e1s2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else if first_line.starts_with("GET /idp/profile/SAML2/POST/SSO?execution=e1s2") {
                    let visit = e1s2_server.fetch_add(1, Ordering::SeqCst);
                    if visit == 0 {
                        // First visit: Shibboleth redirects to external auth flow.
                        format!(
                            "HTTP/1.1 302 Found\r\nLocation: http://{addr}/idp/external.jsp?conversation=e1s2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                    } else {
                        // Second visit (after External/info?ticket=...): returns SAMLResponse POST form.
                        let body = format!(
                            r#"<html><body><form action="http://{addr}/samlsp/acs" method="post"><input type="hidden" name="SAMLResponse" value="RESP456"/></form></body></html>"#
                        );
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                    }
                } else if first_line.starts_with("GET /idp/external.jsp") {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/idp/Authn/External/info?ticket=ST-98765\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else if first_line.starts_with("GET /idp/Authn/External/info?ticket=ST-98765") {
                    // Live Shibboleth returns to the exact same execution=e1s2 URL.
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/idp/profile/SAML2/POST/SSO?execution=e1s2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else if first_line.starts_with("POST /samlsp/acs") {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/transition?ticket=SAML-TKT-1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else if first_line.starts_with("GET /tsinghuasearch/primo/samlTicket?ticket=SAML-TKT-1") {
                    let body = format!(
                        r#"{{"code":200,"msg":"ok","data":{{"returnflag":true,"jwt":"{sample_jwt}"}}}}"#
                    );
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let transport = CampusHttpTransport::new("thukit-test").unwrap();
        let adapter =
            DiscoverLibAdapter::with_transport(transport, &format!("http://{addr}")).unwrap();
        let jwt = adapter
            .authenticate_via_saml()
            .await
            .expect("Shibboleth execution=e1s2 round-trip should succeed");
        assert_eq!(jwt, sample_jwt);
        assert_eq!(e1s2_visits.load(Ordering::SeqCst), 2);
        server.abort();
    }

    #[test]
    fn parses_empty_loans_envelope_without_error() {
        let body = r#"{"code":200,"msg":"请求成功","data":{"data":{"loans":null}}}"#;
        let page = parse_loans_page(body, 1, 10).expect("null loans should parse as empty page");
        assert!(page.loans.is_empty());
        assert!(!page.has_more);
    }

    #[test]
    fn parses_alma_holdings_html_with_copies_and_map_url() {
        let html = r#"
<table id="TABLE_DATA_item_list" summary="Items List">
<tbody>
  <tr class="odd">
    <td>
      <a href="/view/uresolver/86THU_INST/displayItems?mmsId=991019310749703966">
        <span class="nextLine libraryName holdingLibraryName">主馆&nbsp;</span>
        <span class="nextLine holdingLocationName">西馆(逸夫馆)四层闭架库（预约取书）&nbsp;</span>
        <span class="nextLine holdingCallNumber">TP301.6 T082&nbsp;</span>
      </a>
    </td>
    <td><span class="nextLine holdingAvailabilityInfo">(2 本, 1 本在架, 1个请求)</span></td>
    <td></td>
  </tr>
  <tr class="">
    <td>
      <a href="/view/uresolver/86THU_INST/displayItems?mmsId=991019310749703966">
        <span class="nextLine libraryName holdingLibraryName">主馆&nbsp;</span>
        <span class="nextLine holdingLocationName">西馆（逸夫馆）二层计算机科学图书借阅区（西227）&nbsp;</span>
        <span class="nextLine holdingCallNumber">TP301.6 T082&nbsp;</span>
      </a>
    </td>
    <td><span class="nextLine holdingAvailabilityInfo">(3 本, 2 本在架, 0个请求)</span></td>
    <td><a class="locate" target="_blank" href="https://lib.tsinghua.edu.cn/resource/mapkj/mn227.jpg">布局图</a></td>
  </tr>
</tbody>
</table>
"#;
        let report = parse_alma_holdings_html(
            html,
            "21337536430003966",
            "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl",
        );
        assert_eq!(report.items.len(), 2);
        assert_eq!(report.total_copies, 5);
        assert_eq!(report.available_copies, 3);
        assert_eq!(report.requests_count, 1);
        assert_eq!(report.items[0].library_name, "主馆");
        assert_eq!(report.items[0].call_number, "TP301.6 T082");
        assert_eq!(report.items[0].total_copies, Some(2));
        assert_eq!(report.items[0].available_copies, Some(1));
        assert_eq!(report.items[0].requests_count, Some(1));
        assert_eq!(report.items[0].map_url, None);
        assert_eq!(
            report.items[1].map_url.as_deref(),
            Some("https://lib.tsinghua.edu.cn/resource/mapkj/mn227.jpg")
        );
    }

    #[test]
    fn translates_discover_holdings_and_scopes_to_chinese() {
        let mut translations = BTreeMap::new();
        translations.insert("86THU.library.86THU_THUMAIN".to_owned(), "主馆".to_owned());
        translations.insert(
            "86THU.collection.mn227".to_owned(),
            "西馆（逸夫馆）二层计算机科学图书借阅区（西227）".to_owned(),
        );
        translations.insert(
            "thu.scopes.option.default_scope".to_owned(),
            "清华馆藏".to_owned(),
        );

        let mut scopes = vec![
            DiscoverScope {
                scope_id: "default_scope".to_owned(),
                tab: "default_tab".to_owned(),
                types: String::new(),
                locations: String::new(),
                label: None,
            },
            DiscoverScope {
                scope_id: "print_scope".to_owned(),
                tab: "default_tab".to_owned(),
                types: String::new(),
                locations: String::new(),
                label: None,
            },
        ];
        apply_translations_to_scopes(&mut scopes, &translations);
        assert_eq!(scopes[0].label.as_deref(), Some("清华馆藏"));
        assert_eq!(scopes[1].label.as_deref(), Some("纸本馆藏"));

        let mut page = DiscoverSearchPage {
            query: "算法导论".to_owned(),
            scope: "default_scope".to_owned(),
            offset: 0,
            page_size: 10,
            total: 1,
            first: Some(1),
            last: Some(1),
            hits: vec![DiscoverBookHit {
                record_id: "86THU_ALMA_CN21337536430003966".to_owned(),
                mms_id: Some("21337536430003966".to_owned()),
                getit_url: Some(build_alma_getit_url("21337536430003966")),
                online_access: false,
                online_url: None,
                online_links: vec![],
                detail_url: None,
                title: "分布式算法导论".to_owned(),
                creators: vec![],
                contributors: vec![],
                publisher: None,
                creation_date: None,
                resource_type: Some("book".to_owned()),
                edition: None,
                language: None,
                isbns: vec![],
                issns: vec![],
                availability: vec!["available_in_institution".to_owned()],
                call_number: Some("TP301.6 T082".to_owned()),
                location: Some("THUMAIN / mn227".to_owned()),
                holdings: vec![DiscoverHolding {
                    library_code: "86THU_THUMAIN".to_owned(),
                    library_name: None,
                    main_location: "THUMAIN".to_owned(),
                    sub_location: "mn227".to_owned(),
                    sub_location_code: "mn227".to_owned(),
                    sub_location_name: None,
                    call_number: "TP301.6 T082".to_owned(),
                    availability_status: "available".to_owned(),
                }],
            }],
        };
        apply_translations_to_search_page(&mut page, &translations);
        assert_eq!(
            page.hits[0].location.as_deref(),
            Some("西馆（逸夫馆）二层计算机科学图书借阅区（西227）")
        );
        assert_eq!(page.hits[0].holdings[0].library_name.as_deref(), Some("主馆"));
    }

    #[test]
    fn parses_single_holding_item_list_with_availability_info() {
        let html = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">
<html xmlns="http://www.w3.org/1999/xhtml">
<body>
  <input type="hidden" id="totalRecordsCount" name="totalRecordsCount" value="2"/>
  <ul class="internalSection clearfix holdingInfo">
    <li class="width60">
      <span class="libraryName itemLibraryName">主馆 &nbsp;</span>
      <span class="itemLocationName">西馆（逸夫馆）一层科技图书借阅区（西119、西129、西131） &nbsp;</span>
      <span style="font-weight:bold"><span class="itemAccessionNumber">N49 W423 &nbsp;</span></span>
      <a class="locate" target="_blank" href="https://lib.tsinghua.edu.cn/resource/mapkj/mn119.jpg">布局图</a>
    </li>
  </ul>
  <div id="toggleHolding" class="clearfix" style="display: block;">
    <ul class="internalSection clearfix showMore">
      <li class="width60 itemAvailabilityInfo">(2 本, 1 本在架, 0个请求)</li>
    </ul>
  </div>
  <table id="TABLE_DATA_item_list"><tbody>
    <tr class="odd"><td><span class="itemBarcode">C1</span></td><td><span class="itemStatus">在架上</span></td></tr>
    <tr class=""><td><span class="itemBarcode">C2</span></td><td><span class="itemStatus">外借中 - 到期日2027/02/25 23:59:00 CST</span></td></tr>
  </tbody></table>
</body>
</html>"#;
        let report = parse_alma_holdings_html(
            html,
            "21729479710003966",
            "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl",
        );
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.total_copies, 2);
        assert_eq!(report.available_copies, 1);
        assert_eq!(report.requests_count, 0);
        assert_eq!(report.items[0].library_name, "主馆");
        assert_eq!(
            report.items[0].location_name,
            "西馆（逸夫馆）一层科技图书借阅区（西119、西129、西131）"
        );
        assert_eq!(report.items[0].call_number, "N49 W423");
        assert_eq!(
            report.items[0].map_url.as_deref(),
            Some("https://lib.tsinghua.edu.cn/resource/mapkj/mn119.jpg")
        );
    }

    #[test]
    fn parses_single_holding_multivolume_item_list_without_summary() {
        let html = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">
<html xmlns="http://www.w3.org/1999/xhtml">
<body>
  <input type="hidden" id="totalRecordsCount" name="totalRecordsCount" value="2"/>
  <ul class="internalSection clearfix holdingInfo">
    <li class="width60">
      <span class="libraryName itemLibraryName">文科馆 &nbsp;</span>
      <span class="itemLocationName">文科馆 （四层）图书借阅区 &nbsp;</span>
      <span style="font-weight:bold"><span class="itemAccessionNumber">I313.45 D675A2C4 &nbsp;</span></span>
    </li>
  </ul>
  <table id="TABLE_DATA_item_list"><tbody>
    <tr class="odd">
      <td><span class="itemBarcode">C38334298&nbsp;</span></td>
      <td><span class="itemStatus">外借中 - 到期日2027/02/25 23:59:00 CST  (1个请求)&nbsp;</span></td>
    </tr>
    <tr class="">
      <td><span class="itemBarcode">C38334287&nbsp;</span></td>
      <td><span class="itemStatus">在架上&nbsp;</span></td>
    </tr>
  </tbody></table>
</body>
</html>"#;
        let report = parse_alma_holdings_html(
            html,
            "211120859080003966",
            "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl",
        );
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.total_copies, 2);
        assert_eq!(report.available_copies, 1);
        assert_eq!(report.requests_count, 1);
        assert_eq!(report.items[0].library_name, "文科馆");
        assert_eq!(report.items[0].location_name, "文科馆 （四层）图书借阅区");
        assert_eq!(report.items[0].call_number, "I313.45 D675A2C4");
        assert_eq!(report.items[0].availability_text, "(2 本, 1 本在架, 1个请求)");
    }

    #[test]
    fn parses_electronic_only_no_holdings_html_as_empty() {
        let html = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">
<html><body><div class="clearfix getitNoHoldings"><div class="clearfix">无匹配的纸质资源</div></div></body></html>"#;
        let report = parse_alma_holdings_html(
            html,
            "51592930760003966",
            "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl",
        );
        assert!(report.items.is_empty());
        assert_eq!(report.total_copies, 0);
        assert_eq!(report.available_copies, 0);
        assert_eq!(report.requests_count, 0);
    }

    #[test]
    fn normalizes_various_mms_id_formats_and_prefers_physical_in_dedup() {
        assert_eq!(
            normalize_mms_id("alma991023316749203966").as_deref(),
            Some("991023316749203966")
        );
        assert_eq!(
            normalize_mms_id("86THU_ALMA_CN211120859080003966").as_deref(),
            Some("211120859080003966")
        );
        assert_eq!(
            normalize_mms_id("$$V21729479710003966$$O86THU_ALMA_CN21729479710003966").as_deref(),
            Some("21729479710003966")
        );
        assert_eq!(normalize_mms_id("dedupmrg1104412866"), None);

        let body = r#"{
            "code": 200,
            "msg": "请求成功",
            "data": {
                "info": {"total": 1, "first": 1, "last": 1},
                "docs": [{
                    "pnx": {
                        "control": {
                            "recordid": ["dedupmrg1104412866"],
                            "sourcerecordid": [
                                "$$V511052628860003966$$O86THU_ALMA_CN511052628860003966",
                                "$$V21729479710003966$$O86THU_ALMA_CN21729479710003966"
                            ]
                        },
                        "display": {
                            "title": ["一说《三体》"]
                        }
                    },
                    "delivery": {
                        "availability": ["not_restricted", "available_in_my_institution"]
                    }
                }]
            }
        }"#;
        let page = parse_search_page(body, "三体", &DiscoverSearchOptions::default())
            .expect("dedup search page should parse");
        assert_eq!(page.hits.len(), 1);
        assert_eq!(page.hits[0].mms_id.as_deref(), Some("21729479710003966"));
        assert!(
            page.hits[0]
                .getit_url
                .as_deref()
                .is_some_and(|u| u.contains("86THU_INST:21729479710003966"))
        );
    }

    #[tokio::test]
    async fn alma_holdings_accepts_full_html_document_without_session_expired() {
        let html = concat!(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" ",
            "\"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">\r\n",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>",
            "<input type=\"hidden\" id=\"totalRecordsCount\" value=\"2\"/>",
            "<ul class=\"internalSection clearfix holdingInfo\"><li class=\"width60\">",
            "<span class=\"libraryName itemLibraryName\">文科馆 &nbsp;</span>",
            "<span class=\"itemLocationName\">文科馆 （四层）图书借阅区 &nbsp;</span>",
            "<span class=\"itemAccessionNumber\">I313.45 D675A2C4 &nbsp;</span>",
            "</li></ul>",
            "<table id=\"TABLE_DATA_item_list\"><tbody>",
            "<tr class=\"odd\"><td><span class=\"itemBarcode\">C38334298</span></td>",
            "<td><span class=\"itemStatus\">外借中 - 到期日2027/02/25 23:59:00 CST (0个请求)</span></td></tr>",
            "<tr class=\"\"><td><span class=\"itemBarcode\">C38334287</span></td>",
            "<td><span class=\"itemStatus\">外借中 - 到期日2027/02/25 23:59:00 CST (0个请求)</span></td></tr>",
            "</tbody></table></body></html>"
        );
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let transport = CampusHttpTransport::new("thukit-test").unwrap();
        let adapter =
            DiscoverLibAdapter::with_transport(transport, &format!("http://{addr}")).unwrap();
        let url = format!(
            "http://{addr}/view/uresolver/86THU_INST/openurl?rft_dat=ie=86THU_INST:211120859080003966,language=chi,view=86THU&svc_dat=getit&req.skin=86THU_LCL2"
        );
        let report = adapter
            .alma_holdings(&url)
            .await
            .expect("Alma HTML response must never be treated as SessionExpired");
        assert_eq!(report.mms_id, "211120859080003966");
        assert_eq!(report.total_copies, 2);
        assert_eq!(report.available_copies, 0);
        assert_eq!(report.requests_count, 0);
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].library_name, "文科馆");
        assert_eq!(report.items[0].call_number, "I313.45 D675A2C4");
        server.abort();
    }

    #[tokio::test]
    async fn alma_holdings_maps_non_200_to_http_status_not_session_expired() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let body = "<html><body>Rate limited</body></html>";
                let resp = format!(
                    "HTTP/1.1 429 Too Many Requests\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let transport = CampusHttpTransport::new("thukit-test").unwrap();
        let adapter =
            DiscoverLibAdapter::with_transport(transport, &format!("http://{addr}")).unwrap();
        let url = format!(
            "http://{addr}/view/uresolver/86THU_INST/openurl?rft_dat=ie=86THU_INST:211120859080003966"
        );
        let err = adapter
            .alma_holdings(&url)
            .await
            .expect_err("HTTP 429 should return HttpStatus error");
        assert!(!err.is_session_expired());
        assert!(matches!(
            err,
            DiscoverLibError::HttpStatus {
                status: StatusCode::TOO_MANY_REQUESTS
            }
        ));
        server.abort();
    }

    #[test]
    fn parse_search_page_extracts_online_links_and_skips_mms_id_for_cdi_articles() {
        let payload = serde_json::json!({
            "code": 200,
            "data": {
                "info": { "total": 2, "first": 1, "last": 2 },
                "docs": [
                    {
                        "context": "PC",
                        "pnx": {
                            "control": {
                                "recordid": ["TN_cdi_cass_nssd_7000353779"],
                                "sourcerecordid": ["7000353779"]
                            },
                            "display": {
                                "title": ["《白夜行》简析"],
                                "type": ["article"],
                                "creator": ["袁颖"]
                            },
                            "links": {
                                "linktorsrc": [
                                    "$$Uhttps://www.ncpssd.cn/Literature/articleinfo?id=7000353779&type=journalArticle$$EView_record_in_国家哲学社会科学文献中心$$G国家哲学社会科学文献中心"
                                ]
                            }
                        },
                        "delivery": {
                            "availability": ["fulltext_linktorsrc"],
                            "deliveryCategory": ["Remote Search Resource"],
                            "GetIt1": [
                                {
                                    "category": "Remote Search Resource",
                                    "links": [
                                        {
                                            "isLinktoOnline": true,
                                            "link": "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl?svc_dat=viewit&rft_cass_id=7000353779&isCDI=true"
                                        }
                                    ]
                                }
                            ]
                        }
                    },
                    {
                        "context": "PC",
                        "pnx": {
                            "control": {
                                "recordid": ["TN_cdi_wanfang_journals_djwx202304011"],
                                "sourcerecordid": ["djwx202304011"]
                            },
                            "display": {
                                "title": ["东野圭吾《白夜行》作品鉴赏"],
                                "type": ["article"]
                            },
                            "links": {}
                        },
                        "delivery": {
                            "availability": ["fulltext"],
                            "deliveryCategory": ["Remote Search Resource"],
                            "availabilityLinksUrl": [
                                "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl?svc_dat=single_service&rft_wanfj_id=djwx202304011&isCDI=true"
                            ],
                            "GetIt1": [
                                {
                                    "category": "Remote Search Resource",
                                    "links": [
                                        {
                                            "isLinktoOnline": true,
                                            "link": "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl?svc_dat=viewit&rft_wanfj_id=djwx202304011&isCDI=true"
                                        }
                                    ]
                                }
                            ]
                        }
                    }
                ]
            }
        });
        let page = parse_search_page(
            &payload.to_string(),
            "白夜行",
            &DiscoverSearchOptions::default(),
        )
        .unwrap();
        assert_eq!(page.hits.len(), 2);

        // First hit: numeric sourcerecordid on PC record must NOT become an Alma mms_id
        let ncpssd = &page.hits[0];
        assert_eq!(ncpssd.mms_id, None);
        assert_eq!(ncpssd.getit_url, None);
        assert!(ncpssd.online_access);
        assert_eq!(
            ncpssd.online_url.as_deref(),
            Some("https://www.ncpssd.cn/Literature/articleinfo?id=7000353779&type=journalArticle")
        );
        assert_eq!(ncpssd.online_links.len(), 2);
        assert_eq!(ncpssd.online_links[0].label, "国家哲学社会科学文献中心");
        assert!(ncpssd
            .detail_url
            .as_deref()
            .unwrap()
            .contains("docid=TN_cdi_cass_nssd_7000353779"));
        assert!(ncpssd.detail_url.as_deref().unwrap().contains("context=PC"));

        // Second hit: Wanfang article falls back cleanly to Alma single_service + viewit URLs
        let wanfang = &page.hits[1];
        assert_eq!(wanfang.mms_id, None);
        assert_eq!(wanfang.getit_url, None);
        assert!(wanfang.online_access);
        assert_eq!(
            wanfang.online_url.as_deref(),
            Some("https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl?svc_dat=single_service&rft_wanfj_id=djwx202304011&isCDI=true")
        );
        assert_eq!(wanfang.online_links.len(), 2);
    }

    #[test]
    fn parse_search_page_extracts_both_physical_mms_and_online_links_for_hybrid_book() {
        let payload = serde_json::json!({
            "code": 200,
            "data": {
                "info": { "total": 1, "first": 1, "last": 1 },
                "docs": [
                    {
                        "context": "L",
                        "pnx": {
                            "control": {
                                "recordid": ["dedupmrg1433378637"],
                                "sourcerecordid": [
                                    "$$V211100327970003966$$O86THU_ALMA_CN211100327970003966",
                                    "$$V511157223750003966$$O86THU_ALMA_CN511157223750003966"
                                ]
                            },
                            "display": {
                                "title": ["绑架游戏"],
                                "type": ["book"]
                            }
                        },
                        "delivery": {
                            "availability": ["not_restricted", "available_in_my_institution"],
                            "deliveryCategory": ["Alma-E", "Alma-P"],
                            "availabilityLinksUrl": [
                                "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl?svc_dat=viewit&Force_direct=true",
                                ""
                            ],
                            "GetIt1": [
                                {
                                    "category": "Alma-E",
                                    "links": [
                                        {
                                            "isLinktoOnline": true,
                                            "link": "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl?svc_dat=viewit"
                                        }
                                    ]
                                },
                                {
                                    "category": "Alma-P",
                                    "links": [
                                        {
                                            "isLinktoOnline": false,
                                            "link": "https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl?svc_dat=getit&user_ip={{userIp}}"
                                        }
                                    ]
                                }
                            ]
                        }
                    }
                ]
            }
        });
        let page = parse_search_page(
            &payload.to_string(),
            "白夜行",
            &DiscoverSearchOptions::default(),
        )
        .unwrap();
        let hit = &page.hits[0];
        assert_eq!(hit.mms_id.as_deref(), Some("211100327970003966"));
        assert!(hit.getit_url.is_some());
        assert!(hit.online_access);
        assert_eq!(
            hit.online_url.as_deref(),
            Some("https://tsinghua.alma.exlibrisgroup.com.cn/view/uresolver/86THU_INST/openurl?svc_dat=viewit&Force_direct=true")
        );
        assert_eq!(hit.online_links.len(), 2);
        assert!(hit.detail_url.as_deref().unwrap().contains("context=L"));
    }
}
