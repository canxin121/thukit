//! Resume the independent network account from the shared browser session.
//! Stored account selection never grants access: `/users` must prove the
//! expected account before any restored balance or device data is returned.
use super::*;
use crate::{transport::CampusHttpTransport, usereg_adapter::UseregAdapterError};

impl CampusRuntime {
    fn default_usereg_adapter(&mut self) -> Result<UseregAdapter, String> {
        let base = Url::parse(WEBVPN_BASE_URL)
            .and_then(|url| url.join(USEREG_TARGET_PREFIX))
            .map_err(|_| self.record_error("网络自助地址配置无效"))?;
        let config = UseregClientConfig::new(base.to_string(), UseregProfile::default())
            .map_err(|_| self.record_error("网络自助配置无效"))?;
        Ok(UseregAdapter::new(
            UseregClient::new(config).map_err(|_| self.record_error("网络自助配置无效"))?,
        ))
    }

    pub(super) fn can_resume_usereg(&self) -> bool {
        self.usereg_resume_allowed
            && self.self_service_account_username.is_some()
            && self.usereg_pending.is_none()
            && self
                .cache_user_for_read()
                .ok()
                .flatten()
                .is_some_and(|user| {
                    self.self_service_account_owner.as_deref() == Some(user.username.as_str())
                })
    }

    async fn recover_usereg_access(&mut self, expected: &str) -> Result<(), String> {
        let owner = self.self_service_account_owner.clone();
        self.portal_bootstrapped = false;
        self.portal_csrf = None;
        let user = self.ensure_identity_user_for_live_read().await?;
        if owner.as_deref() != Some(user.username.as_str())
            || self.self_service_account_username.as_deref() != Some(expected)
        {
            return self.fail("网络自助账号与当前校园账号不一致，请重新登录网络自助");
        }
        // Shares the primary recovery's consumed handoff and backoff guards.
        // This never submits a network password or refreshes a captcha.
        self.ensure_portal_bootstrap(&user).await
    }

    async fn prove_usereg_cookies(
        &mut self,
        adapter: &UseregAdapter,
        expected: &str,
        recover_access: bool,
    ) -> Result<(), String> {
        let mut proof = adapter
            .confirm_account_username(self.identity.transport(), expected)
            .await;
        if recover_access
            && proof
                .as_ref()
                .is_err_and(|error| error.is_access_session_failure())
        {
            self.recover_usereg_access(expected).await?;
            proof = adapter
                .confirm_account_username(self.identity.transport(), expected)
                .await;
        }
        if let Err(error) = proof {
            if error.is_session_failure() {
                self.invalidate_service_session(ServiceId::Usereg);
                self.persist_self_service_selection();
            }
            return Err(self.record_usereg_failure("usereg_resume", &error));
        }
        self.coordinator
            .begin_authentication(ServiceId::Usereg)
            .and_then(|_| {
                self.coordinator.mark_authenticated(
                    ServiceId::Usereg,
                    UserIdentity {
                        username: expected.to_owned(),
                        display_name: None,
                    },
                    None,
                    None,
                    None,
                )
            })
            .map_err(|_| self.record_error("网络自助登录状态恢复未完成，请重试"))?;
        self.usereg_adapter = Some(adapter.clone());
        self.usereg_resume_allowed = true;
        self.last_usereg_failure_code = None;
        self.last_error = None;
        self.persist_identity_resume_state_after_live_read("usereg");
        Ok(())
    }

    pub(super) async fn ensure_usereg_session(&mut self) -> Result<UseregAdapter, String> {
        self.allow_live_operation()?;
        if self.service_session_is_proven(ServiceId::Usereg) {
            return Ok(self.usereg_adapter.clone().expect("proven adapter"));
        }
        if !self.can_resume_usereg() {
            return self.fail("网络自助服务会话未建立，请登录网络自助");
        }
        let user = Box::pin(self.ensure_identity_user_for_live_read()).await?;
        if self.self_service_account_owner.as_deref() != Some(user.username.as_str()) {
            return self.fail("网络自助账号与当前校园账号不一致，请重新登录网络自助");
        }
        let expected = self
            .self_service_account_username
            .clone()
            .ok_or_else(|| self.record_error("请登录网络自助"))?;
        let adapter = self.default_usereg_adapter()?;
        self.prove_usereg_cookies(&adapter, &expected, true).await?;
        Ok(adapter)
    }

    /// Bounded replay applies only to GET readers. A network login, captcha
    /// submission or device-disconnect POST must never use this wrapper.
    pub(super) async fn read_usereg_with_recovery<T, F, Fut>(
        &mut self,
        stage: &'static str,
        mut read: F,
    ) -> Result<T, String>
    where
        F: FnMut(UseregAdapter, CampusHttpTransport, String) -> Fut,
        Fut: std::future::Future<Output = Result<T, UseregAdapterError>>,
    {
        let adapter = self.ensure_usereg_session().await?;
        let expected = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Usereg)
            .user
            .ok_or_else(|| self.record_error("网络自助服务会话未建立"))?
            .username;
        let mut result = read(
            adapter.clone(),
            self.identity.transport().clone(),
            expected.clone(),
        )
        .await;
        if result
            .as_ref()
            .is_err_and(|error| error.is_access_session_failure())
        {
            self.recover_usereg_access(&expected).await?;
            // Recovery may have reset all in-memory proofs; bind this cookie
            // session to the independently selected network account again.
            self.prove_usereg_cookies(&adapter, &expected, false)
                .await?;
            result = read(adapter, self.identity.transport().clone(), expected).await;
        }
        match result {
            Ok(value) => {
                self.last_usereg_failure_code = None;
                self.last_error = None;
                self.persist_identity_resume_state_after_live_read("usereg");
                Ok(value)
            }
            Err(error) => {
                if error.is_session_failure() {
                    self.invalidate_service_session(ServiceId::Usereg);
                    self.persist_self_service_selection();
                }
                Err(self.record_usereg_failure(stage, &error))
            }
        }
    }

    /// Commit logout/expiry even when no successful business read follows it.
    /// Cookie snapshots alone cannot resurrect a removed account selection.
    pub(super) fn persist_self_service_selection(&mut self) {
        if !self.persist_sessions || self.sdk_identity_snapshot_once {
            return;
        }
        let Some(mut metadata) = self.resume_account_metadata.clone() else {
            return;
        };
        if self.self_service_account_owner.as_deref() == Some(metadata.username.as_str()) {
            metadata.self_service_username = self.self_service_account_username.clone();
            metadata.self_service_resume_allowed = self.usereg_resume_allowed;
        } else {
            metadata.self_service_username = None;
            metadata.self_service_resume_allowed = false;
        }
        let result = self
            .recovery_lease
            .as_ref()
            .ok_or_else(|| "missing authority".to_owned())
            .and_then(|lease| {
                lease.with_current(|| {
                    crate::session_persistence::save_account_metadata_at_root(
                        &self.persistence_root,
                        &metadata,
                    )
                })
            });
        if result.is_ok() {
            self.resume_account_metadata = Some(metadata);
        } else {
            self.last_error = Some("网络自助登录状态未能保存到本机，请检查应用存储后重试".into());
        }
    }

    pub(super) fn resolve_usereg_password(
        &self,
        username: &str,
        password: String,
    ) -> Result<String, String> {
        if !password.is_empty() {
            return Ok(password);
        }
        if let Some(stored) = self
            .load_saved_self_service_credentials(username)
            .map_err(|_| "网络自助已保存的密码暂时不可用，请重新填写密码")?
        {
            return Ok(stored.password);
        }
        let user = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user;
        if let Some(user) = user.filter(|user| user.username == username) {
            if let Some(password) = &self.primary_password {
                return Ok(password.clone());
            }
            if self.saved_credential_opt_in_matches(&user) {
                if let Some(stored) = self
                    .load_credential_for_current_authority(username)
                    .map_err(|_| "已保存的密码暂时不可用，请重新填写密码")?
                {
                    return Ok(stored.password);
                }
            }
        }
        Err("请输入网络自助密码".into())
    }
}
