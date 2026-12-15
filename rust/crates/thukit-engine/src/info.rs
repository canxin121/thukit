//! Request planning and response parsing for the INFO service.
//!
//! INFO is reached through a service-specific portal route.  The route and
//! field names live in [`InfoPortalProfile`] so that a WebVPN deployment
//! detail cannot silently become a cross-service constant.  The roaming URL
//! returned by INFO is intentionally kept opaque: this module neither parses
//! its host mapping nor attempts to reconstruct one from a target host.

use std::fmt;

use reqwest::Url;
use serde_json::Value;
use thiserror::Error;

const DEFAULT_REDIRECT_PATH: &str = "/b/yyfw/vyyfwxx/info/portal_fg/common/onlineAppRedirect";
const DEFAULT_YYFWID_FIELD: &str = "yyfwid";
const DEFAULT_CSRF_FIELD: &str = "_csrf";
const DEFAULT_MACHINE_FIELD: &str = "machine";
const DEFAULT_MACHINE_VALUE: &str = "p";
const DEFAULT_ROAMING_TO_APP_PATH: &str = "/f/info/portal_fg/common/roamingToApp";

/// Errors produced while validating an INFO profile, building its request, or
/// parsing an INFO response.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InfoError {
    #[error("{field} must not be empty")]
    EmptyValue { field: &'static str },

    #[error("{field} contains an invalid control character")]
    InvalidValue { field: &'static str },

    #[error("invalid INFO endpoint path: {path}")]
    InvalidPath { path: String },

    #[error("invalid INFO wire field name: {name}")]
    InvalidFieldName { name: String },

    #[error("INFO response is not valid JSON: {message}")]
    InvalidJson { message: String },

    #[error("INFO response result must be a string when present")]
    ResultNotString,

    #[error("INFO response success must be a boolean when present")]
    SuccessNotBoolean,

    #[error("INFO response indicates that authentication is required")]
    LoginRequired,

    #[error("INFO response result indicates a business failure")]
    ResultFailure,

    #[error("INFO response result indicates a business failure despite a roaming target")]
    ResultFailureWithTarget,

    #[error("INFO response result indicates a business failure with an object envelope")]
    ResultFailureWithObject,

    #[error(
        "INFO response result indicates a business failure with an object lacking a roaming target"
    )]
    ResultFailureWithObjectNoTarget,

    #[error("INFO response result indicates a business failure with a message field")]
    ResultFailureWithMessage,

    #[error("INFO response success flag indicates a business failure")]
    SuccessFlagFailure,

    #[error("INFO response error field indicates a business failure")]
    ErrorFieldFailure,

    #[error("INFO response message indicates a business failure")]
    MessageFailure,

    #[error("INFO service returned a business failure")]
    BusinessFailure,

    #[error("INFO response is missing {field}")]
    MissingField { field: &'static str },

    #[error("INFO response field {field} has the wrong type; expected {expected}")]
    WrongFieldType {
        field: &'static str,
        expected: &'static str,
    },

    #[error("INFO response contains an empty roaming URL")]
    EmptyRoamingUrl,

    #[error("INFO roaming URL contains a control character")]
    InvalidRoamingUrl,
}

/// Placement of the online-app redirect parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoParameterEncoding {
    Query,
    Form,
}

/// A request plan that can be passed to the shared HTTP transport.
///
/// The parameters remain as ordered name/value pairs.  This preserves the
/// wire names and lets `reqwest` perform the final URL/form encoding without
/// duplicating its encoding rules in the profile module.
#[derive(Clone, PartialEq, Eq)]
pub struct InfoPortalRequestPlan {
    pub path: String,
    pub encoding: InfoParameterEncoding,
    pub parameters: Vec<(String, String)>,
}

impl InfoPortalRequestPlan {
    pub fn parameters(&self) -> &[(String, String)] {
        &self.parameters
    }

    pub fn query_parameters(&self) -> Option<&[(String, String)]> {
        (self.encoding == InfoParameterEncoding::Query).then_some(&self.parameters)
    }

    pub fn form_parameters(&self) -> Option<&[(String, String)]> {
        (self.encoding == InfoParameterEncoding::Form).then_some(&self.parameters)
    }
}

impl fmt::Debug for InfoPortalRequestPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InfoPortalRequestPlan")
            .field("path", &self.path)
            .field("encoding", &self.encoding)
            .field("parameters", &RedactedParameters(&self.parameters))
            .finish()
    }
}

/// An INFO profile with deployment-specific route and field names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoPortalProfile {
    pub redirect_path: String,
    pub yyfwid_field: String,
    pub csrf_field: String,
    pub machine_field: String,
    pub machine_value: String,
}

impl Default for InfoPortalProfile {
    fn default() -> Self {
        Self {
            redirect_path: DEFAULT_REDIRECT_PATH.to_owned(),
            yyfwid_field: DEFAULT_YYFWID_FIELD.to_owned(),
            csrf_field: DEFAULT_CSRF_FIELD.to_owned(),
            machine_field: DEFAULT_MACHINE_FIELD.to_owned(),
            machine_value: DEFAULT_MACHINE_VALUE.to_owned(),
        }
    }
}

impl InfoPortalProfile {
    /// Creates a profile using the common INFO wire field names.
    pub fn new(redirect_path: impl Into<String>) -> Result<Self, InfoError> {
        let profile = Self {
            redirect_path: redirect_path.into(),
            ..Self::default()
        };
        profile.validate()?;
        Ok(profile)
    }

    pub fn standard() -> Self {
        Self::default()
    }

    pub fn online_app_redirect_query(
        &self,
        yyfwid: &str,
        csrf: &str,
    ) -> Result<InfoPortalRequestPlan, InfoError> {
        self.build_request(InfoParameterEncoding::Query, yyfwid, csrf)
    }

    pub fn online_app_redirect_form(
        &self,
        yyfwid: &str,
        csrf: &str,
    ) -> Result<InfoPortalRequestPlan, InfoError> {
        self.build_request(InfoParameterEncoding::Form, yyfwid, csrf)
    }

    pub fn parse_online_app_redirect(&self, body: &str) -> Result<InfoPortalResponse, InfoError> {
        let _ = self;
        parse_online_app_redirect(body)
    }

    fn build_request(
        &self,
        encoding: InfoParameterEncoding,
        yyfwid: &str,
        csrf: &str,
    ) -> Result<InfoPortalRequestPlan, InfoError> {
        self.validate()?;
        require_value(yyfwid, "yyfwid")?;
        require_value(csrf, "_csrf")?;

        Ok(InfoPortalRequestPlan {
            path: self.redirect_path.clone(),
            encoding,
            parameters: vec![
                (self.yyfwid_field.clone(), yyfwid.to_owned()),
                (self.csrf_field.clone(), csrf.to_owned()),
                (self.machine_field.clone(), self.machine_value.clone()),
            ],
        })
    }

    fn validate(&self) -> Result<(), InfoError> {
        validate_path(&self.redirect_path)?;
        validate_field_name(&self.yyfwid_field)?;
        validate_field_name(&self.csrf_field)?;
        validate_field_name(&self.machine_field)?;
        require_value(&self.machine_value, "machine")?;
        Ok(())
    }
}

/// A URL returned by INFO, retained without interpreting WebVPN's host
/// mapping.  The one normalization performed here is the HTML entity
/// `&amp;`, which the observed INFO implementation sometimes leaves in its
/// JSON string even though it is a URL separator.
#[derive(Clone, PartialEq, Eq)]
pub struct OpaqueUrl(String);

pub type WebVpnUrl = OpaqueUrl;

impl OpaqueUrl {
    pub fn new(value: impl Into<String>) -> Result<Self, InfoError> {
        let value = normalize_roaming_url(&value.into());
        if value.trim().is_empty() {
            return Err(InfoError::EmptyRoamingUrl);
        }
        if value.chars().any(char::is_control) {
            return Err(InfoError::InvalidRoamingUrl);
        }
        // The value is server-provided and later becomes a navigation target.
        // Keep it opaque to the application, but still require a URL shape
        // that the HTTP handoff can safely reason about.  Deferring this
        // check to the session adapter would let an invalid scheme or userinfo
        // value cross the INFO response boundary first.
        let parsed = Url::parse(&value).map_err(|_| InfoError::InvalidRoamingUrl)?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.fragment().is_some()
            // `url::Url` normalizes an origin-only value to `/`; an opaque
            // roaming target still needs a concrete path beyond that root.
            || parsed.path().is_empty()
            || parsed.path() == "/"
        {
            return Err(InfoError::InvalidRoamingUrl);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for OpaqueUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("OpaqueUrl")
            .field(&"[redacted]")
            .finish()
    }
}

/// The strictly extracted INFO response value.
#[derive(Clone, PartialEq, Eq)]
pub struct InfoPortalResponse {
    pub roaming_url: OpaqueUrl,
    pub is_online: bool,
    pub next_url: Option<String>,
}

impl InfoPortalResponse {
    pub fn roaming_url(&self) -> &OpaqueUrl {
        &self.roaming_url
    }

    pub fn is_online(&self) -> bool {
        self.is_online
    }

    pub fn next_url(&self) -> Option<&str> {
        self.next_url.as_deref()
    }
}

impl fmt::Debug for InfoPortalResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InfoPortalResponse")
            .field("roaming_url", &"[redacted]")
            .field("is_online", &self.is_online)
            .field("next_url", &self.next_url.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

/// Full parsed `onlineAppRedirect` payload, including offline / non-roaming
/// states where `isOnline` is `"no"` and only `nextUrl` may be present.
#[derive(Clone, PartialEq, Eq)]
pub struct OnlineAppRedirectInfo {
    pub is_online: bool,
    pub roaming_url: Option<OpaqueUrl>,
    pub next_url: Option<String>,
}

impl OnlineAppRedirectInfo {
    pub fn is_online(&self) -> bool {
        self.is_online
    }

    pub fn roaming_url(&self) -> Option<&OpaqueUrl> {
        self.roaming_url.as_ref()
    }

    pub fn next_url(&self) -> Option<&str> {
        self.next_url.as_deref()
    }
}

impl fmt::Debug for OnlineAppRedirectInfo {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OnlineAppRedirectInfo")
            .field("is_online", &self.is_online)
            .field(
                "roaming_url",
                &self.roaming_url.as_ref().map(|_| "[redacted]"),
            )
            .field("next_url", &self.next_url.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

/// Extracts `object.roamingurl` (plus `isOnline` and optional `nextUrl`) from an INFO JSON response.
pub fn parse_online_app_redirect(body: &str) -> Result<InfoPortalResponse, InfoError> {
    let json_body = body.trim_start_matches('\u{feff}');
    let root: Value = serde_json::from_str(json_body).map_err(|error| InfoError::InvalidJson {
        message: error.to_string(),
    })?;
    let root = root.as_object().ok_or(InfoError::WrongFieldType {
        field: "root",
        expected: "object",
    })?;

    // The pinned reference reads `object.roamingurl` and ignores the adjacent
    // result, success, error, and message fields.  Keep that wire contract: a
    // valid URL is still only a navigation candidate, and the caller must
    // validate its WebVPN mapping and prove the target with a business read.
    if let Some(object) = root.get("object").and_then(Value::as_object) {
        if let Some(roaming_url) = object.get("roamingurl").and_then(Value::as_str) {
            let is_online = extract_is_online(root, object);
            let next_url = extract_next_url(root, object)?;
            return Ok(InfoPortalResponse {
                roaming_url: OpaqueUrl::new(roaming_url)?,
                is_online,
                next_url,
            });
        }
    }

    if let Some(result) = root.get("result") {
        let result = result.as_str().ok_or(InfoError::ResultNotString)?;
        if !result.eq_ignore_ascii_case("success") {
            return Err(classify_failure(root, result, InfoError::ResultFailure));
        }
    }

    if let Some(success) = root.get("success") {
        match success {
            Value::Bool(true) => {}
            Value::Bool(false) => {
                return Err(classify_failure(
                    root,
                    "success=false",
                    InfoError::SuccessFlagFailure,
                ));
            }
            _ => return Err(InfoError::SuccessNotBoolean),
        }
    }

    if let Some(error) = root.get("error") {
        let is_failure = match error {
            Value::Null | Value::Bool(false) => false,
            Value::Bool(true) => true,
            Value::String(value) => !value.trim().is_empty(),
            _ => true,
        };
        if is_failure {
            return Err(classify_failure(
                root,
                "error",
                InfoError::ErrorFieldFailure,
            ));
        }
    }

    // The portal has also returned `message`/`msg` without a result marker.
    // Do not let a response such as `{message:"未登录", object:{...}}`
    // establish a roaming target, while preserving ordinary success notes.
    for field in ["message", "msg"] {
        let Some(message) = root.get(field).and_then(Value::as_str) else {
            continue;
        };
        if is_login_failure_message(message) {
            return Err(InfoError::LoginRequired);
        }
        if is_business_failure_message(message) {
            return Err(InfoError::MessageFailure);
        }
    }

    let object = root
        .get("object")
        .ok_or(InfoError::MissingField { field: "object" })?
        .as_object()
        .ok_or(InfoError::WrongFieldType {
            field: "object",
            expected: "object",
        })?;
    let roaming_url = object
        .get("roamingurl")
        .ok_or(InfoError::MissingField {
            field: "object.roamingurl",
        })?
        .as_str()
        .ok_or(InfoError::WrongFieldType {
            field: "object.roamingurl",
            expected: "string",
        })?;

    let is_online = extract_is_online(root, object);
    let next_url = extract_next_url(root, object)?;

    Ok(InfoPortalResponse {
        roaming_url: OpaqueUrl::new(roaming_url)?,
        is_online,
        next_url,
    })
}

/// Parses `onlineAppRedirect` into [`OnlineAppRedirectInfo`], preserving
/// `is_online` (`isOnline == "yes"`), optional `roaming_url`, and optional
/// `next_url` even when the app is not online (`isOnline == "no"`).
pub fn parse_online_app_redirect_info(body: &str) -> Result<OnlineAppRedirectInfo, InfoError> {
    let json_body = body.trim_start_matches('\u{feff}');
    let root: Value = serde_json::from_str(json_body).map_err(|error| InfoError::InvalidJson {
        message: error.to_string(),
    })?;
    let root = root.as_object().ok_or(InfoError::WrongFieldType {
        field: "root",
        expected: "object",
    })?;

    if let Some(result) = root.get("result") {
        let result = result.as_str().ok_or(InfoError::ResultNotString)?;
        if !result.eq_ignore_ascii_case("success") {
            return Err(classify_failure(root, result, InfoError::ResultFailure));
        }
    }

    if let Some(success) = root.get("success") {
        match success {
            Value::Bool(true) => {}
            Value::Bool(false) => {
                return Err(classify_failure(
                    root,
                    "success=false",
                    InfoError::SuccessFlagFailure,
                ));
            }
            _ => return Err(InfoError::SuccessNotBoolean),
        }
    }

    if let Some(error) = root.get("error") {
        let is_failure = match error {
            Value::Null | Value::Bool(false) => false,
            Value::Bool(true) => true,
            Value::String(value) => !value.trim().is_empty(),
            _ => true,
        };
        if is_failure {
            return Err(classify_failure(
                root,
                "error",
                InfoError::ErrorFieldFailure,
            ));
        }
    }

    for field in ["message", "msg"] {
        let Some(message) = root.get(field).and_then(Value::as_str) else {
            continue;
        };
        if is_login_failure_message(message) {
            return Err(InfoError::LoginRequired);
        }
        if is_business_failure_message(message) {
            return Err(InfoError::MessageFailure);
        }
    }

    let object = root
        .get("object")
        .ok_or(InfoError::MissingField { field: "object" })?
        .as_object()
        .ok_or(InfoError::WrongFieldType {
            field: "object",
            expected: "object",
        })?;

    let is_online = extract_is_online(root, object);
    let next_url = extract_next_url(root, object)?;
    let roaming_url = match object.get("roamingurl") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) if raw.trim().is_empty() => None,
        Some(Value::String(raw)) => Some(OpaqueUrl::new(raw)?),
        Some(_) => {
            return Err(InfoError::WrongFieldType {
                field: "object.roamingurl",
                expected: "string",
            });
        }
    };

    Ok(OnlineAppRedirectInfo {
        is_online,
        roaming_url,
        next_url,
    })
}

/// Builds the relative `/f/info/portal_fg/common/roamingToApp` path with
/// required `yyfwid` and optional `&bz=` query parameter.
pub fn build_roaming_to_app_path(yyfwid: &str, bz: Option<&str>) -> Result<String, InfoError> {
    require_value(yyfwid, "yyfwid")?;
    let clean_id = yyfwid.trim();
    if clean_id
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, '/' | '\\' | '?' | '#' | '&' | '='))
    {
        return Err(InfoError::InvalidValue { field: "yyfwid" });
    }

    let mut url =
        Url::parse("https://info.invalid").expect("static placeholder origin is valid");
    url.set_path(DEFAULT_ROAMING_TO_APP_PATH);
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("yyfwid", clean_id);
        if let Some(raw_bz) = bz {
            let trimmed = raw_bz.trim();
            if !trimmed.is_empty() {
                if trimmed.chars().any(char::is_control) {
                    return Err(InfoError::InvalidValue { field: "bz" });
                }
                pairs.append_pair("bz", trimmed);
            }
        }
    }
    let query = url.query().unwrap_or_default();
    Ok(format!("{DEFAULT_ROAMING_TO_APP_PATH}?{query}"))
}

pub fn extract_roaming_url(body: &str) -> Result<OpaqueUrl, InfoError> {
    parse_online_app_redirect(body).map(|response| response.roaming_url)
}

fn extract_is_online(
    root: &serde_json::Map<String, Value>,
    object: &serde_json::Map<String, Value>,
) -> bool {
    let raw = object.get("isOnline").or_else(|| root.get("isOnline"));
    match raw {
        Some(Value::String(value)) => value.trim().eq_ignore_ascii_case("yes"),
        Some(Value::Bool(flag)) => *flag,
        _ => false,
    }
}

fn extract_next_url(
    root: &serde_json::Map<String, Value>,
    object: &serde_json::Map<String, Value>,
) -> Result<Option<String>, InfoError> {
    let keys = ["nextUrl", "nexturl", "next_url"];
    let raw = keys
        .iter()
        .find_map(|key| object.get(*key))
        .or_else(|| keys.iter().find_map(|key| root.get(*key)));
    match raw {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            let normalized = normalize_roaming_url(value).trim().to_owned();
            if normalized.is_empty() {
                return Ok(None);
            }
            if normalized.chars().any(char::is_control) {
                return Err(InfoError::InvalidRoamingUrl);
            }
            Ok(Some(normalized))
        }
        Some(_) => Err(InfoError::WrongFieldType {
            field: "object.nextUrl",
            expected: "string",
        }),
    }
}

fn classify_failure(
    root: &serde_json::Map<String, Value>,
    fallback: &str,
    business_failure: InfoError,
) -> InfoError {
    let has_login_message = ["msg", "message", "error"].iter().any(|field| {
        root.get(*field)
            .and_then(Value::as_str)
            .is_some_and(is_login_failure_message)
    });
    if has_login_message || is_login_failure_message(fallback) {
        InfoError::LoginRequired
    } else if matches!(business_failure, InfoError::ResultFailure) {
        if has_roaming_target(root) {
            InfoError::ResultFailureWithTarget
        } else if object_has_no_roaming_target(root) {
            InfoError::ResultFailureWithObjectNoTarget
        } else if root.contains_key("object") {
            // Keep the envelope shape as a fixed diagnostic only. The object
            // is never treated as a success target after a failed result.
            InfoError::ResultFailureWithObject
        } else if has_message_field(root) {
            InfoError::ResultFailureWithMessage
        } else {
            business_failure
        }
    } else {
        business_failure
    }
}

fn has_message_field(root: &serde_json::Map<String, Value>) -> bool {
    ["msg", "message"]
        .iter()
        .any(|field| root.contains_key(*field))
}

fn object_has_no_roaming_target(root: &serde_json::Map<String, Value>) -> bool {
    let Some(Value::Object(object)) = root.get("object") else {
        return false;
    };
    match object.get("roamingurl") {
        None => true,
        Some(Value::String(value)) => value.trim().is_empty(),
        Some(_) => true,
    }
}

fn has_roaming_target(root: &serde_json::Map<String, Value>) -> bool {
    root.get("object")
        .and_then(Value::as_object)
        .and_then(|object| object.get("roamingurl"))
        .and_then(Value::as_str)
        .is_some_and(|value| !value.trim().is_empty())
}

pub(crate) fn is_login_failure_message(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    if [
        "login success",
        "authenticated",
        "登录成功",
        "认证成功",
        "会话有效",
    ]
    .iter()
    .any(|marker| value == *marker)
        || value == "logged in"
    {
        return false;
    }
    [
        "not logged in",
        "unauthenticated",
        "login required",
        "authentication required",
        "please login",
        "please log in",
        "login timeout",
        "login failed",
        "authentication failed",
        "session expired",
        "session invalid",
        "unauthorized",
        "未登录",
        "请登录",
        "请先登录",
        "请重新登录",
        "需要登录",
        "登录失效",
        "登录超时",
        "登录失败",
        "未认证",
        "认证过期",
        "认证失效",
        "认证失败",
        "会话过期",
        "会话已过期",
        "会话失效",
        "会话已失效",
        "会话超时",
    ]
    .iter()
    .any(|marker| value.contains(marker))
}

fn is_business_failure_message(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    if value.is_empty()
        || [
            "success",
            "successful",
            "ok",
            "done",
            "completed",
            "成功",
            "完成",
            "正常",
        ]
        .iter()
        .any(|marker| value == *marker)
    {
        return false;
    }
    [
        "error",
        "failed",
        "failure",
        "fail",
        "forbidden",
        "denied",
        "invalid",
        "bad request",
        "错误",
        "失败",
        "异常",
        "拒绝",
        "禁止",
    ]
    .iter()
    .any(|marker| value.contains(marker))
}

fn require_value(value: &str, field: &'static str) -> Result<(), InfoError> {
    if value.trim().is_empty() {
        return Err(InfoError::EmptyValue { field });
    }
    if value.chars().any(char::is_control) {
        return Err(InfoError::InvalidValue { field });
    }
    Ok(())
}

fn validate_path(path: &str) -> Result<(), InfoError> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['?', '#'])
        || path.contains("..")
        || path.contains("://")
        || path.contains('\\')
        || invalid_percent_encoding(path)
        || path_contains_encoded_escape(path)
        || path.chars().any(char::is_control)
    {
        return Err(InfoError::InvalidPath {
            path: path.to_owned(),
        });
    }
    Ok(())
}

fn invalid_percent_encoding(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.iter().enumerate().any(|(index, byte)| {
        *byte == b'%'
            && (index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit())
    })
}

fn path_contains_encoded_escape(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.windows(3).any(|window| {
        window[0] == b'%'
            && hex_value(window[1])
                .zip(hex_value(window[2]))
                .is_some_and(|(high, low)| {
                    matches!((high << 4) | low, b'.' | b'/' | b'\\' | 0x00..=0x1f | 0x7f)
                })
    })
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn validate_field_name(name: &str) -> Result<(), InfoError> {
    if name.trim().is_empty()
        || name
            .chars()
            .any(|character| character.is_control() || matches!(character, '&' | '=' | '?' | '#'))
    {
        return Err(InfoError::InvalidFieldName {
            name: name.to_owned(),
        });
    }
    Ok(())
}

fn normalize_roaming_url(value: &str) -> String {
    value.replace("&amp;", "&")
}

struct RedactedParameters<'a>(&'a [(String, String)]);

impl fmt::Debug for RedactedParameters<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_list()
            .entries(self.0.iter().map(|(name, _value)| DebugParameter { name }))
            .finish()
    }
}

struct DebugParameter<'a> {
    name: &'a str,
}

impl fmt::Debug for DebugParameter<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Parameter")
            .field("name", &self.name)
            .field("value", &"[redacted]")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_online_app_redirect_extracts_is_online_roaming_and_next_url() {
        let body = r#"{
            "result": "success",
            "object": {
                "isOnline": "yes",
                "roamingurl": "https://webvpn.tsinghua.edu.cn/https/abc/app?a=1&amp;b=2",
                "nextUrl": "https://learn.tsinghua.edu.cn/f/wlxt/index?x=1&amp;y=2"
            }
        }"#;
        let parsed = parse_online_app_redirect(body).expect("online redirect should parse");
        assert!(parsed.is_online());
        assert_eq!(
            parsed.roaming_url().as_str(),
            "https://webvpn.tsinghua.edu.cn/https/abc/app?a=1&b=2"
        );
        assert_eq!(
            parsed.next_url(),
            Some("https://learn.tsinghua.edu.cn/f/wlxt/index?x=1&y=2")
        );
    }

    #[test]
    fn parse_online_app_redirect_marks_non_yes_as_offline() {
        let body = r#"{
            "result": "success",
            "object": {
                "isOnline": "no",
                "roamingurl": "https://webvpn.tsinghua.edu.cn/https/abc/app/path"
            }
        }"#;
        let parsed = parse_online_app_redirect(body).expect("redirect with isOnline=no");
        assert!(!parsed.is_online());
        assert_eq!(parsed.next_url(), None);
    }

    #[test]
    fn parse_online_app_redirect_info_handles_offline_with_next_url_only() {
        let body = r#"{
            "result": "success",
            "object": {
                "isOnline": "no",
                "roamingurl": "",
                "nextUrl": "https://info.tsinghua.edu.cn/f/info/portal_fg/teacher/yyfwxxappinfo?yyfwid=123"
            }
        }"#;
        let info = parse_online_app_redirect_info(body).expect("offline redirect info");
        assert!(!info.is_online());
        assert!(info.roaming_url().is_none());
        assert_eq!(
            info.next_url(),
            Some("https://info.tsinghua.edu.cn/f/info/portal_fg/teacher/yyfwxxappinfo?yyfwid=123")
        );
    }

    #[test]
    fn parse_online_app_redirect_info_rejects_login_and_business_failures() {
        let login_err = r#"{"result":"error","msg":"请先登录"}"#;
        assert_eq!(
            parse_online_app_redirect_info(login_err),
            Err(InfoError::LoginRequired)
        );

        let biz_err = r#"{"result":"error","msg":"应用已下线"}"#;
        assert_eq!(
            parse_online_app_redirect_info(biz_err),
            Err(InfoError::ResultFailureWithMessage)
        );
    }

    #[test]
    fn build_roaming_to_app_path_supports_optional_bz() {
        assert_eq!(
            build_roaming_to_app_path("APP_01", None).expect("without bz"),
            "/f/info/portal_fg/common/roamingToApp?yyfwid=APP_01"
        );
        assert_eq!(
            build_roaming_to_app_path("APP_01", Some("   ")).expect("blank bz omitted"),
            "/f/info/portal_fg/common/roamingToApp?yyfwid=APP_01"
        );
        assert_eq!(
            build_roaming_to_app_path("APP_01", Some("source=home&tab=1")).expect("with bz"),
            "/f/info/portal_fg/common/roamingToApp?yyfwid=APP_01&bz=source%3Dhome%26tab%3D1"
        );
        assert!(matches!(
            build_roaming_to_app_path("", None),
            Err(InfoError::EmptyValue { field: "yyfwid" })
        ));
        assert!(matches!(
            build_roaming_to_app_path("APP_01", Some("bad\nval")),
            Err(InfoError::InvalidValue { field: "bz" })
        ));
    }
}
