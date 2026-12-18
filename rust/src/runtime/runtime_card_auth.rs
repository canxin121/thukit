//! Card target-password continuation, not a new primary login. Public keys
//! and current-account context are short lived; secrets never enter a DTO.
use super::*;
use zeroize::Zeroizing;

pub(super) struct CardPasswordBoundary {
    user: UserIdentity,
    public_key: String,
    hidden_fields: Vec<crate::identity::LoginFormHiddenField>,
    card_origin: Url,
    created_at: std::time::Instant,
}
impl CardPasswordBoundary {
    pub(super) fn new(
        user: UserIdentity,
        public_key: String,
        hidden_fields: Vec<crate::identity::LoginFormHiddenField>,
        card_origin: Url,
    ) -> Self {
        Self {
            user,
            public_key,
            hidden_fields,
            card_origin,
            created_at: std::time::Instant::now(),
        }
    }
}

impl CampusRuntime {
    fn card_password_interaction_enabled(&self) -> bool {
        self.sdk_card_password_interaction
            || (!self.persist_sessions && self.terminal_interactive_auth)
    }

    pub(super) fn has_terminal_card_password_boundary(&self) -> bool {
        self.terminal_interactive_auth && self.has_campus_card_password_challenge()
    }

    pub(super) fn cancel_terminal_card_password(&mut self) {
        self.pending_card_password = None;
    }

    pub(crate) fn has_campus_card_password_challenge(&self) -> bool {
        self.card_password_interaction_enabled() && self.pending_card_password.is_some()
    }

    pub(crate) fn has_campus_card_second_factor_challenge(&self) -> bool {
        self.current_service_second_factor()
            .is_some_and(|pending| pending.target == ServiceSecondFactorTarget::CampusCard)
    }

    pub(crate) fn cancel_campus_card_password_challenge(&mut self) {
        self.pending_card_password = None;
    }

    pub(crate) async fn submit_campus_card_password(
        &mut self,
        password: Zeroizing<String>,
    ) -> Result<(), String> {
        self.complete_card_password(password).await
    }

    pub(super) async fn complete_terminal_card_password(
        &mut self,
        password: Zeroizing<String>,
    ) -> Result<(), String> {
        if !self.terminal_interactive_auth {
            return Err("campus_card_password_boundary_invalid".to_owned());
        }
        self.complete_card_password(password).await
    }

    async fn complete_card_password(&mut self, password: Zeroizing<String>) -> Result<(), String> {
        // Consume before validation or I/O. Declined, stale, malformed and
        // ambiguous attempts cannot open a second automatic submission.
        let boundary = self
            .pending_card_password
            .take()
            .ok_or("campus_card_password_boundary_missing")?;
        if !self.card_password_interaction_enabled()
            || password.is_empty()
            || password.len() > 4096
            || boundary.created_at.elapsed() > Duration::from_secs(120)
            || !self.service_session_is_proven(ServiceId::Identity)
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .user
                .as_ref()
                != Some(&boundary.user)
            || self.configured_card_origin()? != boundary.card_origin
        {
            return self.fail("campus_card_password_boundary_invalid");
        }
        let handoff = self
            .submit_card_target_password(
                &boundary.user,
                &password,
                boundary.public_key,
                &boundary.hidden_fields,
            )
            .await?;
        self.finish_card_handoff(&boundary.user, handoff).await?;
        self.last_error = None;
        Ok(())
    }

    pub(super) async fn submit_card_target_password(
        &mut self,
        user: &UserIdentity,
        password: &str,
        public_key: String,
        hidden_fields: &[crate::identity::LoginFormHiddenField],
    ) -> Result<Url, String> {
        self.require_new_identity_handoff()?;
        let identity_client = self.identity.identity().client().clone();
        let card_origin = self.configured_card_origin()?;
        let wire_password =
            Zeroizing::new(encrypt_password(&password, &public_key).map_err(|error| {
                self.record_card_session_error(format!("campus card identity crypto: {error}"))
            })?);
        let response = self
            .sso_submit_target_password(
                CAMPUS_CARD_SSO_TARGET.split('/').next().unwrap_or_default(),
                &user.username,
                &wire_password,
                hidden_fields,
            )
            .await
            .map_err(|error| {
                self.record_card_session_error(format!("campus card identity login: {error}"))
            })?;

        let response_page = identity_client.parse_login_page(response.body());
        if response_page.second_factor_marker.is_some() {
            self.pause_for_service_second_factor(ServiceSecondFactorTarget::CampusCard)
                .await?;
            return Err("campus_card_factor_pending".to_owned());
        }
        if response_page
            .failure
            .as_ref()
            .is_some_and(|failure| failure.reason == LoginFailureReason::InvalidCredentials)
        {
            self.record_identity_session_error(IdentitySessionError::LoginFailed {
                reason: LoginFailureReason::InvalidCredentials,
            });
            return Err(self.require_identity_login("统一认证凭证已失效，请重新登录"));
        }
        card_target_from_identity_evidence(
            &identity_client,
            &response.final_url,
            response.status,
            response.redirect_location.as_ref(),
            response.body(),
            &card_origin,
        )
        .ok_or_else(|| self.record_card_session_error("校园卡统一认证未返回服务跳转"))
    }
}
