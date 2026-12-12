//! A fresh App login connects its companion services using the same Runtime.
//! The queue is consumed before dispatch and pauses at real verification
//! boundaries. Automatic session recovery and standalone checks do not start it.
use super::*;
use std::collections::VecDeque;

#[cfg_attr(feature = "ffi-bridge", frb(ignore))]
#[derive(Default)]
pub(super) struct LoginServicesState {
    owner: Option<String>,
    network_account: Option<String>,
    pub(super) remaining: VecDeque<&'static str>,
    captcha: Option<UseregCaptchaDto>,
    issues: Vec<String>,
}

impl LoginServicesState {
    pub(super) fn start(owner: String, network_account: Option<String>) -> Self {
        Self {
            owner: Some(owner),
            network_account,
            remaining: [
                "campus_card",
                "portal",
                "info",
                "learn",
                "registrar",
                "library",
                "classroom",
                "electricity",
                "usereg",
            ]
            .into(),
            ..Self::default()
        }
    }

    pub(super) fn belongs_to(&self, user: &UserIdentity) -> bool {
        self.owner.as_deref() == Some(user.username.as_str())
    }

    pub(super) fn record_network_captcha(&mut self, username: String, captcha: UseregCaptchaDto) {
        self.network_account = Some(username);
        self.captcha = Some(captcha);
    }
}

impl CampusRuntime {
    pub(super) async fn advance_login_services(&mut self) {
        let Some(user) = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
        else {
            return;
        };
        if !self.service_session_is_proven(ServiceId::Identity)
            || self.login_services.owner.as_deref() != Some(user.username.as_str())
            || self.allow_live_operation().is_err()
        {
            return;
        }
        let mut first_error = self.last_error.clone();
        let mut progressed = false;
        while !self.login_services.remaining.is_empty() {
            if !self.service_session_is_proven(ServiceId::Identity)
                || self.current_service_second_factor().is_some()
                || self.has_campus_card_password_challenge()
                || self.usereg_pending.is_some()
            {
                break;
            }
            // Never replay an ambiguous service handoff on a later callback.
            let service = self.login_services.remaining.pop_front().unwrap();
            progressed = true;
            let result = match service {
                "campus_card" => self.ensure_card_session(&user).await,
                "portal" => self.ensure_portal_bootstrap(&user).await,
                "info" => self.ensure_info_session(&user).await,
                "learn" if self.service_session_is_proven(ServiceId::Learn) => Ok(()),
                "learn" => self.establish_learn_runtime(&user).await,
                "registrar" if self.service_session_is_proven(ServiceId::Registrar) => Ok(()),
                "registrar" => self.establish_registrar_runtime(&user).await,
                "library" => self.ensure_info_and_library(&user).await,
                "classroom" => self.ensure_classroom_session(&user).await,
                "electricity" => self.ensure_electricity_session(&user).await,
                "usereg" => self.prepare_login_network(&user).await,
                _ => unreachable!("closed App login service queue"),
            };
            if let Err(error) = result {
                if self.current_service_second_factor().is_none()
                    && !self.has_campus_card_password_challenge()
                {
                    let label = match service {
                        "campus_card" => "校园卡",
                        "portal" => "校园服务通道",
                        "info" => "信息门户",
                        "learn" => "网络学堂",
                        "registrar" => "教务系统",
                        "library" => "图书馆",
                        "classroom" => "教室查询",
                        "electricity" => "宿舍电费",
                        _ => "网络自助",
                    };
                    self.login_services
                        .issues
                        .push(format!("{label}暂未连接，可进入该服务重新登录"));
                }
                first_error.get_or_insert(error);
            }
        }
        // Refresh the paired metadata/cookie checkpoint with the portal and
        // academic context just established by this explicit login.
        if progressed && self.service_session_is_proven(ServiceId::Identity) {
            if let Err(error) = self.persist_resume_state(&user) {
                self.login_services
                    .issues
                    .push("登录状态未能保存到本机，请检查应用存储后重试".into());
                first_error.get_or_insert(error);
            }
        }
        self.last_error = first_error;
    }

    fn login_network_credentials(&self, user: &UserIdentity) -> Result<(String, String), String> {
        let username = self
            .login_services
            .network_account
            .as_deref()
            .unwrap_or(&user.username);
        if let Some(stored) = self
            .load_saved_self_service_credentials(username)
            .map_err(|_| "网络自助已保存的凭据暂时不可用")?
        {
            return Ok((username.to_owned(), stored.password));
        }
        // A separately selected network account must never receive another
        // account's primary password.
        if username != user.username {
            return Err("请在网络自助中重新填写该账号的密码".into());
        }
        if let Some(password) = self.primary_password.as_ref() {
            return Ok((user.username.clone(), password.clone()));
        }
        if self.saved_credential_opt_in_matches(user) {
            if let Some(stored) = self
                .load_credential_for_current_authority(&user.username)
                .map_err(|_| "本地登录凭据暂时不可用")?
            {
                return Ok((user.username.clone(), stored.password));
            }
        }
        Err("请在网络自助中重新填写账号密码".into())
    }

    async fn prepare_login_network(&mut self, user: &UserIdentity) -> Result<(), String> {
        if self.service_session_is_proven(ServiceId::Usereg) {
            return Ok(());
        }
        let (username, password) = self.login_network_credentials(user)?;
        let captcha = self
            .start_usereg_login_with_options(username.clone(), password, true)
            .await?;
        self.login_services
            .record_network_captcha(username, captcha);
        Ok(())
    }

    /// Takes the already fetched image once. This does no I/O, login, refresh,
    /// or credential export and cannot start a new network login on app resume.
    pub fn take_login_continuation(&mut self) -> Option<CampusLoginContinuationDto> {
        let current = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity);
        if !self.service_session_is_proven(ServiceId::Identity)
            || current.user.as_ref().map(|user| user.username.as_str())
                != self.login_services.owner.as_deref()
            || !self.login_services.remaining.is_empty()
            || self.current_service_second_factor().is_some()
        {
            return None;
        }
        let captcha = self
            .login_services
            .captcha
            .take()
            .filter(|_| self.usereg_login_phase() == "captcha_ready");
        let issues = std::mem::take(&mut self.login_services.issues);
        if captcha.is_none() && issues.is_empty() {
            return None;
        }
        Some(CampusLoginContinuationDto {
            usereg_username: captcha
                .as_ref()
                .and(self.login_services.network_account.clone()),
            usereg_captcha: captcha,
            issues,
        })
    }
}
