//! Session orchestration for the verified part of unified identity login.
//!
//! This module owns the verified primary login boundary.  It fetches the
//! deployment-provided SM2 public key, converts plaintext credentials into the
//! service's wire value, and only promotes a response to an authenticated
//! identity session when the classifier sees an allowlisted service handoff
//! or a ticketless handoff that was actually fetched with the shared Cookie
//! session. A plain success page or HTTP 200 is never enough.

use std::{collections::HashSet, fmt, sync::Mutex};

use reqwest::{StatusCode, Url};
use thiserror::Error;

use crate::{
    identity::SecondAuthMethod,
    identity::{FormEncoding, InvalidationStatus},
    identity_client::{
        IdentityClientError, LoginFailureReason, LoginFormInput, LoginPageEvidence,
        LoginResponseClassification, PasswordInput, TrustedDeviceInput,
    },
    identity_crypto::{Sm2PasswordError, encrypt_password},
    identity_execution::{IdentityExecutionClient, IdentityExecutionError, IdentityHttpResponse},
    protocol::{SecondFactorChallenge, SecondFactorMethod, ServiceId, ServiceTicket, UserIdentity},
    session::{BoundServiceTicket, SessionCoordinator, SessionError, SessionSnapshot},
};

const MAX_TICKET_REDIRECT_HOPS: usize = 10;

/// Errors returned while establishing the identity session.
#[derive(Debug, Error)]
pub enum IdentitySessionError {
    #[error(transparent)]
    Execution(#[from] IdentityExecutionError),

    #[error(transparent)]
    Session(#[from] SessionError),

    #[error("identity login returned HTTP {status}")]
    HttpStatus { status: StatusCode },

    #[error("identity login response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("identity login failed: {reason:?}")]
    LoginFailed { reason: LoginFailureReason },

    #[error("identity login requires second factor ({marker})")]
    RequiresSecondFactor { marker: String },

    #[error("identity login page did not contain an SM2 public key")]
    MissingSm2PublicKey,

    #[error(transparent)]
    Crypto(#[from] Sm2PasswordError),

    #[error("identity login returned the login page instead of an authenticated page")]
    LoginPageReturned,

    #[error("identity login response did not contain an anchor ticket")]
    MissingAnchorTicket,

    #[error("identity login response contained a marked invalidation signal")]
    InvalidationMarked,

    #[error("identity login response contained an unusable anchor ticket")]
    InvalidAnchorTicket,

    #[error("identity second-factor action is not configured: {action}")]
    MissingSecondFactorAction { action: &'static str },

    #[error("identity second-factor response was not valid JSON")]
    InvalidSecondFactorResponse,

    #[error("identity second-factor response came from an unexpected route")]
    SecondFactorUnexpectedRoute,

    #[error("identity second-factor request failed")]
    SecondFactorFailed,

    #[error("identity verification code was rejected")]
    VerificationCodeRejected,

    #[error("identity second-factor verification request failed")]
    SecondFactorVerificationRequest {
        #[source]
        source: IdentityExecutionError,
    },

    #[error("identity second-factor redirect request failed")]
    SecondFactorRedirectRequest {
        #[source]
        source: IdentityExecutionError,
    },

    #[error("identity second-factor response did not contain an available method")]
    NoAvailableSecondFactor,

    #[error("identity second-factor flow is not waiting for a code")]
    SecondFactorNotPending,

    #[error("identity second-factor method is not available for this challenge: {method}")]
    SecondFactorMethodUnavailable { method: String },

    #[error("identity verification code must not be empty")]
    EmptyVerificationCode,

    #[error("identity second-factor response did not contain a verified flow")]
    SecondFactorNotVerified,

    #[error("identity second-factor response did not contain a redirect URL")]
    MissingSecondFactorRedirect,

    #[error("identity login redirect chain exceeded the safe limit")]
    RedirectChainTooLong,

    #[error("identity trusted-device saveFinger is not configured")]
    UnsupportedTrustedDevice,

    #[error("identity trusted-device input is invalid: {field}")]
    InvalidTrustedDeviceInput { field: &'static str },
}

/// The result of an identity handoff proven by a ticket or a fetched
/// allowlisted Cookie-backed handoff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentitySessionResult {
    pub snapshot: SessionSnapshot,
    /// Some current identity deployments complete SSO through a cookie-backed
    /// service handoff. In that shape the success page contains an
    /// allowlisted, ticketless roaming link and the one-time credential is
    /// consumed by the service itself. Keep the ticket optional instead of
    /// manufacturing a value from a URL or a success message.
    pub identity_ticket: Option<BoundServiceTicket>,
    pub trusted_device: Option<TrustedDeviceResult>,
}

struct FollowedHandoff {
    page: LoginPageEvidence,
    /// The response that produced `page`. Keeping the parsed evidence and its
    /// response together preserves a cross-origin Location or static target
    /// discovered after an identity/OAuth/WebVPN continuation.
    response: IdentityHttpResponse,
    /// True only after an allowlisted handoff link was observed and, when it
    /// was ticketless, fetched through the cookie-aware transport.
    handoff_proven: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustedDeviceStatus {
    Saved,
    LimitReached,
    Rejected,
    InvalidResponse,
    RequestFailed,
}

/// The saveFinger result never exposes the returned finger3 value in Debug.
/// The value remains owned by Rust for the lifetime of this result.
#[derive(Clone, PartialEq, Eq)]
pub struct TrustedDeviceResult {
    pub status: TrustedDeviceStatus,
    fingerprint3: Option<String>,
}

impl fmt::Debug for TrustedDeviceResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TrustedDeviceResult")
            .field("status", &self.status)
            .field(
                "fingerprint3",
                &self.fingerprint3.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}

impl TrustedDeviceResult {
    pub fn is_saved(&self) -> bool {
        self.status == TrustedDeviceStatus::Saved
    }

    pub fn fingerprint3(&self) -> Option<&str> {
        self.fingerprint3.as_deref()
    }
}

/// The result of the primary identity step.  A second-factor challenge keeps
/// the Cookie-aware orchestrator alive so the caller can continue the same
/// authentication flow without exposing cookies or HTML to the UI layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentitySessionOutcome {
    Authenticated(IdentitySessionResult),
    RequiresSecondFactor(IdentitySecondFactorChallenge),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentitySecondFactorChallenge {
    pub snapshot: SessionSnapshot,
    pub challenge: SecondFactorChallenge,
}

/// The verified response returned by the identity service's second-factor
/// redirect. Target services must consume this response directly instead of
/// submitting their credential form a second time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompletedServiceSecondFactor {
    pub(crate) response: IdentityHttpResponse,
    pub(crate) trusted_device: Option<TrustedDeviceResult>,
}

/// Executes the currently verified identity login flow and writes its state to
/// a caller-owned [`SessionCoordinator`].
pub struct IdentitySessionOrchestrator {
    identity: IdentityExecutionClient,
    pending_trusted_device: Mutex<Option<OwnedTrustedDeviceOptions>>,
    // Attempt receipt is claimed before saveFinger I/O. Multiple target
    // challenges share it; unknown outcomes cannot replay registration.
    trusted_device_attempt: Mutex<Option<TrustedDeviceResult>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OwnedTrustedDeviceOptions {
    fingerprint: String,
    device_name: String,
    single_login: Option<String>,
}

/// Values used when saveFinger should be attempted after second-factor
/// verification. All values are borrowed only for the initial call and then
/// held inside Rust while the same Cookie session completes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TrustedDeviceOptions<'a> {
    pub fingerprint: &'a str,
    pub device_name: &'a str,
    pub single_login: Option<&'a str>,
}

impl fmt::Debug for TrustedDeviceOptions<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TrustedDeviceOptions")
            .field("fingerprint", &"[redacted]")
            .field("device_name", &"[redacted]")
            .field("single_login", &self.single_login.map(|_| "[redacted]"))
            .finish()
    }
}

impl<'a> TrustedDeviceOptions<'a> {
    pub fn new(fingerprint: &'a str, device_name: &'a str) -> Self {
        Self {
            fingerprint,
            device_name,
            single_login: None,
        }
    }

    pub fn with_single_login(mut self, value: &'a str) -> Self {
        self.single_login = Some(value);
        self
    }
}

impl<'a> From<TrustedDeviceOptions<'a>> for OwnedTrustedDeviceOptions {
    fn from(options: TrustedDeviceOptions<'a>) -> Self {
        Self {
            fingerprint: options.fingerprint.to_owned(),
            device_name: options.device_name.to_owned(),
            single_login: options.single_login.map(str::to_owned),
        }
    }
}

impl OwnedTrustedDeviceOptions {
    fn as_input(&self) -> TrustedDeviceInput<'_> {
        let mut input = TrustedDeviceInput::new(&self.fingerprint, &self.device_name);
        if let Some(value) = self.single_login.as_deref() {
            input = input.with_single_login(value);
        }
        input
    }
}

impl IdentitySessionOrchestrator {
    pub fn new(identity: IdentityExecutionClient) -> Self {
        Self {
            identity,
            pending_trusted_device: Mutex::new(None),
            trusted_device_attempt: Mutex::new(None),
        }
    }

    pub fn identity(&self) -> &IdentityExecutionClient {
        &self.identity
    }

    /// Installs the application id discovered by WebVPN bootstrap while
    /// preserving the same Cookie jar for the subsequent identity request.
    pub fn set_app_id(&mut self, app_id: impl Into<String>) -> Result<(), IdentitySessionError> {
        self.identity.set_app_id(app_id)?;
        Ok(())
    }

    /// Retains the complete WebVPN-discovered identity login URL, including
    /// its opaque OAuth callback query, for the next login page request.
    pub fn set_login_page_url(&mut self, login_page_url: &Url) -> Result<(), IdentitySessionError> {
        self.identity.set_login_page_url(login_page_url)?;
        Ok(())
    }

    /// Retains the POST action discovered from the same dynamic identity
    /// login form as the page URL and SM2 key.
    pub fn set_login_submit_url(&mut self, submit_url: &Url) -> Result<(), IdentitySessionError> {
        self.identity.set_login_submit_url(submit_url)?;
        Ok(())
    }

    /// Binds the encoding declared by the current dynamic identity form.
    pub fn set_login_form_encoding(
        &mut self,
        encoding: FormEncoding,
    ) -> Result<(), IdentitySessionError> {
        self.identity.set_login_form_encoding(encoding)?;
        Ok(())
    }

    /// Returns the Cookie-aware transport used by identity login.  Cloning the
    /// transport preserves its shared cookie jar for the Learn handoff.
    pub fn transport(&self) -> &crate::transport::CampusHttpTransport {
        self.identity.transport()
    }

    /// Drops the identity cookie jar and any pending trusted-device values
    /// before a runtime starts a new account session.
    pub fn reset_transport(&mut self, user_agent: &str) -> Result<(), IdentitySessionError> {
        self.reset_pending_authentication();
        self.identity.reset_transport(user_agent)?;
        Ok(())
    }

    /// Same-account recovery discards one-shot form state but keeps the
    /// browser cookie jar. Downstream services must acquire fresh proof.
    pub(crate) fn reset_pending_authentication(&mut self) {
        self.clear_pending_trusted_device();
        self.clear_trusted_device_attempt();
    }

    /// Fetches the login page when a bootstrap key was not supplied, encodes
    /// plaintext credentials with its SM2 public key when needed, and
    /// authenticates the identity service only after a ticket or fetched
    /// allowlisted handoff is proven.
    ///
    /// The `user` value is application identity metadata.  The login form
    /// still receives its username from `input`; the state machine validates
    /// that the stored identity is non-empty.  The caller is responsible for
    /// keeping those two usernames consistent until a profile-specific
    /// identity endpoint can return authoritative user data.
    pub async fn establish(
        &self,
        coordinator: &mut SessionCoordinator,
        input: LoginFormInput<'_>,
        user: UserIdentity,
    ) -> Result<IdentitySessionOutcome, IdentitySessionError> {
        self.establish_with_trusted_device(coordinator, input, user, None)
            .await
    }

    /// Starts primary login and, when requested, keeps the trusted-device
    /// values inside Rust until the same Cookie session completes second
    /// factor. The saveFinger call is made only after a verified second-factor
    /// response and before the redirect page is fetched.
    pub async fn establish_with_trusted_device<'a>(
        &self,
        coordinator: &mut SessionCoordinator,
        input: LoginFormInput<'a>,
        user: UserIdentity,
        trusted_device: Option<TrustedDeviceOptions<'a>>,
    ) -> Result<IdentitySessionOutcome, IdentitySessionError> {
        self.establish_with_optional_public_key(coordinator, input, user, trusted_device, None)
            .await
    }

    /// Starts primary login using the SM2 public key already obtained by the
    /// WebVPN bootstrap. The bootstrap GET is deliberately not repeated: the
    /// signed dynamic login URL can be one-time or Cookie-sensitive on the
    /// deployed identity service.
    pub async fn establish_with_trusted_device_and_public_key<'a>(
        &self,
        coordinator: &mut SessionCoordinator,
        input: LoginFormInput<'a>,
        user: UserIdentity,
        trusted_device: Option<TrustedDeviceOptions<'a>>,
        public_key: &'a str,
    ) -> Result<IdentitySessionOutcome, IdentitySessionError> {
        self.establish_with_optional_public_key(
            coordinator,
            input,
            user,
            trusted_device,
            Some(public_key),
        )
        .await
    }

    async fn establish_with_optional_public_key<'a>(
        &self,
        coordinator: &mut SessionCoordinator,
        input: LoginFormInput<'a>,
        user: UserIdentity,
        trusted_device: Option<TrustedDeviceOptions<'a>>,
        public_key: Option<&'a str>,
    ) -> Result<IdentitySessionOutcome, IdentitySessionError> {
        self.clear_pending_trusted_device();
        coordinator.begin_authentication(ServiceId::Identity)?;
        self.clear_trusted_device_attempt();
        self.replace_pending_trusted_device(trusted_device.map(Into::into));

        let result = self
            .establish_inner(coordinator, input, user, public_key)
            .await;
        match result {
            Ok(result) => {
                if matches!(&result, IdentitySessionOutcome::Authenticated(_)) {
                    self.clear_pending_trusted_device();
                }
                Ok(result)
            }
            Err(error) => {
                if coordinator
                    .registry()
                    .snapshot_for(ServiceId::Identity)
                    .state
                    == crate::protocol::ServiceSessionState::Authenticating
                {
                    let _ = coordinator.cancel_authentication(ServiceId::Identity);
                }
                if coordinator
                    .registry()
                    .snapshot_for(ServiceId::Identity)
                    .state
                    != crate::protocol::ServiceSessionState::RequiresSecondFactor
                {
                    self.clear_pending_trusted_device();
                }
                Err(error)
            }
        }
    }

    async fn establish_inner(
        &self,
        coordinator: &mut SessionCoordinator,
        input: LoginFormInput<'_>,
        user: UserIdentity,
        public_key: Option<&str>,
    ) -> Result<IdentitySessionOutcome, IdentitySessionError> {
        let uses_trusted_device_login = self.identity.client().is_check_single_login_submission();
        let fetched_public_key = if public_key.is_none() && !uses_trusted_device_login {
            let login_page = self.identity.fetch_login_page().await?;
            if login_page.status != StatusCode::OK {
                return Err(IdentitySessionError::HttpStatus {
                    status: login_page.status,
                });
            }
            self.identity
                .classify_login_page(&login_page)
                .sm2_public_key
                .map(|key| key.value)
        } else {
            None
        };
        let wire_password;
        let submission_input = if uses_trusted_device_login {
            // `checkSingle` is the already trusted-device branch. Its
            // multipart contract contains only remember-me and fingerprint
            // fields; the credential value is deliberately ignored by the
            // dedicated request builder.
            input
        } else {
            match input.password {
                PasswordInput::Plaintext(password) => {
                    let public_key = public_key
                        .filter(|value| !value.trim().is_empty())
                        .or(fetched_public_key.as_deref())
                        .ok_or(IdentitySessionError::MissingSm2PublicKey)?;
                    wire_password = encrypt_password(password, public_key)?;
                    LoginFormInput {
                        username: input.username,
                        password: PasswordInput::precomputed_wire(&wire_password),
                        hidden_fields: input.hidden_fields,
                        device_name: input.device_name,
                        fingerprint: input.fingerprint,
                        generated_fingerprint: input.generated_fingerprint,
                        generated_fingerprint_v3: input.generated_fingerprint_v3,
                        captcha: input.captcha,
                        single_login: input.single_login,
                    }
                }
                PasswordInput::PrecomputedWire(_) => input,
            }
        };

        let response = self.identity.submit_login(submission_input).await?;
        let classification = self.identity.classify_response(&response);
        debug_identity_response("primary-submit", &response, &classification);

        let followed = match classification {
            LoginResponseClassification::HttpStatus { status } => {
                return Err(IdentitySessionError::HttpStatus { status });
            }
            LoginResponseClassification::UnexpectedOrigin => {
                return Err(IdentitySessionError::UnexpectedOrigin);
            }
            LoginResponseClassification::LoginFailed { evidence, .. } => {
                return Err(IdentitySessionError::LoginFailed {
                    reason: evidence.reason,
                });
            }
            LoginResponseClassification::RequiresSecondFactor { .. } => {
                let challenge = self.discover_service_second_factor().await?;
                let pending_trusted_device = self.pending_trusted_device();
                self.replace_pending_trusted_device(pending_trusted_device);
                let snapshot = coordinator.require_second_factor(
                    ServiceId::Identity,
                    challenge.clone(),
                    Some(user),
                )?;
                return Ok(IdentitySessionOutcome::RequiresSecondFactor(
                    IdentitySecondFactorChallenge {
                        snapshot,
                        challenge,
                    },
                ));
            }
            // Some deployments keep the POST endpoint as the final URL even
            // after a successful login.  A validated handoff ticket has
            // already been accepted by the classifier; only a response
            // without one is treated as a login page here.
            LoginResponseClassification::LoginPage(page) if !page.has_login_form => {
                if self.primary_trusted_device_ticketless_continuation_is_clean(&response, &page) {
                    FollowedHandoff {
                        page,
                        response: response.clone(),
                        handoff_proven: true,
                    }
                } else {
                    let primary_flow_proof = self.primary_success_flow_proof(&response, &page);
                    self.follow_ticket_redirect_if_needed_with_cookie_proof(
                        &response,
                        page,
                        false,
                        primary_flow_proof,
                    )
                    .await?
                }
            }
            LoginResponseClassification::LoginPage(_) => {
                return Err(IdentitySessionError::LoginPageReturned);
            }
            LoginResponseClassification::AuthenticatedHandoff(page)
            | LoginResponseClassification::OtherPage(page) => {
                if self.primary_success_proves_identity(&response, &page)
                    || self
                        .primary_trusted_device_ticketless_continuation_is_clean(&response, &page)
                    || self.cookie_handoff_proves_identity(&response, &page)
                    || self.ticketless_handoff_route_is_clean(&response, &page)
                {
                    FollowedHandoff {
                        page,
                        response: response.clone(),
                        handoff_proven: true,
                    }
                } else {
                    let primary_flow_proof = self.primary_success_flow_proof(&response, &page);
                    self.follow_ticket_redirect_if_needed_with_cookie_proof(
                        &response,
                        page,
                        false,
                        primary_flow_proof,
                    )
                    .await?
                }
            }
            LoginResponseClassification::RedirectCallback(page) => {
                if self.identity_callback_proves_cookie_handoff(&response, &page) {
                    FollowedHandoff {
                        page,
                        response: response.clone(),
                        handoff_proven: true,
                    }
                } else {
                    // The identity service can leave the original login form
                    // in the callback template even after the POST has
                    // succeeded.  This branch is reached only after the
                    // classifier found the explicit, allowlisted callback;
                    // allow the fetched callback to prove the handoff while
                    // still rejecting failure and invalidation evidence.
                    let primary_flow_proof = self.primary_success_flow_proof(&response, &page);
                    self.follow_ticket_redirect_if_needed_with_cookie_proof(
                        &response,
                        page,
                        true,
                        primary_flow_proof,
                    )
                    .await?
                }
            }
            LoginResponseClassification::CookieBackedHandoff(page) => {
                if !self.cookie_handoff_proves_identity(&response, &page) {
                    return Err(IdentitySessionError::LoginPageReturned);
                }
                FollowedHandoff {
                    page,
                    response: response.clone(),
                    handoff_proven: true,
                }
            }
        };

        debug_identity_handoff(
            "primary-handoff",
            &followed.page,
            followed.handoff_proven,
            false,
        );
        let ticket = ticket_from_success_page(&followed.page, followed.handoff_proven)?;
        let bound_ticket = ticket.map(|ticket| {
            coordinator
                .registry()
                .bind_ticket(ServiceId::Identity, ticket)
        });
        let result_ticket = bound_ticket.clone();
        let snapshot =
            coordinator.mark_authenticated(ServiceId::Identity, user, bound_ticket, None, None)?;

        Ok(IdentitySessionOutcome::Authenticated(
            IdentitySessionResult {
                snapshot,
                identity_ticket: result_ticket,
                trusted_device: None,
            },
        ))
    }

    async fn follow_ticket_redirect_if_needed(
        &self,
        response: &IdentityHttpResponse,
        page: LoginPageEvidence,
        allow_ticketless_handoff: bool,
    ) -> Result<FollowedHandoff, IdentitySessionError> {
        self.follow_ticket_redirect_if_needed_with_cookie_proof(
            response,
            page,
            allow_ticketless_handoff,
            false,
        )
        .await
    }

    async fn follow_ticket_redirect_if_needed_with_cookie_proof(
        &self,
        response: &IdentityHttpResponse,
        mut page: LoginPageEvidence,
        allow_ticketless_handoff: bool,
        verified_flow_proof: bool,
    ) -> Result<FollowedHandoff, IdentitySessionError> {
        let mut followed_response = response.clone();
        let mut followed_urls = HashSet::new();
        for _ in 0..MAX_TICKET_REDIRECT_HOPS {
            let Some(anchor) = page.anchor_ticket.as_ref() else {
                return Ok(FollowedHandoff {
                    page,
                    response: followed_response,
                    handoff_proven: false,
                });
            };
            if !followed_urls.insert(anchor.href.clone()) {
                // Some deployments render redirect2Jsp as a same-URL callback
                // after the Cookie session has already been established. Do
                // not request that callback forever. The earlier GET counts
                // only when its classifier produced explicit downstream
                // proof; an observed loop by itself is not proof.
                return Ok(FollowedHandoff {
                    page,
                    response: followed_response,
                    handoff_proven: false,
                });
            }
            if anchor.ticket.is_some() {
                return Ok(FollowedHandoff {
                    page,
                    response: followed_response,
                    handoff_proven: true,
                });
            }
            if !self
                .identity
                .client()
                .is_safe_handoff_redirect(&anchor.href)
            {
                return Ok(FollowedHandoff {
                    page,
                    response: followed_response,
                    handoff_proven: false,
                });
            }

            let next_response = self.identity.fetch_handoff_redirect(&anchor.href).await?;
            let classification = self.identity.classify_response(&next_response);
            debug_identity_response("handoff-fetch", &next_response, &classification);
            page = match classification {
                LoginResponseClassification::AuthenticatedHandoff(page) => page,
                LoginResponseClassification::OtherPage(page) => {
                    // OAuth/WebVPN continuation pages are not service
                    // session proof. Some deployments nevertheless return a
                    // successful terminal page without a CSRF field. The
                    // URL is constrained by the explicit Cookie-handoff
                    // allowlist, and Learn/INFO/Registrar still prove their
                    // own sessions later.
                    if self.cookie_handoff_proves_identity_with_cookie_proof(
                        &next_response,
                        &page,
                        verified_flow_proof,
                    ) {
                        return Ok(FollowedHandoff {
                            page,
                            response: next_response,
                            handoff_proven: true,
                        });
                    }
                    if allow_ticketless_handoff
                        && self.ticketless_handoff_route_is_clean_with_cookie_proof(
                            &next_response,
                            &page,
                            verified_flow_proof,
                        )
                    {
                        return Ok(FollowedHandoff {
                            page,
                            response: next_response,
                            handoff_proven: true,
                        });
                    }
                    page
                }
                LoginResponseClassification::RedirectCallback(page) => {
                    // Recent public clients accept the login/check success
                    // page followed by a successful, ticketless
                    // redirect2Jsp response and continue with the same
                    // Cookie jar.  The callback itself is not a service
                    // ticket, so it is only proof of the identity handoff;
                    // Learn/INFO still have to prove their own sessions.
                    // Keep following when the callback exposed a distinct
                    // service anchor, otherwise a same-URL callback would
                    // loop and incorrectly become MissingAnchorTicket.
                    if self.identity_callback_proves_cookie_handoff_with_cookie_proof(
                        &next_response,
                        &page,
                        verified_flow_proof,
                    ) {
                        return Ok(FollowedHandoff {
                            page,
                            response: next_response,
                            handoff_proven: true,
                        });
                    }
                    if allow_ticketless_handoff
                        && self.ticketless_handoff_route_is_clean_with_cookie_proof(
                            &next_response,
                            &page,
                            verified_flow_proof,
                        )
                    {
                        return Ok(FollowedHandoff {
                            page,
                            response: next_response,
                            handoff_proven: true,
                        });
                    }
                    page
                }
                LoginResponseClassification::CookieBackedHandoff(page) => {
                    return Ok(FollowedHandoff {
                        page,
                        response: next_response,
                        handoff_proven: true,
                    });
                }
                LoginResponseClassification::HttpStatus { status } => {
                    return Err(IdentitySessionError::HttpStatus { status });
                }
                LoginResponseClassification::UnexpectedOrigin => {
                    return Err(IdentitySessionError::UnexpectedOrigin);
                }
                LoginResponseClassification::LoginFailed { evidence, .. } => {
                    return Err(IdentitySessionError::LoginFailed {
                        reason: evidence.reason,
                    });
                }
                LoginResponseClassification::RequiresSecondFactor { marker, .. } => {
                    return Err(IdentitySessionError::RequiresSecondFactor { marker });
                }
                LoginResponseClassification::LoginPage(page) if !page.has_login_form => page,
                LoginResponseClassification::LoginPage(_) => {
                    return Err(IdentitySessionError::LoginPageReturned);
                }
            };
            followed_response = next_response;
        }

        Err(IdentitySessionError::RedirectChainTooLong)
    }

    pub(crate) async fn discover_service_second_factor(
        &self,
    ) -> Result<SecondFactorChallenge, IdentitySessionError> {
        let action = self
            .identity
            .client()
            .config()
            .profile
            .second_auth
            .actions
            .find_approaches
            .as_ref()
            .ok_or(IdentitySessionError::MissingSecondFactorAction {
                action: "FIND_APPROACHES",
            })?;
        let response = self.identity.submit_second_auth(action, None, None).await?;
        self.ensure_second_factor_response_route(&response)?;
        let value = parse_second_auth_success(&response)?;
        let mut methods = Vec::new();
        let mut masked_phone = None;
        let object = value
            .get("object")
            .ok_or(IdentitySessionError::InvalidSecondFactorResponse)?;
        match object {
            serde_json::Value::Object(object) => {
                if bool_field(object, "hasWeChatBool") {
                    methods.push(SecondFactorMethod::Wechat);
                }
                if bool_field(object, "hasTotp") {
                    methods.push(SecondFactorMethod::Totp);
                }
                masked_phone = string_field(object, "phone");
                // Current public clients use `type=mobile` when the response
                // only advertises a phone number. `sms` is retained for
                // deployments that explicitly expose `hasSmsBool`; a phone
                // value alone is not evidence for that legacy wire value.
                if bool_field(object, "hasMobileBool") {
                    methods.push(SecondFactorMethod::Mobile);
                }
                if bool_field(object, "hasSmsBool") {
                    methods.push(SecondFactorMethod::Sms);
                }
                if masked_phone.is_some()
                    && !methods.contains(&SecondFactorMethod::Mobile)
                    && !methods.contains(&SecondFactorMethod::Sms)
                {
                    methods.push(SecondFactorMethod::Mobile);
                }
            }
            // Older public clients also observed an array of method objects.
            // Consume only recognized wire names from that array; an unknown
            // object is not permission to fall back to static profile values.
            serde_json::Value::Array(entries) => {
                for entry in entries {
                    let Some(entry) = entry.as_object() else {
                        continue;
                    };
                    if masked_phone.is_none() {
                        masked_phone = string_field(entry, "phone");
                    }
                    let method_name =
                        string_field(entry, "name").or_else(|| string_field(entry, "type"));
                    let Some(method_name) = method_name else {
                        continue;
                    };
                    let method = SecondAuthMethod::from_wire(&method_name);
                    let protocol_method = match method {
                        SecondAuthMethod::Wechat => Some(SecondFactorMethod::Wechat),
                        SecondAuthMethod::Mobile => Some(SecondFactorMethod::Mobile),
                        SecondAuthMethod::Sms => Some(SecondFactorMethod::Sms),
                        SecondAuthMethod::Totp => Some(SecondFactorMethod::Totp),
                        SecondAuthMethod::Other(_) => None,
                    };
                    if let Some(protocol_method) = protocol_method
                        && !methods.contains(&protocol_method)
                    {
                        methods.push(protocol_method);
                    }
                }
            }
            _ => return Err(IdentitySessionError::InvalidSecondFactorResponse),
        }
        methods.dedup();
        if methods.is_empty() {
            return Err(IdentitySessionError::NoAvailableSecondFactor);
        }

        Ok(SecondFactorChallenge {
            methods,
            masked_phone,
            expires_at: None,
        })
    }

    /// Requests that the identity service send a code through the selected
    /// method.  The session remains in `RequiresSecondFactor` until the
    /// redirect page supplies a verified anchor ticket.
    pub async fn send_second_factor_code(
        &self,
        coordinator: &SessionCoordinator,
        method: SecondAuthMethod,
    ) -> Result<SessionSnapshot, IdentitySessionError> {
        let snapshot = pending_second_factor_snapshot(coordinator)?;
        ensure_method_available(&snapshot, &method)?;
        let action = self
            .identity
            .client()
            .config()
            .profile
            .second_auth
            .actions
            .send_code
            .as_ref()
            .ok_or(IdentitySessionError::MissingSecondFactorAction {
                action: "SEND_CODE",
            })?;
        let wire_method = canonical_second_factor_method(&snapshot, &method)?;
        let response = self
            .identity
            .submit_second_auth(action, Some(&wire_method), None)
            .await?;
        self.ensure_second_factor_response_route(&response)?;
        let _ = parse_second_auth_success(&response)?;
        Ok(snapshot)
    }

    /// Verifies a code, follows the returned same-origin redirect, and only
    /// completes the session after a ticket or fetched allowlisted handoff is
    /// proven.
    pub async fn complete_second_factor(
        &self,
        coordinator: &mut SessionCoordinator,
        method: SecondAuthMethod,
        verification_code: &str,
    ) -> Result<IdentitySessionResult, IdentitySessionError> {
        let snapshot = pending_second_factor_snapshot(coordinator)?;
        ensure_method_available(&snapshot, &method)?;
        if verification_code.trim().is_empty() {
            return Err(IdentitySessionError::EmptyVerificationCode);
        }

        let action = if matches!(method, SecondAuthMethod::Totp) {
            self.identity
                .client()
                .config()
                .profile
                .second_auth
                .actions
                .verify_totp_code
                .as_ref()
                .ok_or(IdentitySessionError::MissingSecondFactorAction {
                    action: "VERITY_TOTP_CODE",
                })?
        } else {
            self.identity
                .client()
                .config()
                .profile
                .second_auth
                .actions
                .verify_code
                .as_ref()
                .ok_or(IdentitySessionError::MissingSecondFactorAction {
                    action: "VERITY_CODE",
                })?
        };
        // Consume the pending primary interaction before its one-time POST.
        // If this future is cancelled or any later stage is unconfirmed,
        // the same code/challenge cannot be offered for replay. Reconstruct
        // the pending state only for an explicit code rejection or the
        // synchronous final commit after all proof checks have succeeded.
        coordinator.cancel_authentication(ServiceId::Identity)?;
        let result = async {
            let response = self
                .identity
                .submit_second_auth(action, None, Some(verification_code))
                .await
                .map_err(
                    |source| IdentitySessionError::SecondFactorVerificationRequest { source },
                )?;
            self.ensure_second_factor_response_route(&response)?;
            let value = parse_second_auth_verification(&response)?;
            let object = value
                .get("object")
                .and_then(serde_json::Value::as_object)
                .ok_or(IdentitySessionError::SecondFactorNotVerified)?;
            let flow = string_field(object, "flow");
            if !is_verified_second_factor_flow(flow.as_deref()) {
                return Err(IdentitySessionError::SecondFactorNotVerified);
            }
            debug_second_factor_result(
                &flow,
                object.contains_key("redirectUrl"),
                response.has_cookie_update(),
            );
            // A successful VERITY_CODE/VERITY_TOTP_CODE JSON response is itself
            // identity proof. The final OAuth/WebVPN page may be a clean 200
            // without a second Set-Cookie, so carry the verified-flow proof
            // independently of whether that response rotated a Cookie.
            let mut verified_flow_proof = true;
            let trusted_device = if let Some(options) = self.pending_trusted_device() {
                let (result, save_cookie_update) = self.save_trusted_device(&options).await?;
                verified_flow_proof |= save_cookie_update;
                Some(result)
            } else {
                None
            };
            let redirect = string_field(object, "redirectUrl")
                .ok_or(IdentitySessionError::MissingSecondFactorRedirect)?;
            let redirect_response = self
                .identity
                .fetch_redirect(&redirect)
                .await
                .map_err(|source| IdentitySessionError::SecondFactorRedirectRequest { source })?;
            let classification = self.identity.classify_response(&redirect_response);
            debug_identity_response(
                "second-factor-redirect",
                &redirect_response,
                &classification,
            );
            let followed = self
                .completed_second_factor_page_with_cookie_proof(
                    &redirect_response,
                    classification,
                    verified_flow_proof,
                )
                .await?;
            debug_identity_handoff(
                "second-factor-handoff",
                &followed.page,
                followed.handoff_proven,
                verified_flow_proof,
            );
            let ticket = ticket_from_success_page(&followed.page, followed.handoff_proven)?;
            let bound_ticket = ticket.map(|ticket| {
                coordinator
                    .registry()
                    .bind_ticket(ServiceId::Identity, ticket)
            });
            let result_ticket = bound_ticket.clone();
            restore_primary_challenge(coordinator, &snapshot)?;
            let authenticated_snapshot = coordinator.complete_second_factor(
                ServiceId::Identity,
                None,
                bound_ticket,
                None,
                None,
            )?;
            self.clear_pending_trusted_device();
            Ok(IdentitySessionResult {
                snapshot: authenticated_snapshot,
                identity_ticket: result_ticket,
                trusted_device,
            })
        }
        .await;
        if matches!(&result, Err(IdentitySessionError::VerificationCodeRejected))
            && snapshot.second_factor.as_ref().is_some_and(|challenge| {
                challenge
                    .expires_at
                    .is_none_or(|expiry| expiry > chrono::Utc::now())
            })
        {
            restore_primary_challenge(coordinator, &snapshot)?;
        } else if result.is_err() {
            if coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .state
                == crate::protocol::ServiceSessionState::RequiresSecondFactor
            {
                let _ = coordinator.cancel_authentication(ServiceId::Identity);
            }
            self.clear_pending_trusted_device();
        }
        result
    }

    pub(crate) async fn send_service_second_factor_code(
        &self,
        challenge: &SecondFactorChallenge,
        method: SecondAuthMethod,
    ) -> Result<(), IdentitySessionError> {
        let wire_method = self.service_second_factor_wire_method(challenge, method)?;
        let action = self
            .identity
            .client()
            .config()
            .profile
            .second_auth
            .actions
            .send_code
            .as_ref()
            .ok_or(IdentitySessionError::MissingSecondFactorAction {
                action: "SEND_CODE",
            })?;
        let response = self
            .identity
            .submit_second_auth(action, Some(&wire_method), None)
            .await?;
        self.ensure_second_factor_response_route(&response)?;
        parse_second_auth_success(&response)?;
        Ok(())
    }

    pub(crate) async fn complete_service_second_factor(
        &self,
        challenge: &SecondFactorChallenge,
        method: SecondAuthMethod,
        verification_code: &str,
    ) -> Result<CompletedServiceSecondFactor, IdentitySessionError> {
        self.complete_service_second_factor_with_trusted_device(
            challenge,
            method,
            verification_code,
            None,
        )
        .await
    }

    pub(crate) async fn complete_service_second_factor_with_trusted_device(
        &self,
        challenge: &SecondFactorChallenge,
        method: SecondAuthMethod,
        verification_code: &str,
        trusted_device: Option<TrustedDeviceOptions<'_>>,
    ) -> Result<CompletedServiceSecondFactor, IdentitySessionError> {
        let method = self.service_second_factor_wire_method(challenge, method)?;
        if verification_code.trim().is_empty() {
            return Err(IdentitySessionError::EmptyVerificationCode);
        }
        let actions = &self.identity.client().config().profile.second_auth.actions;
        let action = if method == SecondAuthMethod::Totp {
            actions.verify_totp_code.as_ref().ok_or(
                IdentitySessionError::MissingSecondFactorAction {
                    action: "VERITY_TOTP_CODE",
                },
            )?
        } else {
            actions
                .verify_code
                .as_ref()
                .ok_or(IdentitySessionError::MissingSecondFactorAction {
                    action: "VERITY_CODE",
                })?
        };
        let response = self
            .identity
            .submit_second_auth(action, None, Some(verification_code))
            .await
            .map_err(|source| IdentitySessionError::SecondFactorVerificationRequest { source })?;
        self.ensure_second_factor_response_route(&response)?;
        let value = parse_second_auth_verification(&response)?;
        let object = value
            .get("object")
            .and_then(serde_json::Value::as_object)
            .ok_or(IdentitySessionError::SecondFactorNotVerified)?;
        let flow = string_field(object, "flow");
        if !is_verified_second_factor_flow(flow.as_deref()) {
            return Err(IdentitySessionError::SecondFactorNotVerified);
        }
        let redirect = string_field(object, "redirectUrl")
            .ok_or(IdentitySessionError::MissingSecondFactorRedirect)?;
        let trusted_device_result = if let Some(options) = trusted_device {
            // Explicit user consent applies to the first verified MFA in this
            // context, whether primary or service-specific. The shared receipt
            // prevents repeated registrations once a terminal status is reached.
            let (result, _) = self
                .save_trusted_device(&OwnedTrustedDeviceOptions::from(options))
                .await?;
            Some(result)
        } else {
            None
        };
        let redirect_response = self
            .identity
            .fetch_redirect(&redirect)
            .await
            .map_err(|source| IdentitySessionError::SecondFactorRedirectRequest { source })?;
        let classification = self.identity.classify_response(&redirect_response);
        let followed = self
            .completed_second_factor_page_with_cookie_proof(
                &redirect_response,
                classification,
                true,
            )
            .await?;
        // A target-service double-auth redirect may be ticketless because the
        // outer service login must still be retried. Missing ticket evidence
        // is therefore an intermediate outcome, not final service proof.
        if let Err(error @ IdentitySessionError::InvalidAnchorTicket) =
            ticket_from_success_page(&followed.page, followed.handoff_proven)
        {
            return Err(error);
        }
        Ok(CompletedServiceSecondFactor {
            response: followed.response,
            trusted_device: trusted_device_result,
        })
    }

    pub(crate) fn service_second_factor_wire_method(
        &self,
        challenge: &SecondFactorChallenge,
        method: SecondAuthMethod,
    ) -> Result<SecondAuthMethod, IdentitySessionError> {
        // Match the primary challenge's phone aliases, but serialize only the
        // method actually advertised by this service challenge. Expired
        // challenges must be rejected before constructing any request.
        if challenge
            .expires_at
            .is_some_and(|expiry| expiry <= chrono::Utc::now())
        {
            return Err(IdentitySessionError::SecondFactorNotPending);
        }
        let protocol_method = match method {
            SecondAuthMethod::Wechat => SecondFactorMethod::Wechat,
            SecondAuthMethod::Totp => SecondFactorMethod::Totp,
            SecondAuthMethod::Mobile => SecondFactorMethod::Mobile,
            SecondAuthMethod::Sms => SecondFactorMethod::Sms,
            SecondAuthMethod::Other(_) => {
                return Err(IdentitySessionError::SecondFactorMethodUnavailable {
                    method: String::from("unknown"),
                });
            }
        };
        let available = challenge.methods.contains(&protocol_method)
            || (method == SecondAuthMethod::Sms
                && challenge.methods.contains(&SecondFactorMethod::Mobile))
            || (method == SecondAuthMethod::Mobile
                && challenge.methods.contains(&SecondFactorMethod::Sms));
        if available {
            match method {
                SecondAuthMethod::Sms if !challenge.methods.contains(&SecondFactorMethod::Sms) => {
                    Ok(SecondAuthMethod::Mobile)
                }
                SecondAuthMethod::Mobile
                    if !challenge.methods.contains(&SecondFactorMethod::Mobile) =>
                {
                    Ok(SecondAuthMethod::Sms)
                }
                _ => Ok(method),
            }
        } else {
            Err(IdentitySessionError::SecondFactorMethodUnavailable {
                method: method.wire_value().to_owned(),
            })
        }
    }

    fn ensure_second_factor_response_route(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
    ) -> Result<(), IdentitySessionError> {
        if self
            .identity
            .client()
            .is_second_auth_response_url(&response.final_url)
        {
            Ok(())
        } else {
            Err(IdentitySessionError::SecondFactorUnexpectedRoute)
        }
    }

    async fn completed_second_factor_page(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        classification: LoginResponseClassification,
    ) -> Result<FollowedHandoff, IdentitySessionError> {
        self.completed_second_factor_page_with_cookie_proof(response, classification, false)
            .await
    }

    async fn completed_second_factor_page_with_cookie_proof(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        classification: LoginResponseClassification,
        verified_flow_proof: bool,
    ) -> Result<FollowedHandoff, IdentitySessionError> {
        match classification {
            LoginResponseClassification::AuthenticatedHandoff(page)
            | LoginResponseClassification::OtherPage(page) => {
                if self.cookie_handoff_proves_identity_with_cookie_proof(
                    response,
                    &page,
                    verified_flow_proof,
                ) || self.ticketless_handoff_route_is_clean_with_cookie_proof(
                    response,
                    &page,
                    verified_flow_proof,
                ) || self
                    .verified_second_factor_ticketless_continuation_is_clean_with_cookie_proof(
                        response,
                        &page,
                        verified_flow_proof,
                    )
                {
                    Ok(FollowedHandoff {
                        page,
                        response: response.clone(),
                        handoff_proven: true,
                    })
                } else {
                    self.follow_ticket_redirect_if_needed_with_cookie_proof(
                        response,
                        page,
                        true,
                        verified_flow_proof,
                    )
                    .await
                }
            }
            LoginResponseClassification::RedirectCallback(page) => {
                // The second-factor JSON is the identity proof for this
                // path.  A terminal redirect2Jsp page can therefore be
                // ticketless, but only when it is the exact identity
                // callback, the same verified flow is still in scope, and
                // the page contains no login/failure evidence.  Do not use
                // the broader primary-login callback proof here: it would
                // let an unverified HTTP 200 callback complete this state.
                if self.verified_ticketless_identity_callback_is_clean_with_cookie_proof(
                    response,
                    &page,
                    verified_flow_proof,
                ) {
                    Ok(FollowedHandoff {
                        page,
                        response: response.clone(),
                        handoff_proven: true,
                    })
                } else if page.has_login_form {
                    Err(IdentitySessionError::LoginPageReturned)
                } else {
                    self.follow_ticket_redirect_if_needed_with_cookie_proof(
                        response,
                        page,
                        true,
                        verified_flow_proof,
                    )
                    .await
                }
            }
            LoginResponseClassification::CookieBackedHandoff(page) => {
                if self.cookie_handoff_proves_identity_with_cookie_proof(
                    response,
                    &page,
                    verified_flow_proof,
                ) {
                    Ok(FollowedHandoff {
                        page,
                        response: response.clone(),
                        handoff_proven: true,
                    })
                } else {
                    Err(IdentitySessionError::LoginPageReturned)
                }
            }
            LoginResponseClassification::LoginPage(page) => {
                // The verification JSON is already an authenticated identity
                // proof.  A few deployments answer its profiled continuation
                // on the primary submit route with a clean 200 page that has
                // no ticket and no fixed success sentence.  Others retain
                // the original login form as stale template markup on that
                // same continuation.  Keep this exception scoped to the
                // profiled route or the known checkSingle continuation and
                // the verified second-factor path; downstream service
                // adapters still have to prove their own sessions.
                if self.verified_second_factor_ticketless_continuation_is_clean_with_cookie_proof(
                    response,
                    &page,
                    verified_flow_proof,
                ) {
                    Ok(FollowedHandoff {
                        page,
                        response: response.clone(),
                        handoff_proven: true,
                    })
                } else if page.has_login_form {
                    Err(IdentitySessionError::LoginPageReturned)
                } else {
                    self.follow_ticket_redirect_if_needed_with_cookie_proof(
                        response,
                        page,
                        true,
                        verified_flow_proof,
                    )
                    .await
                }
            }
            LoginResponseClassification::HttpStatus { status } => {
                Err(IdentitySessionError::HttpStatus { status })
            }
            LoginResponseClassification::UnexpectedOrigin => {
                Err(IdentitySessionError::UnexpectedOrigin)
            }
            LoginResponseClassification::LoginFailed { evidence, .. } => {
                Err(IdentitySessionError::LoginFailed {
                    reason: evidence.reason,
                })
            }
            LoginResponseClassification::RequiresSecondFactor { .. } => {
                Err(IdentitySessionError::SecondFactorNotVerified)
            }
        }
    }

    fn primary_success_proves_identity(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
    ) -> bool {
        response.status.is_success()
            && self
                .identity
                .client()
                .is_login_submission_response_url(&response.final_url)
            && self
                .identity
                .client()
                .has_identity_success_marker(response.body())
            && response.has_cookie_update()
            && !page.has_login_form
            && page.failure.is_none()
            && page.invalidation.status != InvalidationStatus::Marked
            && page.anchor_ticket.is_none()
    }

    /// The public clients treat a successful primary submit page plus its
    /// allowlisted continuation as one login flow. The continuation may
    /// finish without another Cookie update because the session Cookie was
    /// established by the bootstrap or the submit response. Keep this proof
    /// narrower than a generic HTTP 200: it must be the profiled submit route,
    /// carry the deployment success marker, and contain no login or failure
    /// evidence. The caller still has to fetch an allowlisted continuation;
    /// this proof cannot authenticate a page that has no handoff anchor.
    fn primary_success_flow_proof(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
    ) -> bool {
        response.status.is_success()
            && self
                .identity
                .client()
                .is_login_submission_response_url(&response.final_url)
            && self
                .identity
                .client()
                .has_identity_success_marker(response.body())
            && !page.has_login_form
            && page.failure.is_none()
            && page.invalidation.status != InvalidationStatus::Marked
    }

    /// The public trusted-device branch posts the already trusted fingerprint
    /// to `checkSingle`. Some deployments finish that POST by rotating the
    /// identity Cookie and returning a clean continuation page without the
    /// older `/b/` or `/f/` ticket anchor. The Cookie update is the proof for
    /// this narrowly scoped shape; the route and page checks keep an arbitrary
    /// HTTP 200 from becoming an authenticated session.
    fn primary_trusted_device_ticketless_continuation_is_clean(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
    ) -> bool {
        response.status.is_success()
            && self.identity.client().is_check_single_login_submission()
            && self
                .identity
                .client()
                .is_verified_identity_continuation_url(&response.final_url)
            && response.has_cookie_update()
            && !page.has_login_form
            && page.failure.is_none()
            && page.invalidation.status != InvalidationStatus::Marked
            && page.anchor_ticket.is_none()
    }

    /// A successful second-factor JSON response is a separate identity proof
    /// from the HTML page that follows it. A ticketless continuation therefore
    /// still needs an explicit identity-success marker or a response Cookie
    /// update; an arbitrary HTTP 200 cannot complete the session.
    fn verified_second_factor_ticketless_continuation_is_clean(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
    ) -> bool {
        self.verified_second_factor_ticketless_continuation_is_clean_with_cookie_proof(
            response, page, false,
        )
    }

    fn verified_second_factor_ticketless_continuation_is_clean_with_cookie_proof(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
        verified_flow_proof: bool,
    ) -> bool {
        response.status.is_success()
            && self
                .identity
                .client()
                .is_verified_identity_continuation_url(&response.final_url)
            && (self
                .identity
                .client()
                .has_identity_success_marker(response.body())
                || response.has_cookie_update()
                || verified_flow_proof)
            && page.failure.is_none()
            && page.invalidation.status != InvalidationStatus::Marked
            && !page.has_login_form
            && page.anchor_ticket.is_none()
    }

    /// The current identity service can finish a verified second-factor
    /// exchange at `redirect2Jsp` with a clean HTTP 200 page containing only
    /// an empty link/script target. That page intentionally has no service
    /// ticket. Accept it only as an identity handoff, never as a service
    /// ticket, and only while the verified JSON proof from this exact flow is
    /// available. An actual callback continuation remains in `anchor_ticket`
    /// and is followed by the normal handoff loop.
    fn verified_ticketless_identity_callback_is_clean_with_cookie_proof(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
        verified_flow_proof: bool,
    ) -> bool {
        response.status.is_success()
            && verified_flow_proof
            && self
                .identity
                .client()
                .is_identity_callback_url(&response.final_url)
            && (self
                .identity
                .client()
                .has_identity_success_marker(response.body())
                || verified_flow_proof)
            && !page.has_login_form
            && page.failure.is_none()
            && page.invalidation.status != InvalidationStatus::Marked
            && page.anchor_ticket.is_none()
    }

    fn identity_callback_proves_cookie_handoff(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
    ) -> bool {
        self.identity_callback_proves_cookie_handoff_with_cookie_proof(response, page, false)
    }

    fn identity_callback_proves_cookie_handoff_with_cookie_proof(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
        verified_flow_proof: bool,
    ) -> bool {
        response.status.is_success()
            && self
                .identity
                .client()
                .is_identity_callback_url(&response.final_url)
            && !page.has_login_form
            && page.failure.is_none()
            && page.invalidation.status != InvalidationStatus::Marked
            && (self
                .identity
                .client()
                .has_identity_success_marker(response.body())
                || response.has_cookie_update()
                || verified_flow_proof)
            && page.anchor_ticket.is_none()
    }

    fn cookie_handoff_proves_identity(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
    ) -> bool {
        self.cookie_handoff_proves_identity_with_cookie_proof(response, page, false)
    }

    /// A successful second-factor response proves the identity flow, while the
    /// final OAuth/WebVPN terminal page can be a clean 200 without a second
    /// Set-Cookie or a service CSRF field. Accept that terminal page only when
    /// its exact route is already in the Cookie-handoff allowlist and the
    /// proof came from this same verified flow. The proof is deliberately not
    /// accepted for ticketless service routes, which still need their own
    /// CSRF or Cookie evidence.
    fn cookie_handoff_proves_identity_with_cookie_proof(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
        verified_flow_proof: bool,
    ) -> bool {
        let is_ticketless_service_route = self
            .identity
            .client()
            .is_ticketless_service_handoff_url(&response.final_url);
        response.status.is_success()
            && self
                .identity
                .client()
                .is_cookie_backed_handoff_url(&response.final_url)
            && !page.has_login_form
            && page.failure.is_none()
            && page.invalidation.status != InvalidationStatus::Marked
            && (page.csrf.is_some()
                || response.has_cookie_update()
                || (verified_flow_proof && !is_ticketless_service_route))
    }

    /// A ticketless callback is accepted only with explicit success wording,
    /// the current response Cookie update, or the verified-flow proof from
    /// this same identity flow. A ticketless service handoff needs CSRF or a
    /// response Cookie update as its downstream session proof; the
    /// identity-flow proof is intentionally not accepted for that branch.
    fn ticketless_handoff_route_is_clean(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
    ) -> bool {
        self.ticketless_handoff_route_is_clean_with_cookie_proof(response, page, false)
    }

    fn ticketless_handoff_route_is_clean_with_cookie_proof(
        &self,
        response: &crate::identity_execution::IdentityHttpResponse,
        page: &LoginPageEvidence,
        verified_flow_proof: bool,
    ) -> bool {
        let clean_page = page.failure.is_none()
            && page.invalidation.status != InvalidationStatus::Marked
            && !page
                .anchor_ticket
                .as_ref()
                .is_some_and(|anchor| anchor.href != response.final_url.as_str());
        if !response.status.is_success() || !clean_page || page.has_login_form {
            return false;
        }

        if self
            .identity
            .client()
            .is_identity_callback_url(&response.final_url)
        {
            return self
                .identity
                .client()
                .has_identity_success_marker(response.body())
                || response.has_cookie_update()
                || verified_flow_proof;
        }

        self.identity
            .client()
            .is_ticketless_service_handoff_url(&response.final_url)
            && (page.csrf.is_some() || response.has_cookie_update())
    }

    fn replace_pending_trusted_device(&self, options: Option<OwnedTrustedDeviceOptions>) {
        let mut pending = self
            .pending_trusted_device
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *pending = options;
    }

    fn pending_trusted_device(&self) -> Option<OwnedTrustedDeviceOptions> {
        self.pending_trusted_device
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn clear_pending_trusted_device(&self) {
        self.replace_pending_trusted_device(None);
    }

    fn clear_trusted_device_attempt(&self) {
        *self
            .trusted_device_attempt
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }
    pub(crate) fn trusted_device_registration_status(&self) -> Option<TrustedDeviceStatus> {
        self.trusted_device_attempt
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .map(|result| result.status)
    }
    async fn save_trusted_device(
        &self,
        options: &OwnedTrustedDeviceOptions,
    ) -> Result<(TrustedDeviceResult, bool), IdentitySessionError> {
        {
            let mut slot = self
                .trusted_device_attempt
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(result) = slot.as_ref() {
                if matches!(
                    result.status,
                    TrustedDeviceStatus::Saved | TrustedDeviceStatus::LimitReached
                ) {
                    return Ok((result.clone(), false));
                }
            }
            // Record an in-flight failure placeholder so cancellation does not
            // leave an uninitialized slot, while still allowing retries on a
            // subsequent 2FA completion if this attempt does not reach a
            // terminal Saved/LimitReached outcome.
            *slot = Some(TrustedDeviceResult {
                status: TrustedDeviceStatus::RequestFailed,
                fingerprint3: None,
            });
        }
        let result = self.send_trusted_device_registration(options).await;
        if let Ok((value, _)) = &result {
            *self
                .trusted_device_attempt
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(value.clone());
        }
        let status = self
            .trusted_device_registration_status()
            .unwrap_or(TrustedDeviceStatus::RequestFailed);
        let outcome = match status {
            TrustedDeviceStatus::Saved => "saved",
            TrustedDeviceStatus::LimitReached => "limit_reached",
            TrustedDeviceStatus::Rejected => "rejected",
            TrustedDeviceStatus::InvalidResponse => "invalid_response",
            TrustedDeviceStatus::RequestFailed => "request_unconfirmed",
        };
        tracing::info!(target:"thukit::auth",event="trusted_device_registration",service="identity",trust_result=outcome);
        result
    }

    async fn send_trusted_device_registration(
        &self,
        options: &OwnedTrustedDeviceOptions,
    ) -> Result<(TrustedDeviceResult, bool), IdentitySessionError> {
        let input = options.as_input();
        let response = match self.identity.submit_trusted_device(input).await {
            Ok(response) => response,
            Err(IdentityExecutionError::Client(IdentityClientError::UnsupportedTrustedDevice)) => {
                return Err(IdentitySessionError::UnsupportedTrustedDevice);
            }
            Err(IdentityExecutionError::Client(IdentityClientError::InvalidInput {
                field,
                ..
            })) => return Err(IdentitySessionError::InvalidTrustedDeviceInput { field }),
            Err(_) => {
                return Ok((
                    TrustedDeviceResult {
                        status: TrustedDeviceStatus::RequestFailed,
                        fingerprint3: None,
                    },
                    false,
                ));
            }
        };
        if !self
            .identity
            .client()
            .is_trusted_device_response_url(&response.final_url)
        {
            return Ok((
                TrustedDeviceResult {
                    status: TrustedDeviceStatus::InvalidResponse,
                    fingerprint3: None,
                },
                false,
            ));
        }
        let result = parse_trusted_device_response(&response);
        let cookie_proof = matches!(
            result.status,
            TrustedDeviceStatus::Saved
                | TrustedDeviceStatus::LimitReached
                | TrustedDeviceStatus::Rejected
        ) && response.has_cookie_update();
        Ok((result, cookie_proof))
    }
}

fn pending_second_factor_snapshot(
    coordinator: &SessionCoordinator,
) -> Result<SessionSnapshot, IdentitySessionError> {
    let snapshot = coordinator.registry().snapshot_for(ServiceId::Identity);
    if snapshot.state != crate::protocol::ServiceSessionState::RequiresSecondFactor
        || !snapshot.second_factor.as_ref().is_some_and(|challenge| {
            !challenge.methods.is_empty()
                && challenge
                    .expires_at
                    .is_none_or(|expiry| expiry > chrono::Utc::now())
        })
        || snapshot
            .expires_at
            .is_some_and(|expiry| expiry <= chrono::Utc::now())
    {
        return Err(IdentitySessionError::SecondFactorNotPending);
    }
    Ok(snapshot)
}

fn restore_primary_challenge(
    coordinator: &mut SessionCoordinator,
    snapshot: &SessionSnapshot,
) -> Result<(), IdentitySessionError> {
    let challenge = snapshot
        .second_factor
        .clone()
        .ok_or(IdentitySessionError::SecondFactorNotPending)?;
    coordinator.begin_authentication(ServiceId::Identity)?;
    coordinator.require_second_factor(ServiceId::Identity, challenge, snapshot.user.clone())?;
    Ok(())
}

fn ensure_method_available(
    snapshot: &SessionSnapshot,
    method: &SecondAuthMethod,
) -> Result<(), IdentitySessionError> {
    let protocol_method = match method {
        SecondAuthMethod::Wechat => SecondFactorMethod::Wechat,
        SecondAuthMethod::Mobile => SecondFactorMethod::Mobile,
        SecondAuthMethod::Sms => SecondFactorMethod::Sms,
        SecondAuthMethod::Totp => SecondFactorMethod::Totp,
        SecondAuthMethod::Other(_) => {
            return Err(IdentitySessionError::SecondFactorMethodUnavailable {
                method: method.wire_value().to_owned(),
            });
        }
    };
    let available = snapshot.second_factor.as_ref().is_some_and(|challenge| {
        challenge.methods.contains(&protocol_method)
                // Accept the two historical phone labels for a pending
                // challenge. The selected wire value is still preserved by
                // `SecondAuthMethod`; a phone-only challenge is advertised as
                // `mobile` above so new callers send the value used by current
                // public clients.
                || matches!(method, SecondAuthMethod::Sms)
                    && challenge.methods.contains(&SecondFactorMethod::Mobile)
                || matches!(method, SecondAuthMethod::Mobile)
                    && challenge.methods.contains(&SecondFactorMethod::Sms)
    });
    if available {
        Ok(())
    } else {
        Err(IdentitySessionError::SecondFactorMethodUnavailable {
            method: method.wire_value().to_owned(),
        })
    }
}

/// The identity service has used both `mobile` and `sms` for the same phone
/// challenge over time. The challenge response is the source of truth for the
/// current deployment, so preserve the public method aliases while sending
/// the wire value that this challenge actually advertises.
fn canonical_second_factor_method(
    snapshot: &SessionSnapshot,
    method: &SecondAuthMethod,
) -> Result<SecondAuthMethod, IdentitySessionError> {
    ensure_method_available(snapshot, method)?;
    let Some(challenge) = snapshot.second_factor.as_ref() else {
        return Err(IdentitySessionError::SecondFactorNotPending);
    };
    match method {
        SecondAuthMethod::Sms
            if !challenge.methods.contains(&SecondFactorMethod::Sms)
                && challenge.methods.contains(&SecondFactorMethod::Mobile) =>
        {
            Ok(SecondAuthMethod::Mobile)
        }
        SecondAuthMethod::Mobile
            if !challenge.methods.contains(&SecondFactorMethod::Mobile)
                && challenge.methods.contains(&SecondFactorMethod::Sms) =>
        {
            Ok(SecondAuthMethod::Sms)
        }
        _ => Ok(method.clone()),
    }
}

fn parse_second_auth_success(
    response: &crate::identity_execution::IdentityHttpResponse,
) -> Result<serde_json::Value, IdentitySessionError> {
    if !is_identity_json_success_status(response.status) {
        return Err(IdentitySessionError::HttpStatus {
            status: response.status,
        });
    }
    let value: serde_json::Value = serde_json::from_str(response.body())
        .map_err(|_| IdentitySessionError::InvalidSecondFactorResponse)?;
    if value.get("result").and_then(serde_json::Value::as_str) != Some("success") {
        return Err(IdentitySessionError::SecondFactorFailed);
    }
    Ok(value)
}

fn parse_second_auth_verification(
    response: &crate::identity_execution::IdentityHttpResponse,
) -> Result<serde_json::Value, IdentitySessionError> {
    if !is_identity_json_success_status(response.status) {
        return Err(IdentitySessionError::HttpStatus {
            status: response.status,
        });
    }
    let value: serde_json::Value = serde_json::from_str(response.body())
        .map_err(|_| IdentitySessionError::InvalidSecondFactorResponse)?;
    if value.get("result").and_then(serde_json::Value::as_str) != Some("success") {
        // This parser is used only for the verification-code action.  A
        // well-formed HTTP 200 business failure therefore means the supplied
        // code was rejected (including expired, invalid, or rate-limited
        // code responses).  The raw server message is intentionally not
        // retained or exposed.
        return Err(IdentitySessionError::VerificationCodeRejected);
    }
    Ok(value)
}

fn parse_trusted_device_response(
    response: &crate::identity_execution::IdentityHttpResponse,
) -> TrustedDeviceResult {
    if !is_identity_json_success_status(response.status) {
        return TrustedDeviceResult {
            status: TrustedDeviceStatus::RequestFailed,
            fingerprint3: None,
        };
    }

    let Ok(value) = serde_json::from_str::<serde_json::Value>(response.body()) else {
        return TrustedDeviceResult {
            status: TrustedDeviceStatus::InvalidResponse,
            fingerprint3: None,
        };
    };
    let has_result_marker = value.get("result").is_some() || value.get("success").is_some();
    if !has_result_marker {
        return TrustedDeviceResult {
            status: TrustedDeviceStatus::InvalidResponse,
            fingerprint3: None,
        };
    }

    if trusted_device_response_is_success(&value) {
        // THUInfo requires result=success only. The server can register the
        // supplied stable fingerprint without returning an extra finger3.
        return TrustedDeviceResult {
            status: TrustedDeviceStatus::Saved,
            fingerprint3: trusted_device_fingerprint(&value),
        };
    }

    let is_limit = trusted_device_response_has_limit_marker(&value);
    TrustedDeviceResult {
        status: if is_limit {
            TrustedDeviceStatus::LimitReached
        } else {
            TrustedDeviceStatus::Rejected
        },
        fingerprint3: None,
    }
}

fn is_identity_json_success_status(status: StatusCode) -> bool {
    matches!(status, StatusCode::OK | StatusCode::CREATED)
}

fn trusted_device_response_is_success(value: &serde_json::Value) -> bool {
    let mut seen = false;
    for field in ["result", "success"] {
        if let Some(value) = value.get(field) {
            seen = true;
            let success = match value {
                serde_json::Value::Bool(value) => *value,
                serde_json::Value::Number(value) => value.as_i64() == Some(1),
                serde_json::Value::String(value) => matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "success" | "ok" | "true" | "1"
                ),
                _ => false,
            };
            if !success {
                return false;
            }
        }
    }
    seen
}

fn trusted_device_fingerprint(value: &serde_json::Value) -> Option<String> {
    const FINGERPRINT_FIELDS: [&str; 3] = ["finger3", "fingerPrint3", "fingerprint3"];

    fn from_object(object: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
        FINGERPRINT_FIELDS.iter().find_map(|field| {
            object
                .get(*field)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
    }

    let object = value.as_object()?;
    from_object(object).or_else(|| {
        value
            .get("object")
            .and_then(serde_json::Value::as_object)
            .and_then(from_object)
    })
}

fn trusted_device_response_has_limit_marker(value: &serde_json::Value) -> bool {
    fn text_has_limit_marker(text: &str) -> bool {
        let lower = text.to_ascii_lowercase();
        text.contains("上限")
            || text.contains("超过")
            || lower.contains("limit")
            || lower.contains("maximum")
            || lower.contains("max")
    }

    fn field_has_limit_marker(value: &serde_json::Value, field: &str) -> bool {
        match value.get(field) {
            Some(serde_json::Value::String(value)) => text_has_limit_marker(value),
            Some(serde_json::Value::Object(object)) => ["msg", "message", "error", "status"]
                .into_iter()
                .filter_map(|nested| object.get(nested))
                .any(|nested| nested.as_str().is_some_and(text_has_limit_marker)),
            _ => false,
        }
    }

    ["result", "msg", "message", "error", "status", "object"]
        .into_iter()
        .any(|field| field_has_limit_marker(value, field))
}

fn bool_field(object: &serde_json::Map<String, serde_json::Value>, name: &str) -> bool {
    object
        .get(name)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn string_field(object: &serde_json::Map<String, serde_json::Value>, name: &str) -> Option<String> {
    object
        .get(name)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// The identity service has two observed successful second-factor flow
/// markers. Keep this allowlist explicit: `result: "success"` plus an
/// arbitrary `redirectUrl` is not enough to prove that the code verification
/// actually completed the identity flow.
fn is_verified_second_factor_flow(flow: Option<&str>) -> bool {
    matches!(flow, Some("VERIFIED" | "REDIRECTIDLOGINPAGE"))
}

fn ticket_from_success_page(
    page: &LoginPageEvidence,
    handoff_proven: bool,
) -> Result<Option<ServiceTicket>, IdentitySessionError> {
    if page.invalidation.status == InvalidationStatus::Marked {
        return Err(IdentitySessionError::InvalidationMarked);
    }

    if let Some(anchor) = page.anchor_ticket.as_ref() {
        if let Some(ticket) = anchor.ticket.as_deref() {
            return ServiceTicket::new(ticket.to_owned())
                .map(Some)
                .ok_or(IdentitySessionError::InvalidAnchorTicket);
        }
    }
    if handoff_proven {
        return Ok(None);
    }
    if page.anchor_ticket.is_none() {
        Err(IdentitySessionError::MissingAnchorTicket)
    } else {
        Err(IdentitySessionError::InvalidAnchorTicket)
    }
}

/// Application-owned structured authentication diagnostics. Only fixed phases,
/// classifications and evidence-presence booleans are emitted; no host names,
/// URLs, payloads, account identifiers or credential values are formatted.
fn debug_identity_response(
    stage: &str,
    response: &crate::identity_execution::IdentityHttpResponse,
    classification: &LoginResponseClassification,
) {
    if let LoginResponseClassification::LoginFailed { evidence, .. } = classification {
        evidence.trace_safe_diagnostic();
    }
    let (ticket_present, csrf_present, login_form_present, factor_present) = match classification {
        LoginResponseClassification::AuthenticatedHandoff(page)
        | LoginResponseClassification::RedirectCallback(page)
        | LoginResponseClassification::CookieBackedHandoff(page)
        | LoginResponseClassification::LoginPage(page)
        | LoginResponseClassification::OtherPage(page)
        | LoginResponseClassification::LoginFailed { page, .. }
        | LoginResponseClassification::RequiresSecondFactor { page, .. } => (
            page.anchor_ticket
                .as_ref()
                .is_some_and(|anchor| anchor.ticket.is_some()),
            page.csrf.is_some(),
            page.has_login_form,
            page.second_factor_marker.is_some(),
        ),
        _ => (false, false, false, false),
    };
    tracing::debug!(target:"thukit::auth", event="identity_response",
        phase=diagnostic_phase(stage), endpoint=crate::telemetry::endpoint(&response.final_url),
        http_status=response.status.as_u16(), reason=login_response_classification_name(classification),
        ticket_present, csrf_present, login_form_present, factor_present,
        redirect_present=response.redirect_location.is_some(), cookie_updated=response.has_cookie_update());
}

fn debug_identity_handoff(
    stage: &str,
    page: &LoginPageEvidence,
    handoff_proven: bool,
    verified_flow_proof: bool,
) {
    let ticket_present = page
        .anchor_ticket
        .as_ref()
        .is_some_and(|anchor| anchor.ticket.is_some());
    let reason = if ticket_present || handoff_proven {
        "verified"
    } else if page.invalidation.status == InvalidationStatus::Marked {
        "invalidation_marked"
    } else if page.failure.is_some() {
        "login_failed"
    } else if page.anchor_ticket.is_none() {
        "missing_anchor_ticket"
    } else {
        "unproven_handoff"
    };
    tracing::debug!(target:"thukit::auth",event="identity_handoff",phase=diagnostic_phase(stage),reason,
        ticket_present,csrf_present=page.csrf.is_some(),handoff_proven,
        verified_flow=verified_flow_proof,login_form_present=page.has_login_form);
}

fn debug_second_factor_result(
    flow: &Option<String>,
    has_redirect_url: bool,
    verified_flow_cookie_proof: bool,
) {
    tracing::debug!(target:"thukit::auth",event="factor_response",reason=diagnostic_second_factor_flow(flow.as_deref()),
        redirect_present=has_redirect_url,verified_flow=verified_flow_cookie_proof);
}

fn diagnostic_phase(stage: &str) -> &'static str {
    match stage {
        "primary-submit" => "primary_submit",
        "primary-handoff" => "primary_handoff",
        "handoff-fetch" => "handoff_fetch",
        "second-factor-redirect" => "second_factor_redirect",
        "second-factor-handoff" => "second_factor_handoff",
        _ => "other",
    }
}

fn diagnostic_second_factor_flow(flow: Option<&str>) -> &'static str {
    match flow {
        Some("VERIFIED") => "verified",
        Some("REDIRECTIDLOGINPAGE") => "redirect_id_login_page",
        Some(_) => "other",
        None => "missing",
    }
}

fn diagnostic_route_name(path: &str) -> &'static str {
    let path = path.trim_end_matches('/');
    match path {
        "" => "root",
        "/do/off/ui/auth/login/check" => "identity_submit",
        "/do/off/ui/auth/login/checkSingle" => "identity_check_single",
        "/do/off/ui/auth/login/redirect2Jsp" => "identity_callback",
        "/b/doubleAuth/login" => "identity_second_auth",
        "/b/doubleAuth/personal/saveFinger" => "identity_trusted_device",
        _ if path.starts_with("/do/off/ui/auth/login/form/") => "identity_login_form",
        _ if path.starts_with("/https/")
            || path.starts_with("/http/")
            || path.starts_with("/https-443/")
            || path.starts_with("/http-80/") =>
        {
            "webvpn_wrapper"
        }
        _ if path.starts_with("/b/") || path.starts_with("/f/") => "service_handoff",
        _ => "other",
    }
}

fn login_response_classification_name(
    classification: &LoginResponseClassification,
) -> &'static str {
    match classification {
        LoginResponseClassification::HttpStatus { .. } => "http_status",
        LoginResponseClassification::UnexpectedOrigin => "unexpected_origin",
        LoginResponseClassification::LoginFailed { .. } => "login_failed",
        LoginResponseClassification::RequiresSecondFactor { .. } => "second_factor_required",
        LoginResponseClassification::AuthenticatedHandoff(_) => "authenticated_handoff",
        LoginResponseClassification::RedirectCallback(_) => "redirect_callback",
        LoginResponseClassification::CookieBackedHandoff(_) => "cookie_backed_handoff",
        LoginResponseClassification::LoginPage(_) => "login_page",
        LoginResponseClassification::OtherPage(_) => "other_page",
    }
}

impl From<IdentitySessionError> for crate::error::ServiceError {
    fn from(error: IdentitySessionError) -> Self {
        crate::error::ServiceError::Adapter {
            message: error.to_string(),
        }
    }
}

#[cfg(test)]
mod trusted_device_retry_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn save_trusted_device_retries_after_request_failed_and_short_circuits_after_saved() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let attempt = hits_clone.fetch_add(1, Ordering::SeqCst) + 1;
                if attempt == 1 {
                    // First attempt fails with HTTP 500 -> RequestFailed.
                    let resp = "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                } else {
                    // Second attempt succeeds with Saved + finger3.
                    let body = r#"{"result":"success","object":{"finger3":"fp3-saved-after-retry"}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: TRUSTED=1; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                }
            }
        });

        let profile = crate::identity::IdentityLoginProfile::new(
            "ALL_ZHJW",
            "/do/off/ui/auth/login/form/{appId}/0",
            crate::identity::LoginFormProfile::new(
                "/do/off/ui/auth/login/check",
                crate::identity::FormEncoding::UrlEncoded,
                crate::identity::LoginFormFields::common(),
            ),
            crate::identity::SecondAuthProfile::new(
                "/b/doubleAuth/login",
                "type",
                "action",
                Vec::new(),
                crate::identity::SecondAuthActions::new(None, None, None, None),
            ),
        );
        let client = crate::identity_client::IdentityClient::new(
            crate::identity_client::IdentityClientConfig::new(format!("http://{addr}"), profile)
                .expect("config"),
        )
        .expect("identity client");
        let exec = IdentityExecutionClient::new(client, "Mozilla/5.0 (Test)").expect("exec");
        let orchestrator = IdentitySessionOrchestrator::new(exec);
        let options = OwnedTrustedDeviceOptions {
            fingerprint: "0123456789abcdef0123456789abcdef".to_owned(),
            device_name: "thukit".to_owned(),
            single_login: None,
        };

        // 1st attempt: fails with RequestFailed (HTTP 500) -> NOT latched permanently.
        let (first, _) = orchestrator
            .save_trusted_device(&options)
            .await
            .expect("first attempt returns status");
        assert_eq!(first.status, TrustedDeviceStatus::RequestFailed);
        assert_eq!(first.fingerprint3(), None);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // 2nd attempt: retries and succeeds with Saved + fingerprint3.
        let (second, cookie_proof) = orchestrator
            .save_trusted_device(&options)
            .await
            .expect("second attempt succeeds");
        assert_eq!(second.status, TrustedDeviceStatus::Saved);
        assert_eq!(second.fingerprint3(), Some("fp3-saved-after-retry"));
        assert!(cookie_proof);
        assert_eq!(hits.load(Ordering::SeqCst), 2);

        // 3rd attempt: short-circuits on terminal Saved without hitting server again.
        let (third, third_cookie_proof) = orchestrator
            .save_trusted_device(&options)
            .await
            .expect("third attempt short-circuits");
        assert_eq!(third.status, TrustedDeviceStatus::Saved);
        assert_eq!(third.fingerprint3(), Some("fp3-saved-after-retry"));
        assert!(!third_cookie_proof);
        assert_eq!(hits.load(Ordering::SeqCst), 2);

        server.abort();
    }
}
