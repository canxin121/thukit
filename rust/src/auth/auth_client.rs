//! Authentication client facades for Identity and SelfService account domains.

use std::fmt;

use zeroize::Zeroize;

use crate::auth::{AccountAuthStatus, AuthStatus, SecondFactorMethod, SelfServiceLoginPhase};
use crate::client::{
    Client, IdentityLoginOutcome, IdentityLoginRequest, SelfServiceCaptcha, SelfServiceLoginOutcome,
};
use crate::error::Error;

/// Authentication state and account-specific login flows.
pub struct AuthClient<'client> {
    inner: &'client mut Client,
}

impl<'client> AuthClient<'client> {
    pub(crate) fn new(inner: &'client mut Client) -> Self {
        Self { inner }
    }
}

impl AuthClient<'_> {
    /// Returns the current states of both independent account domains.
    pub fn status(&self) -> AuthStatus {
        self.inner.auth_status()
    }

    /// Borrows the unified Identity login and second-factor flow.
    pub fn identity(&mut self) -> IdentityAuthClient<'_> {
        IdentityAuthClient { inner: self.inner }
    }

    /// Borrows the independent network self-service login flow.
    pub fn self_service(&mut self) -> SelfServiceAuthClient<'_> {
        SelfServiceAuthClient { inner: self.inner }
    }

    /// Logs out both account domains and their authenticated service sessions.
    /// Local network connection profiles are unaffected.
    pub fn logout_all(&mut self) -> Result<AuthStatus, Error> {
        self.inner.logout_all()
    }
}

/// Unified Identity authentication operations.
pub struct IdentityAuthClient<'client> {
    inner: &'client mut Client,
}

impl IdentityAuthClient<'_> {
    /// Returns the current Identity account state.
    pub fn status(&self) -> AccountAuthStatus {
        self.inner.auth_status().identity().clone()
    }

    /// Returns an active Identity or downstream service second-factor
    /// challenge. Card target-password prompts remain available from
    /// [`crate::client::CampusCardClient::pending_interaction`].
    pub fn interaction(&self) -> Result<Option<IdentityLoginOutcome>, Error> {
        self.inner.identity_interaction()
    }

    /// Explicitly revalidates a restored or recoverable expired Identity
    /// session. This is a no-op when no recoverable session is present or when
    /// Rust policy already determined interactive login is required.
    pub async fn revalidate_restored_session(&mut self) -> Result<AuthStatus, Error> {
        self.inner.revalidate_identity_session().await
    }

    /// Explicitly establishes or retries a named downstream service session,
    /// reopening its bounded retry gate on explicit caller action.
    pub async fn establish_service_session(&mut self, service: &str) -> Result<AuthStatus, Error> {
        self.inner.establish_service_session(service).await
    }

    /// Cancels a pending service-level second-factor challenge without
    /// altering the authenticated primary Identity session.
    pub fn cancel_service_second_factor(&mut self) -> bool {
        self.inner.cancel_service_second_factor()
    }

    /// Starts Identity login with the selected academic stage preference.
    pub async fn login(
        &mut self,
        request: IdentityLoginRequest,
    ) -> Result<IdentityLoginOutcome, Error> {
        self.inner.login_identity(request).await
    }

    /// Sends a second-factor code requested by the current Identity challenge.
    pub async fn send_code(
        &mut self,
        method: SecondFactorMethod,
    ) -> Result<IdentityLoginOutcome, Error> {
        self.inner.send_second_factor_code(method).await
    }

    /// Completes the current Identity second-factor challenge once.
    pub async fn submit_code(
        &mut self,
        method: SecondFactorMethod,
        code: String,
    ) -> Result<IdentityLoginOutcome, Error> {
        self.inner.complete_second_factor(method, code).await
    }

    /// Logs out Identity and invalidates service proofs derived from it. If a
    /// SelfService account was selected, it remains visible as expired because
    /// that service shares Identity's access route.
    pub fn logout(&mut self) -> Result<AuthStatus, Error> {
        self.inner.logout_identity()
    }
}

/// One-shot credentials for an independent SelfService login.
pub struct SelfServiceLoginRequest {
    username: String,
    password: String,
    remember_credentials: bool,
}

impl SelfServiceLoginRequest {
    /// Creates a request from the account name and password entered by the
    /// user. The two values are independent from Identity credentials.
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
            remember_credentials: false,
        }
    }

    /// Explicitly opts this SelfService account into Rust-owned credential
    /// storage. The Client must have a credential store configured. This
    /// never restores a session or bypasses a future captcha.
    pub fn remember_credentials(mut self, remember: bool) -> Self {
        self.remember_credentials = remember;
        self
    }
}

impl fmt::Debug for SelfServiceLoginRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelfServiceLoginRequest")
            .field("username_present", &!self.username.trim().is_empty())
            .field("password_present", &!self.password.is_empty())
            .field("remember_credentials", &self.remember_credentials)
            .finish()
    }
}

impl Drop for SelfServiceLoginRequest {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

/// USEREG authentication operations for the SelfService account domain.
pub struct SelfServiceAuthClient<'client> {
    inner: &'client mut Client,
}

impl SelfServiceAuthClient<'_> {
    /// Returns the current SelfService account state.
    pub fn status(&self) -> AccountAuthStatus {
        self.inner.auth_status().self_service().clone()
    }

    /// Returns the local captcha phase without making a request.
    ///
    /// An expired or invalid challenge is cleared and reported as
    /// [`SelfServiceLoginPhase::RestartRequired`].
    pub fn login_phase(&mut self) -> SelfServiceLoginPhase {
        self.inner.self_service_login_phase()
    }

    /// Logs out only SelfService. Identity remains active, and the local
    /// campus-network profiles are unchanged.
    pub fn logout(&mut self) -> AuthStatus {
        self.inner.logout_self_service()
    }

    /// Starts one login attempt and returns its image captcha. Identity may
    /// provide the access route, but these credentials remain SelfService
    /// credentials.
    pub async fn start_login(
        &mut self,
        mut request: SelfServiceLoginRequest,
    ) -> Result<SelfServiceCaptcha, Error> {
        self.inner
            .start_self_service_login(
                std::mem::take(&mut request.username),
                std::mem::take(&mut request.password),
                request.remember_credentials,
            )
            .await
    }

    /// Starts the captcha flow using a previously remembered credential. The
    /// password remains in Rust and the user must still complete the captcha.
    pub async fn start_saved_login(
        &mut self,
        username: impl Into<String>,
    ) -> Result<SelfServiceCaptcha, Error> {
        self.inner
            .start_saved_self_service_login(username.into())
            .await
    }

    /// Forgets one account's stored SelfService password without logging out.
    pub fn forget_saved_credentials(&mut self, username: &str) -> Result<(), Error> {
        self.inner.forget_saved_self_service_credentials(username)
    }

    /// Refreshes the active captcha explicitly. This does not resubmit a
    /// previous password or captcha answer.
    pub async fn refresh_captcha(&mut self) -> Result<SelfServiceCaptcha, Error> {
        self.inner.refresh_self_service_captcha().await
    }

    /// Submits the human-entered captcha and optional service SMS code once.
    pub async fn submit_captcha(
        &mut self,
        answer: String,
        sms_code: Option<String>,
    ) -> Result<SelfServiceLoginOutcome, Error> {
        self.inner
            .complete_self_service_login(answer, sms_code)
            .await
    }

    /// Cancels only the unfinished SelfService captcha flow.
    pub fn cancel_login(&mut self) {
        self.inner.cancel_self_service_login();
    }
}
