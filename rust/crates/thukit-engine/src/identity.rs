//! Data-only models for the unified identity login protocol.
//!
//! The protocol has several deployment-specific values.  This module keeps
//! those values in profiles and enums so that a later client does not turn
//! one observed deployment into a global constant.  It deliberately stores
//! credential field names, never credential values, and contains no password
//! encryption or request code.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityLoginProfile {
    /// The application id belongs to this login entry profile.
    pub app_id: String,
    /// The page route is kept configurable because the host and route are
    /// deployment details rather than identity-wide constants.
    pub login_page_path: String,
    pub login_form: LoginFormProfile,
    pub second_auth: SecondAuthProfile,
    /// The optional trusted-device endpoint is kept separate from the login
    /// form because the two public clients disagree about optional fields.
    pub trusted_device: Option<TrustedDeviceProfile>,
}

impl IdentityLoginProfile {
    pub fn new(
        app_id: impl Into<String>,
        login_page_path: impl Into<String>,
        login_form: LoginFormProfile,
        second_auth: SecondAuthProfile,
    ) -> Self {
        Self {
            app_id: app_id.into(),
            login_page_path: login_page_path.into(),
            login_form,
            second_auth,
            trusted_device: Some(TrustedDeviceProfile::common()),
        }
    }

    /// Replaces the trusted-device profile with an explicitly configured
    /// deployment profile.
    pub fn with_trusted_device(mut self, profile: TrustedDeviceProfile) -> Self {
        self.trusted_device = Some(profile);
        self
    }

    /// Disables saveFinger for a deployment whose profile has not been
    /// verified.
    pub fn without_trusted_device(mut self) -> Self {
        self.trusted_device = None;
        self
    }
}

/// Wire profile for the identity service's saveFinger endpoint.
///
/// The endpoint and the first three fields are present in the recent
/// thu-calendar-sync and thu-info-app implementations.  `single_login_field`
/// is optional because those implementations disagree about sending it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedDeviceProfile {
    pub endpoint_path: String,
    pub fingerprint_field: String,
    pub device_name_field: String,
    pub decision_field: String,
    pub decision_value: String,
    pub single_login_field: Option<String>,
    pub single_login_value: Option<String>,
}

impl TrustedDeviceProfile {
    pub fn new(
        endpoint_path: impl Into<String>,
        fingerprint_field: impl Into<String>,
        device_name_field: impl Into<String>,
        decision_field: impl Into<String>,
        decision_value: impl Into<String>,
    ) -> Self {
        Self {
            endpoint_path: endpoint_path.into(),
            fingerprint_field: fingerprint_field.into(),
            device_name_field: device_name_field.into(),
            decision_field: decision_field.into(),
            decision_value: decision_value.into(),
            single_login_field: None,
            single_login_value: None,
        }
    }

    /// The common field set observed in the two recent reference clients.
    /// The disputed `singleLogin` field is deliberately omitted.
    pub fn common() -> Self {
        Self::new(
            "/b/doubleAuth/personal/saveFinger",
            "fingerprint",
            "deviceName",
            "radioVal",
            "是",
        )
    }

    /// Enables the optional field used by thu-calendar-sync.
    pub fn with_single_login(
        mut self,
        field_name: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        self.single_login_field = Some(field_name.into());
        self.single_login_value = Some(value.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginFormProfile {
    /// The endpoint is separate from the page route and can change by
    /// deployment.
    pub submit_path: String,
    pub encoding: FormEncoding,
    pub fields: LoginFormFields,
}

impl LoginFormProfile {
    pub fn new(
        submit_path: impl Into<String>,
        encoding: FormEncoding,
        fields: LoginFormFields,
    ) -> Self {
        Self {
            submit_path: submit_path.into(),
            encoding,
            fields,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormEncoding {
    /// `application/x-www-form-urlencoded`.
    UrlEncoded,
    /// `multipart/form-data`; the boundary is intentionally left to the
    /// eventual HTTP client.
    Multipart,
    /// A profile-specific media type that has not been standardized here.
    Other(String),
}

impl FormEncoding {
    pub fn content_type(&self) -> Option<&str> {
        match self {
            Self::UrlEncoded => Some("application/x-www-form-urlencoded"),
            Self::Multipart => Some("multipart/form-data"),
            Self::Other(value) => Some(value.as_str()),
        }
    }
}

/// Names of fields in the login form.  These are wire names, not submitted
/// values.  Keeping the password field name is enough for a later adapter to
/// construct a request without allowing this model to retain a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginFormFields {
    pub username_field: String,
    pub password_field: String,
    pub device_name_field: Option<String>,
    pub fingerprint_field: Option<String>,
    pub generated_fingerprint_field: Option<String>,
    pub generated_fingerprint_v3_field: Option<String>,
    pub captcha_field: Option<String>,
    pub single_login_field: Option<String>,
}

impl LoginFormFields {
    /// The field names observed in the common unified-auth login form.  This
    /// is a starting profile; callers can replace any field name or remove an
    /// optional field for a different deployment.
    pub fn common() -> Self {
        Self {
            username_field: String::from("i_user"),
            password_field: String::from("i_pass"),
            device_name_field: Some(String::from("deviceName")),
            fingerprint_field: Some(String::from("fingerPrint")),
            generated_fingerprint_field: Some(String::from("fingerGenPrint")),
            generated_fingerprint_v3_field: Some(String::from("fingerGenPrint3")),
            captcha_field: Some(String::from("i_captcha")),
            single_login_field: Some(String::from("singleLogin")),
        }
    }
}

/// One hidden value copied from the currently fetched identity login form.
///
/// The identity deployment changes these values with the WebVPN/OAuth
/// bootstrap. They are request data rather than static profile configuration.
/// The value stays in Rust and is redacted from diagnostics.
#[derive(Clone, PartialEq, Eq)]
pub struct LoginFormHiddenField {
    name: String,
    value: String,
}

impl LoginFormHiddenField {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Debug for LoginFormHiddenField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LoginFormHiddenField")
            .field("name", &self.name)
            .field("value", &"[redacted]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondAuthProfile {
    pub endpoint_path: String,
    /// Parameter names are configurable because the action and approach
    /// values are not a universal contract across deployments.
    pub method_field: String,
    pub action_field: String,
    /// The verification-code field used by code and TOTP actions.
    pub verification_code_field: String,
    pub available_methods: Vec<SecondAuthMethod>,
    pub actions: SecondAuthActions,
}

impl SecondAuthProfile {
    pub fn new(
        endpoint_path: impl Into<String>,
        method_field: impl Into<String>,
        action_field: impl Into<String>,
        available_methods: Vec<SecondAuthMethod>,
        actions: SecondAuthActions,
    ) -> Self {
        Self {
            endpoint_path: endpoint_path.into(),
            method_field: method_field.into(),
            action_field: action_field.into(),
            verification_code_field: String::from("vericode"),
            available_methods,
            actions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondAuthActions {
    pub find_approaches: Option<SecondAuthAction>,
    pub send_code: Option<SecondAuthAction>,
    pub verify_code: Option<SecondAuthAction>,
    pub verify_totp_code: Option<SecondAuthAction>,
}

impl SecondAuthActions {
    pub fn new(
        find_approaches: Option<SecondAuthAction>,
        send_code: Option<SecondAuthAction>,
        verify_code: Option<SecondAuthAction>,
        verify_totp_code: Option<SecondAuthAction>,
    ) -> Self {
        Self {
            find_approaches,
            send_code,
            verify_code,
            verify_totp_code,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondAuthRequest {
    /// Some actions, such as finding available approaches, may not need a
    /// method value.
    pub method: Option<SecondAuthMethod>,
    pub action: SecondAuthAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecondAuthMethod {
    Wechat,
    Mobile,
    Sms,
    Totp,
    /// Preserve a deployment-specific wire value instead of collapsing it
    /// into one of the known methods.
    Other(String),
}

impl SecondAuthMethod {
    pub fn from_wire(value: &str) -> Self {
        match value {
            "wechat" => Self::Wechat,
            "mobile" => Self::Mobile,
            "sms" => Self::Sms,
            "totp" => Self::Totp,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn wire_value(&self) -> &str {
        match self {
            Self::Wechat => "wechat",
            Self::Mobile => "mobile",
            Self::Sms => "sms",
            Self::Totp => "totp",
            Self::Other(value) => value.as_str(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecondAuthAction {
    FindApproaches,
    SendCode,
    VerifyCode,
    VerifyTotpCode,
    /// The spelling and value of an action are service-profile data.
    Other(String),
}

impl SecondAuthAction {
    pub fn from_wire(value: &str) -> Self {
        match value {
            "FIND_APPROACHES" => Self::FindApproaches,
            "SEND_CODE" => Self::SendCode,
            // Keep the service's `VERITY_*` spelling exactly as observed.
            "VERITY_CODE" => Self::VerifyCode,
            "VERITY_TOTP_CODE" => Self::VerifyTotpCode,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn wire_value(&self) -> &str {
        match self {
            Self::FindApproaches => "FIND_APPROACHES",
            Self::SendCode => "SEND_CODE",
            Self::VerifyCode => "VERITY_CODE",
            Self::VerifyTotpCode => "VERITY_TOTP_CODE",
            Self::Other(value) => value.as_str(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPageParseResult {
    pub sm2_public_key: Option<Sm2PublicKey>,
    pub anchor_ticket: Option<AnchorTicket>,
    /// Absence of an invalidation marker is deliberately not treated as proof
    /// of a valid session.  A later parser can combine this with URL and page
    /// structure checks.
    pub invalidation: InvalidationMarker,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sm2PublicKey {
    /// Usually `sm2publicKey`; retaining the actual field name allows a
    /// profile to report a changed page without losing the raw evidence.
    pub field_name: String,
    pub value: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct AnchorTicket {
    pub href: String,
    /// The ticket is opaque.  An anchor can be present while its ticket is
    /// absent or cannot be extracted, so the result keeps that distinction.
    pub ticket: Option<String>,
}

impl fmt::Debug for AnchorTicket {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AnchorTicket")
            .field("href", &"[redacted]")
            .field("ticket", &"[redacted]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidationMarker {
    pub status: InvalidationStatus,
    pub field_name: Option<String>,
    pub raw_value: Option<String>,
}

impl InvalidationMarker {
    pub fn not_found() -> Self {
        Self {
            status: InvalidationStatus::NotFound,
            field_name: None,
            raw_value: None,
        }
    }

    pub fn marked(field_name: impl Into<String>, raw_value: Option<String>) -> Self {
        Self {
            status: InvalidationStatus::Marked,
            field_name: Some(field_name.into()),
            raw_value,
        }
    }

    pub fn unknown(field_name: Option<String>, raw_value: Option<String>) -> Self {
        Self {
            status: InvalidationStatus::Unknown,
            field_name,
            raw_value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvalidationStatus {
    /// No known invalidation marker was found.  This is not a success claim.
    NotFound,
    /// A marker was found and interpreted as an invalid-session signal.
    Marked,
    /// A candidate marker was found but its meaning is not known to this
    /// profile.
    Unknown,
}
