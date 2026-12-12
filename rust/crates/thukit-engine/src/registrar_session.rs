//! Registrar session handoff from an authenticated learning session.
//!
//! The learning platform issues the ALL_ZHJW ticket, while the registrar owns
//! the follow-up cookie session.  This orchestrator keeps those services
//! separate and promotes the registrar session only after a calendar JSONP
//! response has been decoded successfully.

use chrono::Utc;
use thiserror::Error;

use crate::{
    protocol::{AcademicStage, ServiceId, ServiceSessionState, UserIdentity},
    registrar::CalendarWindow,
    registrar_client::{RegistrarClient, RegistrarClientError, parse_all_zhjw_ticket_response},
    session::{BoundCsrfToken, SessionCoordinator, SessionError, SessionSnapshot},
};

#[derive(Debug, Error)]
pub enum RegistrarSessionError {
    #[error(transparent)]
    Client(#[from] RegistrarClientError),

    #[error(transparent)]
    Session(#[from] SessionError),

    #[error("the learning CSRF token is not bound to the learning service")]
    ForeignLearnCsrf,

    #[error("the learning session is not authenticated or has no current CSRF token")]
    MissingLearnSession,

    #[error("the supplied learning CSRF token does not belong to the current session")]
    StaleLearnCsrf,

    #[error("the Registrar handoff user does not match the authenticated learning user")]
    UserBindingMismatch,
}

impl RegistrarSessionError {
    /// Fixed diagnostics only: never include URLs, tickets or response bodies.
    pub(crate) fn diagnostic_code(&self) -> &'static str {
        use crate::transport::TransportError;
        match self {
            Self::Client(error) => match error {
                RegistrarClientError::LoginExpired { .. } => "registrar_session_expired",
                RegistrarClientError::UnexpectedOrigin => "registrar_origin_rejected",
                RegistrarClientError::InvalidTicketResponse { .. }
                | RegistrarClientError::EmptyTicket => "registrar_ticket_invalid",
                RegistrarClientError::Transport(TransportError::HttpStatus { .. }) => {
                    "registrar_http"
                }
                RegistrarClientError::Transport(TransportError::Request(_)) => "registrar_network",
                RegistrarClientError::Transport(TransportError::InvalidUrl(_)) => {
                    "registrar_config"
                }
                RegistrarClientError::Transport(TransportError::Jsonp(_)) => {
                    "registrar_calendar_jsonp"
                }
                RegistrarClientError::Transport(
                    TransportError::Decode(_) | TransportError::DecodeBody { .. },
                ) => "registrar_response_decode",
                RegistrarClientError::InvalidJsonp { .. } => "registrar_calendar_jsonp",
                RegistrarClientError::CalendarHtmlContentType
                | RegistrarClientError::InvalidCalendarContentType => {
                    "registrar_calendar_content_type"
                }
                RegistrarClientError::InvalidBusinessPayload { .. } => "registrar_calendar_payload",
                _ => "registrar_config",
            },
            _ => "registrar_session_binding",
        }
    }
}

/// The result of a registrar handoff after the calendar proof succeeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrarSessionResult {
    pub snapshot: SessionSnapshot,
}

/// Executes the learning-to-registrar handoff using one shared cookie-aware
/// [`RegistrarClient`] transport.
pub struct RegistrarSessionOrchestrator {
    registrar: RegistrarClient,
}

impl RegistrarSessionOrchestrator {
    pub fn new(registrar: RegistrarClient) -> Self {
        Self { registrar }
    }

    pub fn registrar(&self) -> &RegistrarClient {
        &self.registrar
    }

    /// Returns the configured registrar client after a handoff so a higher
    /// level runtime can keep using the same cookie jar for live reads.
    pub fn into_registrar(self) -> RegistrarClient {
        self.registrar
    }

    /// Exchanges the learning CSRF-bound session for a registrar ticket,
    /// establishes the registrar cookie session, and verifies it with one
    /// calendar JSONP request before updating the shared coordinator.
    pub async fn establish(
        &self,
        coordinator: &mut SessionCoordinator,
        learn_csrf: &BoundCsrfToken,
        user: UserIdentity,
        stage: AcademicStage,
        window: CalendarWindow,
        callback: &str,
    ) -> Result<RegistrarSessionResult, RegistrarSessionError> {
        self.verify_learning_session(coordinator, learn_csrf, &user)?;

        // Validate all caller-controlled wire inputs before changing the
        // Registrar state or making the Learn ticket exchange. This catches a
        // public, manually constructed invalid window as well as an invalid
        // callback without consuming a one-time ticket.
        self.registrar
            .calendar_request_plan(stage, window.clone(), callback.to_owned())?;
        coordinator.begin_authentication(ServiceId::Registrar)?;

        let result = self
            .establish_inner(coordinator, learn_csrf, user, stage, window, callback)
            .await;
        match result {
            Ok(result) => Ok(result),
            Err(error) => {
                let _ = coordinator.cancel_authentication(ServiceId::Registrar);
                Err(error)
            }
        }
    }

    async fn establish_inner(
        &self,
        coordinator: &mut SessionCoordinator,
        learn_csrf: &BoundCsrfToken,
        user: UserIdentity,
        stage: AcademicStage,
        window: CalendarWindow,
        callback: &str,
    ) -> Result<RegistrarSessionResult, RegistrarSessionError> {
        let raw_ticket = self
            .registrar
            .exchange_all_zhjw_ticket(Some(learn_csrf.as_csrf_token().as_str()))
            .await?;
        let ticket = parse_all_zhjw_ticket_response(&raw_ticket).map_err(|source| {
            RegistrarSessionError::Client(RegistrarClientError::InvalidTicketResponse { source })
        })?;

        self.registrar
            .establish_registrar_session(ticket.as_str())
            .await?;

        // A registrar login page can still return HTTP 200.  Treat successful
        // calendar JSONP decoding as the proof boundary instead of inferring
        // authentication from that intermediate HTML response.
        self.registrar
            .fetch_calendar_window(stage, window, callback)
            .await?;

        let snapshot =
            coordinator.mark_authenticated(ServiceId::Registrar, user, None, None, None)?;
        Ok(RegistrarSessionResult { snapshot })
    }

    fn verify_learning_session(
        &self,
        coordinator: &SessionCoordinator,
        learn_csrf: &BoundCsrfToken,
        user: &UserIdentity,
    ) -> Result<(), RegistrarSessionError> {
        if learn_csrf.service() != ServiceId::Learn {
            return Err(RegistrarSessionError::ForeignLearnCsrf);
        }

        let snapshot = coordinator.registry().snapshot_for(ServiceId::Learn);
        if snapshot.state != ServiceSessionState::Authenticated
            || !snapshot.csrf_present()
            || snapshot
                .expires_at
                .is_some_and(|expires_at| expires_at <= Utc::now())
        {
            return Err(RegistrarSessionError::MissingLearnSession);
        }

        // The ALL_ZHJW ticket is minted from the Learn session.  Comparing
        // the requested identity with that session before making any network
        // request prevents a caller from attaching a valid registrar cookie
        // proof to a different in-memory user record.  The username is the
        // stable account key; display names can legitimately change.
        let Some(bound_user) = snapshot.user.as_ref() else {
            return Err(RegistrarSessionError::MissingLearnSession);
        };
        if bound_user.username != user.username {
            return Err(RegistrarSessionError::UserBindingMismatch);
        }

        let Some(current) = coordinator.bound_csrf(ServiceId::Learn) else {
            return Err(RegistrarSessionError::MissingLearnSession);
        };
        if current.as_csrf_token() != learn_csrf.as_csrf_token() {
            return Err(RegistrarSessionError::StaleLearnCsrf);
        }

        Ok(())
    }
}
