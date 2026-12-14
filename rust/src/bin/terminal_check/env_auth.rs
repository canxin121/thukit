//! Environment-supplied credentials for thukit-check.
//! Account and password are read once from environment variables before any
//! runtime threads start; only MFA / captcha challenges prompt interactively.
use zeroize::Zeroizing;

pub(super) const USERNAME_VARIABLE: &str = "THUKIT_USERNAME";
pub(super) const PASSWORD_VARIABLE: &str = "THUKIT_PASSWORD";
pub(super) const LEGACY_USERNAME_VARIABLE: &str = "THYOU_USERNAME";
pub(super) const LEGACY_PASSWORD_VARIABLE: &str = "THYOU_PASSWORD";
pub(super) const USEREG_USERNAME_VARIABLE: &str = "THUKIT_USEREG_USERNAME";
pub(super) const USEREG_PASSWORD_VARIABLE: &str = "THUKIT_USEREG_PASSWORD";

pub(super) struct EnvironmentCredentials {
    username: Zeroizing<String>,
    password: Zeroizing<String>,
    usereg_username: Zeroizing<String>,
    usereg_password: Zeroizing<String>,
}

fn validate_pair(username: &str, password: &str) -> Result<(), &'static str> {
    if username.trim().is_empty()
        || username.len() > 128
        || username.chars().any(char::is_control)
        || password.is_empty()
        || password.len() > 4096
        || password.contains(['\n', '\r', '\0'])
    {
        return Err("environment_credentials_invalid");
    }
    Ok(())
}

impl EnvironmentCredentials {
    pub(super) fn new(
        username: String,
        password: String,
        usereg_username: Option<String>,
        usereg_password: Option<String>,
    ) -> Result<Self, &'static str> {
        let username = Zeroizing::new(username);
        let password = Zeroizing::new(password);
        validate_pair(&username, &password)?;

        let usereg_username =
            Zeroizing::new(usereg_username.unwrap_or_else(|| username.to_string()));
        let usereg_password =
            Zeroizing::new(usereg_password.unwrap_or_else(|| password.to_string()));
        validate_pair(&usereg_username, &usereg_password)?;

        Ok(Self {
            username,
            password,
            usereg_username,
            usereg_password,
        })
    }

    pub(super) fn empty() -> Self {
        Self {
            username: Zeroizing::new(String::new()),
            password: Zeroizing::new(String::new()),
            usereg_username: Zeroizing::new(String::new()),
            usereg_password: Zeroizing::new(String::new()),
        }
    }

    /// The caller must be the synchronous entry point, before runtime/logger
    /// threads or other environment readers exist. Never call from a test thread.
    pub(super) unsafe fn take_from_process() -> Result<Self, &'static str> {
        let username = std::env::var(USERNAME_VARIABLE)
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| {
                std::env::var(LEGACY_USERNAME_VARIABLE)
                    .ok()
                    .filter(|v| !v.is_empty())
            });
        let password = std::env::var(PASSWORD_VARIABLE)
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| {
                std::env::var(LEGACY_PASSWORD_VARIABLE)
                    .ok()
                    .filter(|v| !v.is_empty())
            });
        let usereg_username = std::env::var(USEREG_USERNAME_VARIABLE)
            .ok()
            .filter(|v| !v.is_empty());
        let usereg_password = std::env::var(USEREG_PASSWORD_VARIABLE)
            .ok()
            .filter(|v| !v.is_empty());

        // SAFETY: single-threaded early process startup.
        unsafe {
            std::env::remove_var(USERNAME_VARIABLE);
            std::env::remove_var(PASSWORD_VARIABLE);
            std::env::remove_var(LEGACY_USERNAME_VARIABLE);
            std::env::remove_var(LEGACY_PASSWORD_VARIABLE);
            std::env::remove_var(USEREG_USERNAME_VARIABLE);
            std::env::remove_var(USEREG_PASSWORD_VARIABLE);
        }

        match (username, password) {
            (Some(username), Some(password)) => {
                Self::new(username, password, usereg_username, usereg_password)
            }
            (username, password) => {
                drop(username.map(Zeroizing::new));
                drop(password.map(Zeroizing::new));
                drop(usereg_username.map(Zeroizing::new));
                drop(usereg_password.map(Zeroizing::new));
                Err("environment_credentials_missing")
            }
        }
    }

    /// Returns `Some(...)` when the prompt asks for a credential supplied via
    /// environment variables, or `None` when the prompt requires interactive
    /// terminal input (such as an MFA or image captcha code).
    pub(super) fn secret(&self, label: &'static str) -> Option<Result<String, String>> {
        let value = match label {
            "校园账号（不回显）：" => &self.username,
            "校园密码（不回显）：" => &self.password,
            "当前校园账号密码（仅用于这次校园卡认证，不回显；留空取消）：" => {
                &self.password
            }
            "网络自助账号（可与统一认证不同，不回显）：" => &self.usereg_username,
            "网络自助密码（不回显）：" => &self.usereg_password,
            _ => return None,
        };
        Some(Ok(value.to_string()))
    }
}
