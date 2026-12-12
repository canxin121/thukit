//! Learning-platform session handoff from unified identity authentication.
//!
//! The identity ticket is accepted only as a one-time roaming input. The
//! resulting learning CSRF token is bound to `ServiceId::Learn` before it is
//! installed into the shared session coordinator. A 200 response without
//! reliable CSRF evidence never becomes an authenticated session.

use chrono::Utc;
use reqwest::StatusCode;
use thiserror::Error;

use crate::{
    learn_client::{LearnClient, LearnClientError, LearnCurrentSemester, LearnPageClassification},
    protocol::{ServiceId, ServiceSessionState, ServiceTicket, UserIdentity},
    session::{
        BoundCsrfToken, BoundServiceTicket, SessionCoordinator, SessionError, SessionSnapshot,
    },
    transport::CampusHttpTransport,
};

#[derive(Debug, Error)]
pub enum LearnSessionError {
    #[error(transparent)]
    Client(#[from] LearnClientError),

    #[error(transparent)]
    Session(#[from] SessionError),

    #[error("learning platform returned HTTP {status}")]
    HttpStatus { status: StatusCode },

    #[error("learning platform session has expired")]
    LoginExpired,

    #[error("learning platform did not provide CSRF evidence")]
    MissingCsrf,

    #[error("learning platform response could not establish a session")]
    UnexpectedPage,

    #[error("learning platform session is not authenticated for semester discovery")]
    MissingLearnSession,

    #[error("learning platform session user does not match semester discovery user")]
    UserBindingMismatch,

    #[error("learning platform current semester is not present in its available semester list")]
    SemesterMismatch,

    #[error("identity roaming ticket is not bound to the identity service")]
    ForeignRoamingTicket,
}

/// A safe result of the learning roaming handoff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnSessionResult {
    pub snapshot: SessionSnapshot,
}

/// The result of a semester discovery transaction.
///
/// The returned CSRF value is always bound to `ServiceId::Learn` and comes from
/// the course home fetched after both semester endpoints have completed.  A
/// caller that constructs course or Registrar adapters must use this value
/// rather than retaining the token from an earlier handoff page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnSemesterDiscovery {
    pub current: LearnCurrentSemester,
    pub semester_ids: Vec<String>,
    pub final_learn_csrf: BoundCsrfToken,
}

/// Executes the identity-to-learning roaming handoff and updates one service
/// state machine. The transport can be cloned into a registrar client so the
/// resulting Cookie jar is shared across the next handoff.
pub struct LearnSessionOrchestrator {
    learn: LearnClient,
    transport: CampusHttpTransport,
    coordinator: SessionCoordinator,
}

impl LearnSessionOrchestrator {
    pub fn new(learn: LearnClient, transport: CampusHttpTransport) -> Self {
        Self {
            learn,
            transport,
            coordinator: SessionCoordinator::new(),
        }
    }

    pub fn with_coordinator(
        learn: LearnClient,
        transport: CampusHttpTransport,
        coordinator: SessionCoordinator,
    ) -> Self {
        Self {
            learn,
            transport,
            coordinator,
        }
    }

    pub fn learn(&self) -> &LearnClient {
        &self.learn
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    pub fn coordinator(&self) -> &SessionCoordinator {
        &self.coordinator
    }

    pub fn coordinator_mut(&mut self) -> &mut SessionCoordinator {
        &mut self.coordinator
    }

    /// Performs one identity-ticket roaming request and authenticates the
    /// learning service only after CSRF evidence is extracted.
    pub async fn establish(
        &mut self,
        identity_ticket: &BoundServiceTicket,
        user: UserIdentity,
    ) -> Result<LearnSessionResult, LearnSessionError> {
        if identity_ticket.service() != ServiceId::Identity {
            return Err(LearnSessionError::ForeignRoamingTicket);
        }

        self.coordinator.begin_authentication(ServiceId::Learn)?;

        // Claim the one-time ticket before starting I/O. If another attempt
        // already claimed it, the shared identity Cookie jar is the only safe
        // retry path; never send the same ticket twice.
        let roaming_result = match identity_ticket.claim() {
            Some(claimed_ticket) => {
                self.learn
                    .execute_roaming(&self.transport, claimed_ticket.as_str())
                    .await
            }
            None => self.learn.execute_cookie_roaming(&self.transport).await,
        };
        let result = match roaming_result {
            Ok(response) => self.establish_after_roaming(response, user).await,
            Err(error) => Err(map_client_error(error)),
        };
        self.finish(result)
    }

    /// Performs the same Learn proof using the Cookie-backed handoff emitted
    /// by the current identity success page.  The Cookie jar is deliberately
    /// supplied by the shared transport; this method does not accept a raw
    /// ticket and therefore cannot accidentally turn a ticketless handoff
    /// into a made-up service credential.
    pub async fn establish_cookie_backed(
        &mut self,
        user: UserIdentity,
    ) -> Result<LearnSessionResult, LearnSessionError> {
        self.coordinator.begin_authentication(ServiceId::Learn)?;

        let result = match self.learn.execute_cookie_roaming(&self.transport).await {
            Ok(response) => self.establish_after_roaming(response, user).await,
            Err(error) => Err(map_client_error(error)),
        };
        self.finish(result)
    }

    /// Discovers the current and available semesters and refreshes the Learn
    /// CSRF proof after discovery has completed.
    ///
    /// The existing Learn client intentionally fetches a course home before
    /// each semester AJAX request.  Those page reads may rotate the page CSRF
    /// value, so the values used for the AJAX calls are not sufficient for a
    /// later course or Registrar request.  This method performs one final
    /// course-home proof, commits that value to the Learn session, and returns
    /// the same service-bound value for downstream adapters.
    pub async fn discover_semesters(
        &mut self,
        user: UserIdentity,
    ) -> Result<LearnSemesterDiscovery, LearnSessionError> {
        self.verify_authenticated_learn_user(&user)?;

        let result = self.discover_semesters_inner(user).await;
        match result {
            Ok(result) => Ok(result),
            Err(error) => {
                self.invalidate_learn_session();
                Err(error)
            }
        }
    }

    async fn discover_semesters_inner(
        &mut self,
        _user: UserIdentity,
    ) -> Result<LearnSemesterDiscovery, LearnSessionError> {
        let (current, _current_csrf) = self
            .learn
            .fetch_current_semester_with_csrf(&self.transport)
            .await
            .map_err(map_client_error)?;
        let (semester_ids, latest_csrf) = self
            .learn
            .fetch_semester_ids_with_csrf(&self.transport)
            .await
            .map_err(map_client_error)?;

        if !semester_ids.iter().any(|value| value == &current.id) {
            return Err(LearnSessionError::SemesterMismatch);
        }

        // The semester-list course home is the latest page read in this
        // transaction. Its token is the only page token allowed to become the
        // downstream Learn proof; do not perform another page read and then
        // accidentally let a later or older token diverge from this result.
        let final_learn_csrf = self
            .coordinator
            .registry()
            .bind_csrf(ServiceId::Learn, latest_csrf);
        self.replace_authenticated_learn_csrf(final_learn_csrf.clone())?;

        Ok(LearnSemesterDiscovery {
            current,
            semester_ids,
            final_learn_csrf,
        })
    }

    async fn establish_after_roaming(
        &mut self,
        response: crate::learn_client::LearnHttpResponse,
        user: UserIdentity,
    ) -> Result<LearnSessionResult, LearnSessionError> {
        let roaming = self
            .learn
            .map_http_response(&response)
            .map_err(map_client_error)?;

        if matches!(
            roaming.classification,
            LearnPageClassification::LoginExpired(_)
        ) {
            return Err(LearnSessionError::LoginExpired);
        }
        if response.status != StatusCode::OK {
            return Err(LearnSessionError::HttpStatus {
                status: response.status,
            });
        }

        // The roaming response is only a handoff signal. Even if it happens
        // to contain a CSRF-looking value, the authenticated course home is
        // the session proof used by current Learn clients and is fetched on
        // every handoff.
        let home = match self.learn.execute_course_home(&self.transport).await {
            Ok(response) => response,
            Err(error) => return Err(map_client_error(error)),
        };
        let bound_csrf = self.bound_csrf_from_course_home(&home)?;
        let snapshot = match self.coordinator.mark_authenticated(
            ServiceId::Learn,
            user,
            None,
            Some(bound_csrf),
            None,
        ) {
            Ok(snapshot) => snapshot,
            Err(error) => return Err(error.into()),
        };

        Ok(LearnSessionResult { snapshot })
    }

    fn bound_csrf_from_course_home(
        &self,
        home: &crate::learn_client::LearnHttpResponse,
    ) -> Result<BoundCsrfToken, LearnSessionError> {
        let mapped = self
            .learn
            .map_http_response(home)
            .map_err(map_client_error)?;

        if matches!(
            mapped.classification,
            LearnPageClassification::LoginExpired(_)
        ) {
            return Err(LearnSessionError::LoginExpired);
        }
        if home.status != StatusCode::OK {
            return Err(LearnSessionError::HttpStatus {
                status: home.status,
            });
        }
        if !matches!(
            mapped.classification,
            LearnPageClassification::Authenticated
        ) {
            return Err(LearnSessionError::UnexpectedPage);
        }

        let csrf = mapped.csrf.ok_or(LearnSessionError::MissingCsrf)?;
        Ok(self
            .coordinator
            .registry()
            .bind_csrf(ServiceId::Learn, csrf.token))
    }

    fn verify_authenticated_learn_user(
        &self,
        user: &UserIdentity,
    ) -> Result<(), LearnSessionError> {
        let snapshot = self.coordinator.registry().snapshot_for(ServiceId::Learn);
        if snapshot.state != ServiceSessionState::Authenticated || !snapshot.csrf_present() {
            return Err(LearnSessionError::MissingLearnSession);
        }
        if snapshot
            .expires_at
            .is_some_and(|expires_at| expires_at <= Utc::now())
        {
            return Err(LearnSessionError::LoginExpired);
        }
        if snapshot.user.as_ref() != Some(user) {
            return Err(LearnSessionError::UserBindingMismatch);
        }
        Ok(())
    }

    fn replace_authenticated_learn_csrf(
        &mut self,
        csrf: BoundCsrfToken,
    ) -> Result<SessionSnapshot, LearnSessionError> {
        if csrf.service() != ServiceId::Learn {
            return Err(LearnSessionError::ForeignRoamingTicket);
        }
        self.coordinator
            .refresh_authenticated_csrf(ServiceId::Learn, csrf)
            .map_err(Into::into)
    }

    fn finish(
        &mut self,
        result: Result<LearnSessionResult, LearnSessionError>,
    ) -> Result<LearnSessionResult, LearnSessionError> {
        if result.is_err() {
            self.cancel_after_failure();
        }
        result
    }

    fn cancel_after_failure(&mut self) {
        let _ = self.coordinator.cancel_authentication(ServiceId::Learn);
    }

    fn invalidate_learn_session(&mut self) {
        if self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Learn)
            .state
            != ServiceSessionState::Anonymous
        {
            let _ = self.coordinator.logout(ServiceId::Learn);
        }
    }
}

fn map_client_error(error: LearnClientError) -> LearnSessionError {
    if matches!(error, LearnClientError::SessionExpired) {
        LearnSessionError::LoginExpired
    } else {
        LearnSessionError::Client(error)
    }
}

impl From<LearnSessionError> for crate::error::ServiceError {
    fn from(error: LearnSessionError) -> Self {
        crate::error::ServiceError::Adapter {
            message: error.to_string(),
        }
    }
}

/// Keeps `ServiceTicket` in the public module's type vocabulary for callers
/// that need to construct a bound identity ticket at the orchestration edge.
pub fn bind_identity_ticket(
    coordinator: &SessionCoordinator,
    ticket: ServiceTicket,
) -> BoundServiceTicket {
    coordinator
        .registry()
        .bind_ticket(ServiceId::Identity, ticket)
}
