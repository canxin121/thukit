//! Stable, redacted errors exposed by the public SDK.

use std::{fmt, time::Duration};

use uuid::Uuid;

use crate::auth::AuthDomain;

/// A service boundary understood by the public SDK.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Service {
    /// An operation in one account-authentication domain.
    Auth(AuthDomain),
    /// Network-learning courses, assignments, and related content.
    Learn,
    /// Independent Rain Classroom / Hetang Yuketang service.
    Yuketang,
    /// Registration-office schedules, grades, and examinations.
    Registrar,
    /// Account-bound daily summary of independent academic sections.
    Overview,
    /// School-wide calendar data.
    Calendar,
    /// INFO news and subscriptions.
    News,
    /// The online service hall and its workflow tasks.
    ServiceHall,
    /// Read-only data owned by the independent network self-service account.
    SelfService,
    /// Library locations, hours, seats, and sockets.
    Library,
    /// Classroom availability.
    Classrooms,
    /// Campus-card account and transaction reads.
    CampusCard,
    /// Dormitory electricity data.
    Electricity,
    /// Dormitory building data other than electricity.
    Dorm,
    /// Degree-program completion and full program plans.
    Program,
    /// Physical-education test results.
    PhysicalExam,
    /// Course teaching-evaluation questionnaires.
    Assessment,
    /// Issued invoice records and their documents.
    Invoice,
    /// Bank payroll disbursement records.
    BankPayment,
    /// Graduate-student income records.
    GraduateIncome,
    /// One course result looked up by course number.
    ///
    /// This is its own boundary rather than a service-hall read: its input is a
    /// course number the caller types, so an invalid one must be reportable as
    /// invalid input without borrowing the service hall's reference-expiry
    /// wording.
    CourseScore,
    /// Independent CAB study-room booking service.
    LibraryRoom,
    /// Course-reserve textbook catalogue search.
    Reserves,
    /// Sports-venue resources and reservations.
    Sports,
    /// Local campus-network observation and connection operations.
    Network,
    /// Local SDK storage or client lifecycle.
    Local,
}

impl Service {
    /// Returns the stable, lowercase identifier for this service boundary.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auth(AuthDomain::Identity) => "identity",
            Self::Auth(AuthDomain::SelfService) => "self_service_auth",
            Self::Learn => "learn",
            Self::Yuketang => "yuketang",
            Self::Registrar => "registrar",
            Self::Overview => "overview",
            Self::Calendar => "calendar",
            Self::News => "news",
            Self::ServiceHall => "service_hall",
            Self::SelfService => "self_service",
            Self::Library => "library",
            Self::Classrooms => "classrooms",
            Self::CampusCard => "campus_card",
            Self::Electricity => "electricity",
            Self::Dorm => "dorm",
            Self::Program => "program",
            Self::PhysicalExam => "physical_exam",
            Self::Assessment => "assessment",
            Self::Invoice => "invoice",
            Self::BankPayment => "bank_payment",
            Self::GraduateIncome => "graduate_income",
            Self::CourseScore => "course_score",
            Self::LibraryRoom => "library_room",
            Self::Reserves => "reserves",
            Self::Sports => "sports",
            Self::Network => "network",
            Self::Local => "local",
        }
    }
}

impl fmt::Display for Service {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A stable, credential-free error identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorCode {
    /// No usable session has been established for the requested account.
    SessionRequired,
    /// The relevant session expired according to explicit service evidence.
    SessionExpired,
    /// The service requires a user interaction before it can continue.
    InteractionRequired,
    /// The service explicitly rejected credentials or a submitted challenge.
    AuthenticationRejected,
    /// Trusted-device registration failed because the account has reached its trusted device limit.
    TrustedDeviceLimitReached,
    /// Trusted-device registration failed for a non-limit reason and login was blocked to avoid a 2FA loop.
    TrustedDeviceRegistrationFailed,
    /// The response belongs to a different account or selection context.
    ContextMismatch,
    /// Another one-shot authentication or mutation interaction is in progress.
    InteractionInProgress,
    /// The request could not reach its service.
    NetworkUnavailable,
    /// The service rejected or throttled requests.
    RateLimited,
    /// The service is temporarily unavailable.
    ServiceUnavailable,
    /// A caller-provided value is invalid for this operation.
    InvalidInput,
    /// The response did not match the expected verified structure.
    InvalidResponse,
    /// The response tried to leave the mapped service route, so the read was
    /// refused before any further request. This is a deliberate allowlist
    /// refusal, not a parse failure: the response may have been perfectly
    /// well-formed, and reporting "unconfirmed format" would hide that the
    /// request was stopped on purpose.
    RedirectRefused,
    /// A one-shot operation may have been consumed but its result is unknown.
    OutcomeUnconfirmed,
    /// A read returned values without proving complete coverage.
    IncompleteResult,
    /// The requested cache-only read has no eligible cached value.
    CacheMiss,
    /// The service is reachable and answered, but this capability is closed
    /// for the current account or period.
    ///
    /// This is the service's own explicit statement — a questionnaire window
    /// that has not opened, for example — so it is deliberately distinct from
    /// [`Self::ServiceUnavailable`], which means the service failed, and from
    /// [`Self::CacheMiss`], which means only that no local copy exists. A
    /// caller can therefore tell "there is nothing to do yet" from "the read
    /// did not work" without inspecting any message text.
    NotAvailable,
    /// The requested operation is unsupported by this service or host.
    Unsupported,
    /// The requested capability is restricted to a different student audience
    /// (for example, an undergraduate-only or graduate-only API).
    AudienceNotSupported,
    /// The local storage boundary is unavailable or could not be verified.
    StorageUnavailable,
    /// The operation was explicitly cancelled.
    Cancelled,
    /// A failure could not be assigned a narrower stable category.
    Internal,
}

impl ErrorCode {
    /// Returns the stable, lowercase identifier suitable for telemetry keys.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SessionRequired => "session_required",
            Self::SessionExpired => "session_expired",
            Self::InteractionRequired => "interaction_required",
            Self::AuthenticationRejected => "authentication_rejected",
            Self::TrustedDeviceLimitReached => "trusted_device_limit_reached",
            Self::TrustedDeviceRegistrationFailed => "trusted_device_registration_failed",
            Self::ContextMismatch => "context_mismatch",
            Self::InteractionInProgress => "interaction_in_progress",
            Self::NetworkUnavailable => "network_unavailable",
            Self::RateLimited => "rate_limited",
            Self::ServiceUnavailable => "service_unavailable",
            Self::InvalidInput => "invalid_input",
            Self::InvalidResponse => "invalid_response",
            Self::RedirectRefused => "redirect_refused",
            Self::OutcomeUnconfirmed => "outcome_unconfirmed",
            Self::IncompleteResult => "incomplete_result",
            Self::CacheMiss => "cache_miss",
            Self::NotAvailable => "not_available",
            Self::Unsupported => "unsupported",
            Self::AudienceNotSupported => "audience_not_supported",
            Self::StorageUnavailable => "storage_unavailable",
            Self::Cancelled => "cancelled",
            Self::Internal => "internal",
        }
    }
}

/// A structured error containing no raw request, response, or credential.
///
/// `Display` and `Debug` expose only a service, stable code, retry delay, and
/// random diagnostic identifier. The internal protocol error is not retained
/// as a source because it may contain private URLs or response content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    service: Service,
    code: ErrorCode,
    retry_after: Option<Duration>,
    diagnostic_id: Uuid,
}

impl Error {
    pub(crate) fn new(service: Service, code: ErrorCode) -> Self {
        Self {
            service,
            code,
            retry_after: None,
            diagnostic_id: Uuid::new_v4(),
        }
    }

    /// Returns the affected public service boundary.
    pub fn service(&self) -> Service {
        self.service
    }

    /// Returns the stable error code.
    pub fn code(&self) -> ErrorCode {
        self.code
    }

    /// Returns a server-provided or locally enforced wait duration, if known.
    /// This is advice to the caller; it never authorizes replaying a one-shot
    /// authentication or network operation.
    pub fn retry_after(&self) -> Option<Duration> {
        self.retry_after
    }

    /// Returns a random identifier that can correlate a redacted diagnostic.
    pub fn diagnostic_id(&self) -> Uuid {
        self.diagnostic_id
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}",
            self.service.as_str(),
            self.code.as_str()
        )
    }
}

impl std::error::Error for Error {}

/// Structured classification result derived from a string error message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedError {
    pub code: ErrorCode,
    pub retryable: bool,
    pub message: String,
}

/// Parses an `"audience_not_supported:..."` error string into a non-retryable
/// [`ClassifiedError`] while preserving its user-facing Chinese explanation.
pub fn parse_audience_not_supported_error(raw: &str) -> Option<ClassifiedError> {
    let idx = raw.find("audience_not_supported:")?;
    let payload = &raw[idx..];
    let friendly = payload
        .splitn(5, ':')
        .nth(4)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("当前账号身份不支持访问该接口");
    Some(ClassifiedError {
        code: ErrorCode::AudienceNotSupported,
        retryable: false,
        message: friendly.to_owned(),
    })
}

/// Classifies a string error into a stable [`ErrorCode`], retryability flag,
/// and user-facing message.
///
/// Audience-mismatch errors containing `"audience_not_supported:"` are matched
/// with highest priority and mapped to [`ErrorCode::AudienceNotSupported`]
/// (`retryable: false`).
pub fn classify_error_message(raw: &str) -> ClassifiedError {
    if let Some(classified) = parse_audience_not_supported_error(raw) {
        return classified;
    }

    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let (code, retryable) = if lower.contains("session_expired") || lower.contains("login_expired")
    {
        (ErrorCode::SessionExpired, false)
    } else if lower.contains("session_required") || lower.contains("login_required") {
        (ErrorCode::SessionRequired, false)
    } else if lower.contains("rate_limited") || lower.contains("too many requests") {
        (ErrorCode::RateLimited, true)
    } else if lower.contains("network_unavailable")
        || lower.contains("timed out")
        || lower.contains("timeout")
    {
        (ErrorCode::NetworkUnavailable, true)
    } else if lower.contains("service_unavailable") {
        (ErrorCode::ServiceUnavailable, true)
    } else if lower.contains("not_available") {
        (ErrorCode::NotAvailable, false)
    } else if lower.contains("unsupported") {
        (ErrorCode::Unsupported, false)
    } else if lower.contains("invalid_input") {
        (ErrorCode::InvalidInput, false)
    } else {
        (ErrorCode::Internal, false)
    };

    ClassifiedError {
        code,
        retryable,
        message: trimmed.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audience_not_supported_code_and_classification() {
        assert_eq!(ErrorCode::AudienceNotSupported.as_str(), "audience_not_supported");

        let raw = "audience_not_supported:physical_exam_result:undergraduate_only:graduate:当前账号为研究生，不支持访问仅限本科生的接口";
        let classified = classify_error_message(raw);
        assert_eq!(classified.code, ErrorCode::AudienceNotSupported);
        assert!(!classified.retryable);
        assert_eq!(
            classified.message,
            "当前账号为研究生，不支持访问仅限本科生的接口"
        );

        let wrapped = format!("adapter error: {raw}");
        let classified_wrapped = classify_error_message(&wrapped);
        assert_eq!(classified_wrapped.code, ErrorCode::AudienceNotSupported);
        assert!(!classified_wrapped.retryable);
        assert_eq!(
            classified_wrapped.message,
            "当前账号为研究生，不支持访问仅限本科生的接口"
        );

        let fallback = classify_error_message("audience_not_supported:foo:undergraduate_only:graduate");
        assert_eq!(fallback.code, ErrorCode::AudienceNotSupported);
        assert!(!fallback.retryable);
        assert_eq!(fallback.message, "当前账号身份不支持访问该接口");
    }

    #[test]
    fn yuketang_service_is_isolated_from_learn() {
        assert_eq!(Service::Yuketang.as_str(), "yuketang");
        assert_eq!(Service::Yuketang.to_string(), "yuketang");
        assert_ne!(Service::Yuketang, Service::Learn);
    }
}
