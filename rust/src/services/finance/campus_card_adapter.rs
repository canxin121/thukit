//! Cookie-aware, read-only campus-card adapter.
//!
//! `campus_card_read` owns the safe request plans and strict record parser;
//! this adapter owns the card service origin, the shared Cookie transport,
//! the account-bound `idserial`, the card SSO handoff profile, and the
//! service's encrypted failure envelope. The runtime performs the identity
//! handoff on the same `CampusHttpTransport`, then calls `probe_session` (or
//! `probe_session_for`) before any business read. A successful HTTP status is
//! never treated as authentication proof by itself.

use std::{fmt, sync::Arc};

use reqwest::{StatusCode, Url};
use serde_json::{Value, json};
use thiserror::Error;

use crate::campus_card_read::{
    CARD_ACCOUNT_PATH, CARD_SESSION_REDIRECT_PATH, CARD_SESSION_USER_PATH, CARD_TRANSACTIONS_PATH,
    CampusCardAccount, CampusCardAccountBinding, CampusCardParseError, CampusCardReadOperation,
    CampusCardTransactionQuery, CampusCardTransactionReport, looks_like_html_response,
    looks_like_login_html_response, parse_card_account_response, parse_card_transactions_response,
};
use crate::campus_card_write::{CampusCardWriteOutcome, CampusCardWritePlan};
use crate::transport::CampusHttpTransport;

/// The identity policy and target used by the current public card client.
///
/// This is a handoff description, not a ticket.  The identity runtime must
/// perform the handoff on its existing authenticated transport; this adapter
/// never accepts or returns the resulting ticket or cookie.
pub const CAMPUS_CARD_SSO_POLICY: &str = "card";
pub const CAMPUS_CARD_SSO_TARGET: &str = "eea30cbedcaf97c69d28b2d92f22a259/0?/userindex";

const DEFAULT_USER_AGENT: &str = "ThuKit/0.1.0 campus-card-read";
const SESSION_PATH: &str = CARD_SESSION_USER_PATH;
const ACCOUNT_PATH: &str = CARD_ACCOUNT_PATH;
const TRANSACTIONS_PATH: &str = CARD_TRANSACTIONS_PATH;

/// A safe description that lets the runtime perform the card SSO handoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CampusCardSsoProfile {
    pub identity_policy: &'static str,
    pub identity_target: &'static str,
}

impl CampusCardSsoProfile {
    pub const fn standard() -> Self {
        Self {
            identity_policy: CAMPUS_CARD_SSO_POLICY,
            identity_target: CAMPUS_CARD_SSO_TARGET,
        }
    }
}

/// Configuration for the direct card-service origin.
///
/// `base_url` is kept in Rust and is never part of a bridge DTO.  A deployment
/// can use a direct card origin or a WebVPN mapped origin as long as it stays
/// on one origin and the caller has already established the card SSO cookie.
#[derive(Clone, PartialEq, Eq)]
pub struct CampusCardAdapterConfig {
    base_url: Url,
    user_agent: String,
    sso: CampusCardSsoProfile,
}

impl fmt::Debug for CampusCardAdapterConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampusCardAdapterConfig")
            .field("base_url", &self.base_url.origin().ascii_serialization())
            .field("user_agent", &self.user_agent)
            .field("sso", &self.sso)
            .finish()
    }
}

impl CampusCardAdapterConfig {
    pub fn new(base_url: &str) -> Result<Self, CampusCardAdapterError> {
        Self::with_user_agent(base_url, DEFAULT_USER_AGENT)
    }

    pub fn with_user_agent(
        base_url: &str,
        user_agent: impl Into<String>,
    ) -> Result<Self, CampusCardAdapterError> {
        let base_url = Url::parse(base_url).map_err(|_| CampusCardAdapterError::InvalidConfig)?;
        if base_url.host_str().is_none()
            || !matches!(base_url.scheme(), "https" | "http")
            || !base_url.username().is_empty()
            || base_url.password().is_some()
            || base_url.query().is_some()
            || base_url.fragment().is_some()
            || !safe_base_path(base_url.path())
        {
            return Err(CampusCardAdapterError::InvalidConfig);
        }

        let user_agent = user_agent.into();
        if user_agent.trim().is_empty() || user_agent.chars().any(char::is_control) {
            return Err(CampusCardAdapterError::InvalidConfig);
        }

        Ok(Self {
            base_url,
            user_agent,
            sso: CampusCardSsoProfile::standard(),
        })
    }

    pub fn with_sso_profile(mut self, sso: CampusCardSsoProfile) -> Self {
        self.sso = sso;
        self
    }

    pub fn sso_profile(&self) -> CampusCardSsoProfile {
        self.sso
    }

    pub fn base_origin(&self) -> String {
        self.base_url.origin().ascii_serialization()
    }
}

/// Stable, body-free adapter failures.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CampusCardAdapterError {
    #[error("campus card adapter configuration is invalid")]
    InvalidConfig,

    #[error("campus card request could not be sent")]
    Transport,

    #[error("campus card service returned HTTP status {status}")]
    HttpStatus { status: u16 },

    #[error("campus card response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("campus card response ended outside the configured service path")]
    UnexpectedPath,

    #[error("campus card session has expired or is not established")]
    SessionExpired,

    #[error("campus card session probe response is invalid")]
    InvalidSessionResponse,

    #[error("campus card response does not match the expected JSON protocol")]
    UnexpectedResponse,

    #[error("campus card response used an unexpected redirect")]
    UnexpectedRedirect,

    #[error("campus card encrypted failure response is invalid")]
    InvalidEncryptedPayload,

    #[error("campus card service returned an encrypted failure")]
    EncryptedServiceFailure,

    #[error("campus card protocol response could not be parsed: {0}")]
    Parse(#[from] CampusCardParseError),

    #[error("campus card session account does not match the authenticated account")]
    AccountMismatch,

    /// The card service answered a state change with its own encrypted refusal.
    ///
    /// The service's failure branch is encrypted and its plaintext is kept
    /// nowhere, so this variant carries no message and no payload.  It exists to
    /// say "the service declined" as opposed to "the answer could not be read",
    /// which is the difference between a write that did not happen and a write
    /// whose effect is unknown.  The reason is deliberately not a field: the
    /// refusal text is the service's own and would otherwise travel into a log.
    #[error("campus card service refused the state change")]
    Refused,
}

impl CampusCardAdapterError {
    pub(crate) fn diagnostic_code(&self) -> &'static str {
        use CampusCardParseError as Parse;
        match self {
            Self::InvalidConfig => "card_read_config",
            Self::Transport => "card_read_transport",
            Self::HttpStatus { .. } => "card_read_http",
            Self::UnexpectedOrigin => "card_read_origin",
            Self::UnexpectedPath => "card_read_path",
            Self::SessionExpired => "card_read_session_expired",
            Self::InvalidSessionResponse => "card_read_probe_format",
            Self::UnexpectedResponse => "card_read_non_json",
            Self::UnexpectedRedirect => "card_read_redirect",
            Self::InvalidEncryptedPayload => "card_read_encrypted_format",
            Self::EncryptedServiceFailure => "card_read_encrypted_rejection",
            // The write half reports the same service refusal under a name that
            // says a state change was declined rather than a read rejected, so
            // the runtime's card failure code and the caller's error code can
            // tell the two apart without sharing a code.
            Self::Refused => "card_write_refused",
            Self::AccountMismatch | Self::Parse(Parse::AccountMismatch) => {
                "card_read_account_mismatch"
            }
            Self::Parse(error) => match error {
                Parse::MalformedJson => "card_read_json",
                Parse::HtmlResponse => "card_read_non_json",
                Parse::MalformedEnvelope => "card_read_envelope",
                Parse::SessionExpired => "card_read_session_expired",
                Parse::OuterFailure => "card_read_rejected",
                Parse::MissingResultData => "card_read_result_missing",
                Parse::UnexpectedResultData { .. }
                | Parse::InvalidShape { .. }
                | Parse::InvalidTransactionRow { .. } => "card_read_shape",
                Parse::MissingField { .. } => "card_read_field_missing",
                Parse::InvalidText { .. } => "card_read_text",
                Parse::InvalidCents { .. } => "card_read_cents",
                Parse::InvalidNumber { .. } => "card_read_number",
                Parse::EmptyCardInfos => "card_read_no_card",
                Parse::InvalidTransactionDate { .. } => "card_read_date",
                Parse::TransactionOutsideRequestedRange { .. } => "card_read_date_range",
                Parse::AccountMismatch => "card_read_account_mismatch",
            },
        }
    }

    pub(crate) fn trace_read_failure(&self, operation: &'static str) {
        let field = match self {
            Self::Parse(
                CampusCardParseError::MissingField { field }
                | CampusCardParseError::InvalidShape { field }
                | CampusCardParseError::InvalidText { field }
                | CampusCardParseError::InvalidCents { field, .. }
                | CampusCardParseError::InvalidNumber { field, .. },
            ) => Some(*field),
            _ => None,
        };
        let data_field = match field {
            Some(crate::campus_card_read::CampusCardField::AccountId) => "account_id",
            Some(crate::campus_card_read::CampusCardField::Username) => "display_name",
            Some(crate::campus_card_read::CampusCardField::DepartmentName) => "department_name",
            Some(crate::campus_card_read::CampusCardField::DepartmentId) => "department_id",
            Some(crate::campus_card_read::CampusCardField::BalanceCents) => "balance_cents",
            Some(crate::campus_card_read::CampusCardField::AmountCents) => "amount_cents",
            Some(crate::campus_card_read::CampusCardField::PostBalanceCents) => {
                "post_balance_cents"
            }
            Some(crate::campus_card_read::CampusCardField::DailyLimitCents) => "daily_limit_cents",
            Some(crate::campus_card_read::CampusCardField::OneTimeLimitCents) => {
                "single_limit_cents"
            }
            Some(crate::campus_card_read::CampusCardField::CardStatus) => "card_status",
            Some(crate::campus_card_read::CampusCardField::CardId) => "card_id",
            Some(crate::campus_card_read::CampusCardField::Gender) => "gender",
            Some(crate::campus_card_read::CampusCardField::EffectiveAt) => "effective_date",
            Some(crate::campus_card_read::CampusCardField::ValidUntil) => "valid_until",
            Some(crate::campus_card_read::CampusCardField::LastTransactionAt) => {
                "last_transaction_date"
            }
            Some(crate::campus_card_read::CampusCardField::Summary) => "transaction_summary",
            Some(crate::campus_card_read::CampusCardField::OccurredAt) => "transaction_date",
            Some(crate::campus_card_read::CampusCardField::MerchantAddress) => "merchant_address",
            Some(crate::campus_card_read::CampusCardField::MerchantName) => "merchant_name",
            Some(crate::campus_card_read::CampusCardField::TransactionName) => "transaction_name",
            Some(_) => "other_field",
            None => "not_applicable",
        };
        tracing::warn!(target:"thukit::api",event="card_read_failure",service="campus_card",operation,reason=self.diagnostic_code(),data_field);
    }
}

/// A live card-service capability.  Its account serial is private and its
/// cookie jar is held by the caller-provided transport.
pub struct CampusCardSession {
    account_serial: String,
    owner: Arc<()>,
}

impl fmt::Debug for CampusCardSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampusCardSession")
            .field("account_serial", &"[redacted]")
            .finish()
    }
}

impl CampusCardSession {
    pub fn is_authenticated(&self) -> bool {
        !self.account_serial.is_empty()
    }
}

/// Read-only card client.  It never creates a second transport, so the
/// caller can hand it the same Cookie-aware transport used for identity SSO.
#[derive(Clone)]
pub struct CampusCardClient {
    config: CampusCardAdapterConfig,
    transport: CampusHttpTransport,
    session_owner: Arc<()>,
}

impl fmt::Debug for CampusCardClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampusCardClient")
            .field("config", &self.config)
            .field("transport", &"[cookie-aware transport]")
            .finish()
    }
}

impl CampusCardClient {
    pub fn new(
        config: CampusCardAdapterConfig,
        transport: CampusHttpTransport,
    ) -> Result<Self, CampusCardAdapterError> {
        Ok(Self {
            config,
            transport,
            session_owner: Arc::new(()),
        })
    }

    pub fn config(&self) -> &CampusCardAdapterConfig {
        &self.config
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Verifies that the card SSO cookie resolves to a non-empty account.
    ///
    /// This is intentionally separate from `read_account`: a successful HTTP
    /// response or an existing identity session alone does not prove that the
    /// card service session is valid.
    pub async fn probe_session(&self) -> Result<CampusCardSession, CampusCardAdapterError> {
        self.probe_session_detailed().await.map_err(map_probe_error)
    }

    pub(crate) async fn probe_session_detailed(&self) -> Result<CampusCardSession, CampusCardAdapterError> {
        let result = self.post_json(SESSION_PATH, json!({})).await?;
        let result_data = decode_result_data(&result.body)?;
        let object = result_data
            .as_object()
            .ok_or(CampusCardAdapterError::InvalidSessionResponse)?;
        let account_binding = object
            .get("loginuser")
            .and_then(probe_account_binding)
            .ok_or(CampusCardAdapterError::InvalidSessionResponse)?;

        Ok(CampusCardSession {
            // Store the constructor's normalized value, rather than the raw
            // server string. This keeps every later idserial body identical
            // to the value used for account binding.
            account_serial: account_binding.as_str().to_owned(),
            owner: Arc::clone(&self.session_owner),
        })
    }

    /// Probes and binds the card session to the active identity account.
    pub async fn probe_session_for(
        &self,
        expected_account: &CampusCardAccountBinding,
    ) -> Result<CampusCardSession, CampusCardAdapterError> {
        let session = self.probe_session().await?;
        if !expected_account.matches(&session.account_serial) {
            return Err(CampusCardAdapterError::AccountMismatch);
        }
        Ok(session)
    }

    /// Exactly one read-only probe, preserving body-free typed errors for
    /// the Runtime's fixed diagnostic codes instead of collapsing envelopes
    /// and account-field errors into one misleading "missing account" state.
    pub(crate) async fn probe_session_for_diagnostic(
        &self,
        expected_account: &CampusCardAccountBinding,
    ) -> Result<CampusCardSession, CampusCardAdapterError> {
        let session = self.probe_session_detailed().await?;
        if !expected_account.matches(&session.account_serial) {
            return Err(CampusCardAdapterError::AccountMismatch);
        }
        Ok(session)
    }

    /// Reads balance/card metadata after a successful session probe.
    pub async fn read_account(
        &self,
        session: &CampusCardSession,
    ) -> Result<CampusCardAccount, CampusCardAdapterError> {
        self.read_account_for(session, None).await
    }

    /// Reads account metadata and verifies the response account binding.
    pub async fn read_account_for(
        &self,
        session: &CampusCardSession,
        expected_account: Option<&CampusCardAccountBinding>,
    ) -> Result<CampusCardAccount, CampusCardAdapterError> {
        self.ensure_session_owner(session)?;
        let session_account = session.account_binding()?;
        if expected_account.is_some_and(|expected| !expected.matches(&session.account_serial)) {
            return Err(CampusCardAdapterError::AccountMismatch);
        }
        let result = self
            .post_json(ACCOUNT_PATH, json!({"idserial": session.account_serial}))
            .await?;
        let envelope = decode_success_envelope(&result.body, CampusCardReadOperation::ReadAccount)?;
        // Always bind the returned business record to the account proven by
        // getUserInfoFromToken. The optional argument is an additional
        // caller-side binding, never a substitute for this check.
        parse_card_account_response(&envelope, Some(&session_account)).map_err(
            |error| match error {
                CampusCardParseError::AccountMismatch => CampusCardAdapterError::AccountMismatch,
                other => CampusCardAdapterError::Parse(other),
            },
        )
    }

    /// Reads a bounded transaction page.  The raw account serial remains in
    /// this method and is never included in the returned report.
    pub async fn read_transactions(
        &self,
        session: &CampusCardSession,
        query: &CampusCardTransactionQuery,
    ) -> Result<CampusCardTransactionReport, CampusCardAdapterError> {
        self.ensure_session_owner(session)?;
        // Keep this check even though the serial is private and is created by
        // probe_session. It makes the invariant explicit at every business
        // boundary and turns an impossible/corrupt session into expiry rather
        // than issuing an account-less request.
        session.account_binding()?;
        let body = json!({
            "idserial": session.account_serial,
            "starttime": query.start_date().as_str(),
            "endtime": query.end_date().as_str(),
            "tradetype": query.transaction_type().wire_value(),
            "pageSize": query.page_size(),
            "pageNumber": query.page_number(),
        });
        let result = self.post_json(TRANSACTIONS_PATH, body).await?;
        let envelope =
            decode_success_envelope(&result.body, CampusCardReadOperation::ReadTransactions)?;
        let report = parse_card_transactions_response(&envelope)?;
        let start = chrono::NaiveDate::parse_from_str(query.start_date().as_str(), "%Y-%m-%d")
            .expect("CampusCardTransactionQuery validates the start date");
        let end = chrono::NaiveDate::parse_from_str(query.end_date().as_str(), "%Y-%m-%d")
            .expect("CampusCardTransactionQuery validates the end date");
        for (row, transaction) in report.transactions.iter().enumerate() {
            let date = crate::campus_card_read::transaction_local_date(&transaction.occurred_at)
                .ok_or(CampusCardParseError::InvalidTransactionDate { row })?;
            let min_allowed = start.pred_opt().unwrap_or(start);
            let max_allowed = end.succ_opt().unwrap_or(end);
            if date < min_allowed || date > max_allowed {
                // Filtering here would hide a backend that ignored the date
                // selector and could make an incomplete page appear final.
                return Err(CampusCardParseError::TransactionOutsideRequestedRange { row }.into());
            }
        }
        Ok(report)
    }

    /// Returns the card id of the account's first card.
    ///
    /// The identifier is read from a fresh account response and returned only to
    /// this crate, so the spending-limit write can be built without the value ever
    /// entering a plan, a DTO or a log.  The card id is a card identifier rather
    /// than a credential, but it is still never cached: a re-issued card must not
    /// let a write address the old one.
    pub(crate) async fn read_card_id(
        &self,
        session: &CampusCardSession,
    ) -> Result<String, CampusCardAdapterError> {
        self.ensure_session_owner(session)?;
        let session_account = session.account_binding()?;
        let result = self
            .post_json(ACCOUNT_PATH, json!({"idserial": session.account_serial}))
            .await?;
        let result_data = decode_result_data(&result.body)?;
        // Validate the same way the account read does — the response must be a
        // full account record bound to the proven session account — before the
        // card id is taken out of it. A response for another account must not be
        // able to supply the card id of a write.
        let envelope = json!({
            "success": true,
            "resultData": result_data,
            "data": null,
            "operation": CampusCardReadOperation::ReadAccount,
        })
        .to_string();
        parse_card_account_response(&envelope, Some(&session_account)).map_err(
            |error| match error {
                CampusCardParseError::AccountMismatch => CampusCardAdapterError::AccountMismatch,
                other => CampusCardAdapterError::Parse(other),
            },
        )?;
        let account = result_data
            .as_object()
            .ok_or(CampusCardAdapterError::UnexpectedResponse)?;
        crate::campus_card_read::first_card_id(account).map_err(CampusCardAdapterError::Parse)
    }

    fn ensure_session_owner(
        &self,
        session: &CampusCardSession,
    ) -> Result<(), CampusCardAdapterError> {
        if Arc::ptr_eq(&self.session_owner, &session.owner) {
            Ok(())
        } else {
            Err(CampusCardAdapterError::SessionExpired)
        }
    }

    async fn post_json(
        &self,
        path: &str,
        body: Value,
    ) -> Result<CardHttpResponse, CampusCardAdapterError> {
        let endpoint = self.endpoint(path)?;
        let expected_path = endpoint.path().to_owned();
        let response = self
            .transport
            .send(
                self.transport
                    .client()
                    .post(endpoint)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .header(reqwest::header::ACCEPT, "application/json")
                    .json(&body),
            )
            .await
            .map_err(|_| CampusCardAdapterError::Transport)?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|_| CampusCardAdapterError::Transport)?;
        if !same_origin(&self.config.base_url, &final_url)
            || redirect_location.as_deref().is_some_and(|location| {
                redirect_leaves_origin(&self.config.base_url, &final_url, location)
            })
        {
            return Err(CampusCardAdapterError::UnexpectedOrigin);
        }

        // Only an explicit card-portal handoff route is evidence that the
        // card session has expired. A same-origin 302 to an unrelated page, or
        // a 200 HTML maintenance/login-looking document on the JSON endpoint,
        // is a protocol/path failure and must remain distinguishable.
        if is_explicit_session_redirect(&self.config.base_url, &final_url)
            || redirect_location.as_deref().is_some_and(|location| {
                resolve_location(&final_url, location)
                    .ok()
                    .is_some_and(|target| {
                        same_origin(&self.config.base_url, &target)
                            && is_explicit_session_redirect(&self.config.base_url, &target)
                    })
            })
        {
            return Err(CampusCardAdapterError::SessionExpired);
        }

        if status.is_redirection() {
            return Err(CampusCardAdapterError::UnexpectedRedirect);
        }

        let location_outside_path = redirect_location
            .as_deref()
            .and_then(|location| resolve_location(&final_url, location).ok())
            .is_some_and(|location| {
                same_origin(&self.config.base_url, &location)
                    && !path_within_base(&self.config.base_url, &location)
            });
        if !path_within_base(&self.config.base_url, &final_url) || location_outside_path {
            return Err(CampusCardAdapterError::UnexpectedPath);
        }
        // The card service shares its origin with multiple JSON routes. A
        // valid envelope from a different route is not a proof for the
        // operation that was requested.
        if final_url.path() != expected_path {
            return Err(CampusCardAdapterError::UnexpectedPath);
        }

        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(CampusCardAdapterError::SessionExpired);
        }

        // The reference client accepts only the two success statuses used by
        // this legacy service. A 202/204 with an empty body must not become a
        // successful account or an empty transaction list.
        if status != StatusCode::OK && status != StatusCode::CREATED {
            return Err(CampusCardAdapterError::HttpStatus {
                status: status.as_u16(),
            });
        }
        Ok(CardHttpResponse { body })
    }

    /// Dispatches one card state change exactly once and reports what the
    /// service said about it.
    ///
    /// Everything about this method serves one rule: the request leaves once.  It
    /// is built with the session-bound `idserial` (and, for the limit route, the
    /// card id read from a fresh account response), handed to
    /// `CampusHttpTransport::execute_once_exclusive`, which takes the whole
    /// request gate and returns the first response without following a redirect,
    /// and then judged.  A dispatch error, a redirect, a status this service does
    /// not use for success, a route that is not the one that was asked for, or a
    /// body this module cannot read all leave the effect unknown, and an unknown
    /// effect is never re-sent: a second send of a request whose effect is unknown
    /// is a replay of it.
    ///
    /// The one exception is the service's own refusal, which is a definite answer
    /// that nothing was applied and is reported as such rather than as unknown.
    pub(crate) async fn execute_write(
        &self,
        session: &CampusCardSession,
        plan: &CampusCardWritePlan,
    ) -> Result<CampusCardWriteOutcome, CampusCardAdapterError> {
        self.ensure_session_owner(session)?;
        // Keep the binding check at the business boundary even though the serial
        // is private: an impossible or corrupt session must become expiry rather
        // than an account-less state change.
        session.account_binding()?;
        let card_id = if plan.needs_card_id() {
            Some(self.read_card_id(session).await?)
        } else {
            None
        };
        let body = plan.body_json(session.account_serial.as_str(), card_id.as_deref());
        let endpoint = self.endpoint(plan.path())?;
        let expected_path = endpoint.path().to_owned();
        let request = self
            .transport
            .client()
            .post(endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, "application/json")
            .json(&body)
            .build()
            .map_err(|_| CampusCardAdapterError::InvalidConfig)?;
        drop(body);
        let response = match self
            .transport
            .execute_once_exclusive(self.transport.client(), request)
            .await
        {
            Ok(response) => response,
            Err(_error) => {
                // The request was built and handed to the transport, so a failure
                // here cannot be told apart from a dispatch whose answer was lost.
                // Nothing is sent again. The transport error is deliberately
                // dropped: it may name the request URL, and this body carried a
                // password.
                return Ok(CampusCardWriteOutcome::Unrecognized);
            }
        };
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body =
            match crate::telemetry::timing::read_bounded_bytes(response, MAX_WRITE_RESPONSE_BYTES)
                .await
            {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(_error) => {
                    // The request has already left, so an oversized or truncated
                    // answer leaves the outcome unknown rather than failed.
                    return Ok(CampusCardWriteOutcome::Unrecognized);
                }
            };
        let cross_origin = !same_origin(&self.config.base_url, &final_url)
            || redirect_location.as_deref().is_some_and(|location| {
                redirect_leaves_origin(&self.config.base_url, &final_url, location)
            });
        if cross_origin {
            // This is the one answer that is neither a refusal nor an unknown
            // effect: the response came from somewhere this deployment does not
            // own, so it is not evidence about the card at all.
            return Err(CampusCardAdapterError::UnexpectedOrigin);
        }
        let location_target = redirect_location
            .as_deref()
            .and_then(|location| resolve_location(&final_url, location).ok());
        let login_redirect = redirect_location.is_some()
            && (is_explicit_session_redirect(&self.config.base_url, &final_url)
                || location_target.as_ref().is_some_and(|target| {
                    same_origin(&self.config.base_url, target)
                        && is_explicit_session_redirect(&self.config.base_url, target)
                })
                || location_target
                    .as_ref()
                    .is_some_and(|target| !same_origin(&self.config.base_url, target)));
        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || login_redirect
            || matches!(
                crate::campus_html::classify_page(&body),
                crate::campus_html::PageClass::Login | crate::campus_html::PageClass::Expired
            )
            || (redirect_location.is_none() && contains_session_marker(&body))
        {
            // A card-portal handoff, a WebVPN login page and an HTTP-200
            // session-expiry page are all the deployment saying the session is
            // gone. None of them is dispatch evidence, so nothing was applied.
            return Ok(CampusCardWriteOutcome::LoginRequired);
        }
        if status.is_redirection()
            || !status.is_success()
            || final_url.path() != expected_path
            || location_target.as_ref().is_some_and(|target| {
                same_origin(&self.config.base_url, target)
                    && !path_within_base(&self.config.base_url, target)
            })
            || !path_within_base(&self.config.base_url, &final_url)
        {
            // A status this service does not use for success (including the 201
            // the read half accepts: a state change that answers 201 has not told
            // this module whether it was applied), a redirect this module did not
            // follow, or a page for another route. The effect is unknown, and it
            // is never re-sent.
            return Ok(CampusCardWriteOutcome::Unrecognized);
        }
        Ok(classify_card_write(&body, plan))
    }

    fn endpoint(&self, path: &str) -> Result<Url, CampusCardAdapterError> {
        if !path.starts_with('/')
            || path.contains(['?', '#'])
            || path.contains("..")
            || path.contains("://")
            || path.chars().any(char::is_control)
        {
            return Err(CampusCardAdapterError::InvalidConfig);
        }
        let mut endpoint = self.config.base_url.clone();
        let base_path = endpoint.path().trim_end_matches('/');
        endpoint.set_path(&format!("{base_path}{path}"));
        endpoint.set_query(None);
        endpoint.set_fragment(None);
        Ok(endpoint)
    }
}

fn same_origin(base_url: &Url, candidate: &Url) -> bool {
    base_url.scheme() == candidate.scheme()
        && base_url.host_str() == candidate.host_str()
        && base_url.port_or_known_default() == candidate.port_or_known_default()
        && candidate.username().is_empty()
        && candidate.password().is_none()
}

fn redirect_leaves_origin(base_url: &Url, response_url: &Url, location: &str) -> bool {
    let Ok(candidate) = resolve_location(response_url, location) else {
        return true;
    };
    !same_origin(base_url, &candidate)
}

fn resolve_location(response_url: &Url, location: &str) -> Result<Url, ()> {
    if invalid_percent_encoding(location) {
        return Err(());
    }
    Url::parse(location)
        .or_else(|_| response_url.join(location))
        .map_err(|_| ())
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

fn path_within_base(base_url: &Url, candidate: &Url) -> bool {
    let base_path = base_url.path().trim_end_matches('/');
    base_path.is_empty()
        || base_path == "/"
        || candidate.path() == base_path
        || candidate.path().starts_with(&format!("{base_path}/"))
}

fn is_explicit_session_redirect(base_url: &Url, url: &Url) -> bool {
    if !same_origin(base_url, url) {
        return false;
    }

    let base_path = base_url.path().trim_end_matches('/');
    let candidate_path = url.path().trim_end_matches('/');
    let expected_path = if base_path.is_empty() {
        CARD_SESSION_REDIRECT_PATH
    } else {
        // A configured WebVPN-mapped card origin may have a path prefix. Keep
        // the explicit route relative to that prefix instead of accepting a
        // similarly named route elsewhere on the same host.
        return candidate_path == format!("{base_path}{CARD_SESSION_REDIRECT_PATH}");
    };
    candidate_path == expected_path
}

struct CardHttpResponse {
    body: String,
}

/// The largest card write answer this module will read.
///
/// A card state change answers with a short JSON envelope. A deployment that
/// answers with something else — a document, a portal page, or an unbounded
/// stream — has not confirmed anything, and reading it without a bound would let
/// one refused write decide how much memory the process spends.
const MAX_WRITE_RESPONSE_BYTES: usize = 64 * 1024;

impl CampusCardSession {
    pub(crate) fn account_serial(&self) -> &str {
        &self.account_serial
    }

    fn account_binding(&self) -> Result<CampusCardAccountBinding, CampusCardAdapterError> {
        CampusCardAccountBinding::new(&self.account_serial)
            .map_err(|_| CampusCardAdapterError::SessionExpired)
    }
}

/// Decodes the card service's outer success envelope, including its legacy
/// AES-128-ECB/PKCS#7 failure fallback.  The decrypted data is immediately
/// reduced to a `resultData` value and never leaves this function as an error
/// or debug payload.
fn probe_account_binding(value: &Value) -> Option<CampusCardAccountBinding> {
    match value {
        Value::String(value) => CampusCardAccountBinding::new(value).ok(),
        // Match the business idserial parser's lossless identifier handling,
        // not JS floating-point coercion. Booleans/floats/negative/zero and
        // null cannot establish an authenticated student account.
        Value::Number(value) => value
            .as_u64()
            .filter(|value| *value > 0)
            .and_then(|value| CampusCardAccountBinding::new(&value.to_string()).ok()),
        _ => None,
    }
}

fn decode_result_data(body: &str) -> Result<Value, CampusCardAdapterError> {
    let body = body.strip_prefix('\u{feff}').unwrap_or(body).trim();
    let root: Value = crate::campus_card_read::parse_card_json(body).map_err(|error| {
        if matches!(error, CampusCardParseError::MalformedJson)
            && (looks_like_login_html_response(body) || contains_session_marker(body))
        {
            CampusCardAdapterError::SessionExpired
        } else if looks_like_html_response(body) {
            CampusCardAdapterError::UnexpectedResponse
        } else {
            CampusCardAdapterError::Parse(error)
        }
    })?;
    let object = root.as_object().ok_or(CampusCardAdapterError::Parse(
        CampusCardParseError::MalformedEnvelope,
    ))?;
    // THUInfo decrypts `data` whenever the clear success branch is absent.
    // Missing/null/false/zero can designate an encrypted transport envelope;
    // the decrypted inner envelope must still contain boolean success=true.
    let success = match object.get("success") {
        Some(Value::Bool(true)) => true,
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) if number.as_i64() == Some(0) => false,
        _ => {
            return Err(CampusCardAdapterError::Parse(
                CampusCardParseError::MalformedEnvelope,
            ));
        }
    };
    if !success && object_has_session_failure_marker(object) {
        return Err(CampusCardAdapterError::SessionExpired);
    }
    if success {
        return object
            .get("resultData")
            .filter(|value| !value.is_null())
            .cloned()
            .ok_or(CampusCardAdapterError::Parse(
                CampusCardParseError::MissingResultData,
            ));
    }

    let Some(data) = object.get("data").and_then(Value::as_str) else {
        return Err(map_plain_failure(body));
    };
    if contains_session_marker(data) {
        return Err(CampusCardAdapterError::SessionExpired);
    }
    let decrypted = decrypt_card_failure(data)?;
    let nested: Value =
        crate::campus_card_read::parse_card_json(&decrypted).map_err(|error| match error {
            CampusCardParseError::MalformedJson => CampusCardAdapterError::InvalidEncryptedPayload,
            other => CampusCardAdapterError::Parse(other),
        })?;
    let nested_object = nested
        .as_object()
        .ok_or(CampusCardAdapterError::InvalidEncryptedPayload)?;
    if nested_object.get("success").and_then(Value::as_bool) != Some(true) {
        if object_has_session_failure_marker(nested_object) {
            return Err(CampusCardAdapterError::SessionExpired);
        }
        return Err(CampusCardAdapterError::EncryptedServiceFailure);
    }
    nested_object
        .get("resultData")
        .filter(|value| !value.is_null())
        .cloned()
        .ok_or(CampusCardAdapterError::Parse(
            CampusCardParseError::MissingResultData,
        ))
}

/// Reads a card state change's answer.
///
/// The service answers on the read half's own envelope, so this decodes it the
/// same way `decode_result_data` does and then maps the outcome instead of an
/// error: the service's own refusal is a definite answer, while everything else
/// this function cannot read is an unknown effect.  The `plan` is used only for
/// the diagnostic below, which names the operation and never the body.
fn classify_card_write(body: &str, plan: &CampusCardWritePlan) -> CampusCardWriteOutcome {
    let outcome = read_card_write_outcome(body);
    if matches!(
        outcome,
        CampusCardWriteOutcome::Unrecognized | CampusCardWriteOutcome::LoginRequired
    ) {
        tracing::warn!(
            target: "thukit::api",
            event = "card_write_unconfirmed",
            service = "campus_card",
            operation = plan.operation().as_str(),
            reason = match outcome {
                CampusCardWriteOutcome::LoginRequired => "card_write_session_expired",
                _ => "card_write_unreadable",
            }
        );
    }
    outcome
}

fn read_card_write_outcome(body: &str) -> CampusCardWriteOutcome {
    let body = body.strip_prefix('\u{feff}').unwrap_or(body).trim();
    if body.is_empty() || looks_like_html_response(body) {
        return CampusCardWriteOutcome::Unrecognized;
    }
    let Ok(root) = crate::campus_card_read::parse_card_json(body) else {
        return CampusCardWriteOutcome::Unrecognized;
    };
    let Some(object) = root.as_object() else {
        return CampusCardWriteOutcome::Unrecognized;
    };
    let success = match object.get("success") {
        Some(Value::Bool(true)) => true,
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) if number.as_i64() == Some(0) => false,
        _ => return CampusCardWriteOutcome::Unrecognized,
    };
    if success {
        return match object.get("resultData") {
            // The read half treats a missing `resultData` as a protocol failure;
            // a state change has strictly less evidence than a read, so a missing
            // payload is an unknown effect and never an acceptance.
            None | Some(Value::Null) => CampusCardWriteOutcome::Unrecognized,
            Some(result_data) => judge_card_write_payload(result_data, object),
        };
    }
    if object_has_session_failure_marker(object) {
        return CampusCardWriteOutcome::LoginRequired;
    }
    let Some(data) = object.get("data").and_then(Value::as_str) else {
        // A plain failure envelope with no session marker and no payload: the
        // service declined, and its reason is not readable without the key the
        // runtime does not hold for this envelope shape.
        return CampusCardWriteOutcome::Refused;
    };
    if contains_session_marker(data) {
        return CampusCardWriteOutcome::LoginRequired;
    }
    match decrypt_card_failure(data) {
        Ok(decrypted) => match crate::campus_card_read::parse_card_json(&decrypted) {
            Ok(nested) => match nested.as_object() {
                Some(nested) if nested.get("success").and_then(Value::as_bool) == Some(true) => {
                    match nested.get("resultData") {
                        Some(result_data) if !result_data.is_null() => {
                            judge_card_write_payload(result_data, nested)
                        }
                        _ => CampusCardWriteOutcome::Unrecognized,
                    }
                }
                Some(nested) => {
                    if object_has_session_failure_marker(nested) {
                        CampusCardWriteOutcome::LoginRequired
                    } else {
                        // The service's encrypted refusal.  It is the definite
                        // "this did not happen" answer, and its plaintext — which
                        // is the service's own wording — is dropped here rather
                        // than carried into an error, a log or a DTO.
                        CampusCardWriteOutcome::Refused
                    }
                }
                None => CampusCardWriteOutcome::Unrecognized,
            },
            Err(_) => CampusCardWriteOutcome::Unrecognized,
        },
        Err(_) => CampusCardWriteOutcome::Unrecognized,
    }
}

fn judge_card_write_payload(
    result_data: &Value,
    envelope: &serde_json::Map<String, Value>,
) -> CampusCardWriteOutcome {
    if crate::campus_card_write::result_data_reports_refusal(result_data)
        || crate::campus_card_write::result_data_has_failure_marker(result_data)
        || object_has_session_failure_marker(envelope)
    {
        return CampusCardWriteOutcome::Refused;
    }
    if crate::campus_card_write::result_data_is_readable(result_data) {
        CampusCardWriteOutcome::Accepted
    } else {
        // A successful envelope whose payload is a scalar has not described a
        // state change, so it is not accepted.
        CampusCardWriteOutcome::Unrecognized
    }
}

fn decode_success_envelope(
    body: &str,
    operation: CampusCardReadOperation,
) -> Result<String, CampusCardAdapterError> {
    let result_data = match decode_result_data(body) {
        Ok(data) => data,
        // Empty custom date ranges may return `{"success": true, "resultData": null}`
        // from the card backend; treat that as an empty transaction page rather
        // than a protocol error.
        Err(CampusCardAdapterError::Parse(CampusCardParseError::MissingResultData))
            if operation == CampusCardReadOperation::ReadTransactions =>
        {
            json!({ "rows": [] })
        }
        Err(err) => return Err(err),
    };
    Ok(json!({
        "success": true,
        "resultData": result_data,
        "data": null,
        "operation": operation,
    })
    .to_string())
}

fn map_plain_failure(body: &str) -> CampusCardAdapterError {
    match parse_card_transactions_response(body) {
        Err(CampusCardParseError::SessionExpired) => CampusCardAdapterError::SessionExpired,
        Err(CampusCardParseError::HtmlResponse) => CampusCardAdapterError::UnexpectedResponse,
        Err(error) => CampusCardAdapterError::Parse(error),
        Ok(_) => CampusCardAdapterError::Parse(CampusCardParseError::OuterFailure),
    }
}

fn map_probe_error(error: CampusCardAdapterError) -> CampusCardAdapterError {
    match error {
        // A probe without an explicit login marker is an invalid proof, not
        // evidence that the session expired. This distinction prevents a
        // transient card-service failure or an HTML maintenance page from
        // triggering an auth reset.
        CampusCardAdapterError::Parse(_) | CampusCardAdapterError::UnexpectedResponse => {
            CampusCardAdapterError::InvalidSessionResponse
        }
        other => other,
    }
}

fn contains_session_marker(value: &str) -> bool {
    let lower = value.to_lowercase();
    [
        "login required",
        "not logged in",
        "please login",
        "please log in",
        "authentication required",
        "not authenticated",
        "session expired",
        "login timeout",
        "session timeout",
        "请先登录",
        "请先登陆",
        "用户未登录",
        "未登录",
        "登录超时",
        "登陆超时",
        "会话过期",
        "会话已过期",
        "会话已失效",
        "登录失效",
        "登陆失效",
        "重新登录",
        "重新登陆",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn object_has_session_failure_marker(object: &serde_json::Map<String, Value>) -> bool {
    ["message", "msg", "error", "status", "data"]
        .iter()
        .filter_map(|key| object.get(*key))
        .filter_map(Value::as_str)
        .any(contains_session_marker)
}

fn decrypt_card_failure(data: &str) -> Result<String, CampusCardAdapterError> {
    let bytes = data.as_bytes();
    if bytes.len() <= 16
        || !data.is_char_boundary(16)
        || !bytes[..16].iter().all(|byte| byte.is_ascii())
    {
        return Err(CampusCardAdapterError::InvalidEncryptedPayload);
    }
    let key: [u8; 16] = bytes[..16]
        .try_into()
        .map_err(|_| CampusCardAdapterError::InvalidEncryptedPayload)?;
    let ciphertext = decode_base64(&data[16..])?;
    let plaintext = aes128_ecb_pkcs7_decrypt(&key, &ciphertext)?;
    String::from_utf8(plaintext).map_err(|_| CampusCardAdapterError::InvalidEncryptedPayload)
}

fn decode_base64(value: &str) -> Result<Vec<u8>, CampusCardAdapterError> {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return Err(CampusCardAdapterError::InvalidEncryptedPayload);
    }
    let mut output = Vec::with_capacity(bytes.len() / 4 * 3);
    let chunk_count = bytes.len() / 4;
    for (chunk_index, chunk) in bytes.chunks_exact(4).enumerate() {
        let a = base64_value(chunk[0])?;
        let b = base64_value(chunk[1])?;
        let c = if chunk[2] == b'=' {
            0
        } else {
            base64_value(chunk[2])?
        };
        let d = if chunk[3] == b'=' {
            0
        } else {
            base64_value(chunk[3])?
        };
        if chunk[2] == b'=' && chunk[3] != b'=' {
            return Err(CampusCardAdapterError::InvalidEncryptedPayload);
        }
        if chunk[2] == b'=' && (b & 0x0f) != 0 {
            return Err(CampusCardAdapterError::InvalidEncryptedPayload);
        }
        if chunk[3] == b'=' && chunk[2] != b'=' && (c & 0x03) != 0 {
            return Err(CampusCardAdapterError::InvalidEncryptedPayload);
        }
        output.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            output.push((b << 4) | (c >> 2));
        }
        if chunk[3] != b'=' {
            output.push((c << 6) | d);
        }
        if (chunk[2] == b'=' || chunk[3] == b'=') && chunk_index + 1 != chunk_count {
            return Err(CampusCardAdapterError::InvalidEncryptedPayload);
        }
    }
    Ok(output)
}

fn base64_value(byte: u8) -> Result<u8, CampusCardAdapterError> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(CampusCardAdapterError::InvalidEncryptedPayload),
    }
}

fn aes128_ecb_pkcs7_decrypt(
    key: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, CampusCardAdapterError> {
    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err(CampusCardAdapterError::InvalidEncryptedPayload);
    }
    let round_keys = expand_key(key);
    let mut plaintext = Vec::with_capacity(ciphertext.len());
    for block in ciphertext.chunks_exact(16) {
        plaintext.extend_from_slice(&aes128_decrypt_block(&round_keys, block));
    }

    let padding = *plaintext
        .last()
        .ok_or(CampusCardAdapterError::InvalidEncryptedPayload)? as usize;
    if !(1..=16).contains(&padding)
        || plaintext.len() < padding
        || !plaintext[plaintext.len() - padding..]
            .iter()
            .all(|byte| usize::from(*byte) == padding)
    {
        return Err(CampusCardAdapterError::InvalidEncryptedPayload);
    }
    plaintext.truncate(plaintext.len() - padding);
    Ok(plaintext)
}

fn aes128_decrypt_block(round_keys: &[u8; 176], block: &[u8]) -> [u8; 16] {
    let mut state = [0_u8; 16];
    state.copy_from_slice(block);
    add_round_key(&mut state, &round_keys[160..176]);
    for round in (1..10).rev() {
        inv_shift_rows(&mut state);
        inv_sub_bytes(&mut state);
        add_round_key(&mut state, &round_keys[round * 16..(round + 1) * 16]);
        inv_mix_columns(&mut state);
    }
    inv_shift_rows(&mut state);
    inv_sub_bytes(&mut state);
    add_round_key(&mut state, &round_keys[..16]);
    state
}

fn expand_key(key: &[u8; 16]) -> [u8; 176] {
    let mut expanded = [0_u8; 176];
    expanded[..16].copy_from_slice(key);
    let mut generated = 16;
    let mut rcon = 1_u8;
    while generated < expanded.len() {
        let mut temp = [0_u8; 4];
        temp.copy_from_slice(&expanded[generated - 4..generated]);
        if generated % 16 == 0 {
            temp.rotate_left(1);
            for byte in &mut temp {
                *byte = sbox(*byte);
            }
            temp[0] ^= rcon;
            rcon = gf_mul(rcon, 2);
        }
        for byte in temp {
            expanded[generated] = expanded[generated - 16] ^ byte;
            generated += 1;
        }
    }
    expanded
}

fn add_round_key(state: &mut [u8; 16], key: &[u8]) {
    for (state_byte, key_byte) in state.iter_mut().zip(key.iter().copied()) {
        *state_byte ^= key_byte;
    }
}

fn inv_sub_bytes(state: &mut [u8; 16]) {
    for byte in state {
        *byte = inverse_sbox(*byte);
    }
}

fn inv_shift_rows(state: &mut [u8; 16]) {
    let original = *state;
    for row in 0..4 {
        for column in 0..4 {
            let source_column = (column + 4 - row) % 4;
            state[4 * column + row] = original[4 * source_column + row];
        }
    }
}

fn inv_mix_columns(state: &mut [u8; 16]) {
    for column in state.chunks_exact_mut(4) {
        let [a, b, c, d] = *column else {
            unreachable!()
        };
        column[0] = gf_mul(a, 14) ^ gf_mul(b, 11) ^ gf_mul(c, 13) ^ gf_mul(d, 9);
        column[1] = gf_mul(a, 9) ^ gf_mul(b, 14) ^ gf_mul(c, 11) ^ gf_mul(d, 13);
        column[2] = gf_mul(a, 13) ^ gf_mul(b, 9) ^ gf_mul(c, 14) ^ gf_mul(d, 11);
        column[3] = gf_mul(a, 11) ^ gf_mul(b, 13) ^ gf_mul(c, 9) ^ gf_mul(d, 14);
    }
}

fn sbox(value: u8) -> u8 {
    let inverse = gf_pow(value, 254);
    inverse
        ^ inverse.rotate_left(1)
        ^ inverse.rotate_left(2)
        ^ inverse.rotate_left(3)
        ^ inverse.rotate_left(4)
        ^ 0x63
}

fn inverse_sbox(value: u8) -> u8 {
    // Inverting the affine map first, then taking the multiplicative inverse,
    // avoids embedding a second 256-byte table in this small adapter.
    let affine_inverse = value.rotate_left(1) ^ value.rotate_left(3) ^ value.rotate_left(6) ^ 0x05;
    gf_pow(affine_inverse, 254)
}

fn gf_pow(mut value: u8, mut exponent: u16) -> u8 {
    let mut result = 1_u8;
    while exponent != 0 {
        if exponent & 1 != 0 {
            result = gf_mul(result, value);
        }
        value = gf_mul(value, value);
        exponent >>= 1;
    }
    result
}

fn gf_mul(mut left: u8, mut right: u8) -> u8 {
    let mut result = 0_u8;
    for _ in 0..8 {
        if right & 1 != 0 {
            result ^= left;
        }
        let high = left & 0x80;
        left <<= 1;
        if high != 0 {
            left ^= 0x1b;
        }
        right >>= 1;
    }
    result
}

#[cfg(test)]
mod campus_card_adapter_regression_tests {
    use super::*;

    #[test]
    fn decode_success_envelope_accepts_null_result_data_for_empty_transactions() {
        let body = r#"{"success":true,"resultData":null}"#;
        let envelope =
            decode_success_envelope(body, CampusCardReadOperation::ReadTransactions)
                .expect("empty transactions envelope");
        let report = parse_card_transactions_response(&envelope).expect("empty report");
        assert!(report.is_empty());

        let account_err = decode_success_envelope(body, CampusCardReadOperation::ReadAccount)
            .expect_err("account read still requires resultData");
        assert!(matches!(
            account_err,
            CampusCardAdapterError::Parse(CampusCardParseError::MissingResultData)
        ));
    }
}
