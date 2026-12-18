//! Write adapter for Tsinghua Student Mail (`清华大学电子邮件系统`, `https://mails.tsinghua.edu.cn/`)
//! targeting the Coremail XT5 JSON-RPC API.
//!
//! This module pairs with [`crate::mail_read`], sharing its origin
//! (`MAIL_BASE_URL`), `sid` query parameter, `Content-Type: text/x-json; charset=UTF-8`,
//! Coremail JSON envelope (`code == "S_OK"` / `FA_INVALID_SESSION`), and
//! [`CampusHttpTransport`].
//!
//! Every mutating request is dispatched exactly once via
//! [`CampusHttpTransport::execute_once_exclusive`] so an unconfirmed send,
//! draft save, move, flag change, or deletion is never silently retried.
//!
//! ## Endpoints (`POST /coremail/s/json?sid={sid}&func={func}`)
//!
//! * `func=mbox:compose` (`action: "deliver"`) — [`MailWriteAdapter::compose_and_send`]
//! * `func=mbox:compose` (`action: "save"`) — [`MailWriteAdapter::save_draft`]
//! * `func=mbox:updateMessageInfos` (`flags.read`) — [`MailWriteAdapter::mark_read`]
//! * `func=mbox:updateMessageInfos` (`flags.flagged`) — [`MailWriteAdapter::mark_flagged`]
//! * `func=mbox:updateMessageInfos` (`fid`) — [`MailWriteAdapter::move_messages`]
//! * `func=mbox:deleteMessages` / move to trash (`fid = 4`) — [`MailWriteAdapter::delete_messages`]

use std::fmt;

use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, CONTENT_TYPE, HeaderValue, LOCATION, REFERER},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::{
    mail_read::{MAIL_BASE_URL, MAIL_ENTRY_PATH, MAIL_JSON_RPC_PATH},
    telemetry::timing::read_text,
    transport::{CampusHttpTransport, TransportError},
};

/// Coremail JSON-RPC `func` for composing/sending or saving a draft.
pub const FUNC_COMPOSE: &str = "mbox:compose";
/// Coremail JSON-RPC `func` for updating message flags or moving messages between folders.
pub const FUNC_UPDATE_MESSAGE_INFOS: &str = "mbox:updateMessageInfos";
/// Coremail JSON-RPC `func` for permanently deleting messages.
pub const FUNC_DELETE_MESSAGES: &str = "mbox:deleteMessages";

/// Standard Coremail XT5 Trash folder ID (`已删除`).
pub const MAIL_TRASH_FOLDER_ID: i64 = 4;

const COREMAIL_CODE_OK: &str = "S_OK";
const COREMAIL_CODE_INVALID_SESSION: &str = "FA_INVALID_SESSION";
const COREMAIL_JSON_CONTENT_TYPE: &str = "text/x-json; charset=UTF-8";
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_BATCH_IDS: usize = 500;
const MAX_SUBJECT_BYTES: usize = 4096;
const MAX_CONTENT_BYTES: usize = 2 * 1024 * 1024;

/// Request payload for composing and sending an email or saving a draft.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MailComposeRequest {
    /// Optional sender mailbox address (`attrs.account`).
    pub account: Option<String>,
    /// Primary recipients (`attrs.to`).
    pub to: Vec<String>,
    /// Carbon-copy recipients (`attrs.cc`).
    pub cc: Vec<String>,
    /// Blind carbon-copy recipients (`attrs.bcc`).
    pub bcc: Vec<String>,
    /// Message subject (`attrs.subject`).
    pub subject: String,
    /// Message body (`attrs.content`).
    pub content: String,
    /// Whether `content` is HTML (`attrs.isHtml`).
    pub is_html: bool,
    /// Optional existing draft message ID when updating a saved draft.
    pub draft_id: Option<String>,
}

impl fmt::Debug for MailComposeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailComposeRequest")
            .field("has_account", &self.account.is_some())
            .field("to_count", &self.to.len())
            .field("cc_count", &self.cc.len())
            .field("bcc_count", &self.bcc.len())
            .field("subject_len", &self.subject.len())
            .field("content_len", &self.content.len())
            .field("is_html", &self.is_html)
            .field("has_draft_id", &self.draft_id.is_some())
            .finish()
    }
}

/// Result returned by [`MailWriteAdapter::compose_and_send`] and [`MailWriteAdapter::save_draft`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailComposeResult {
    /// Coremail message ID returned in `var` (when `returnInfo: true`).
    pub mid: Option<String>,
    /// Action executed (`"deliver"` or `"save"`).
    pub action: String,
    /// `true` for delivered mail, `false` for saved draft.
    pub sent: bool,
}

/// Result returned by batch message flag, move, and delete operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailMutationResult {
    pub operation: String,
    pub affected_ids: Vec<String>,
    pub target_folder_id: Option<i64>,
}

/// Errors returned by [`MailWriteAdapter`] and its validators/parsers.
#[derive(Debug, Error)]
pub enum MailWriteError {
    #[error("invalid mail base URL: {0}")]
    InvalidBaseUrl(String),

    #[error("Coremail session ID (sid) is missing or empty")]
    MissingSessionId,

    #[error("invalid mail write input: {0}")]
    InvalidInput(&'static str),

    #[error("Coremail session is invalid or expired")]
    SessionExpired,

    #[error("Coremail redirected to an unexpected origin")]
    UnexpectedOrigin,

    #[error("Coremail HTTP write request failed: {0}")]
    Transport(#[from] TransportError),

    #[error("Coremail returned unexpected HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("Coremail API error ({code}): {summary}")]
    ApiError { code: String, summary: String },

    #[error("Coremail write response could not be parsed: {0}")]
    Parse(String),

    #[error("Coremail write response exceeded size limit or was not JSON")]
    UnexpectedResponse,
}

/// Single-dispatch write HTTP adapter for Tsinghua Student Mail (Coremail XT5).
#[derive(Clone)]
pub struct MailWriteAdapter {
    transport: CampusHttpTransport,
    base_url: Url,
    sid: String,
}

impl fmt::Debug for MailWriteAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailWriteAdapter")
            .field("base_url", &self.base_url.as_str())
            .field("sid", &"<redacted>")
            .finish()
    }
}

impl MailWriteAdapter {
    /// Creates a write adapter targeting `https://mails.tsinghua.edu.cn` with an active Coremail `sid`.
    pub fn new(
        transport: CampusHttpTransport,
        sid: impl Into<String>,
    ) -> Result<Self, MailWriteError> {
        let base_url = Url::parse(MAIL_BASE_URL)
            .map_err(|err| MailWriteError::InvalidBaseUrl(err.to_string()))?;
        Self::with_base_url(transport, base_url, sid)
    }

    /// Creates a write adapter targeting a custom origin (for tests or proxy setups).
    pub fn with_base_url(
        transport: CampusHttpTransport,
        base_url: Url,
        sid: impl Into<String>,
    ) -> Result<Self, MailWriteError> {
        if !matches!(base_url.scheme(), "http" | "https") || base_url.host_str().is_none() {
            return Err(MailWriteError::InvalidBaseUrl(
                base_url.as_str().to_owned(),
            ));
        }
        let sid = sid.into().trim().to_owned();
        if sid.is_empty() || sid.bytes().any(|b| b.is_ascii_control()) {
            return Err(MailWriteError::MissingSessionId);
        }
        Ok(Self {
            transport,
            base_url,
            sid,
        })
    }

    /// Returns the configured base origin URL.
    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// Returns the current Coremail session ID (`sid`).
    pub fn sid(&self) -> &str {
        &self.sid
    }

    /// Replaces the active Coremail session ID (`sid`).
    pub fn set_sid(&mut self, sid: impl Into<String>) -> Result<(), MailWriteError> {
        let sid = sid.into().trim().to_owned();
        if sid.is_empty() || sid.bytes().any(|b| b.is_ascii_control()) {
            return Err(MailWriteError::MissingSessionId);
        }
        self.sid = sid;
        Ok(())
    }

    /// Returns a reference to the underlying shared transport.
    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Composes and delivers an email (`func=mbox:compose`, `action: "deliver"`, `returnInfo: true`).
    pub async fn compose_and_send(
        &self,
        req: &MailComposeRequest,
    ) -> Result<MailComposeResult, MailWriteError> {
        let request = self.build_compose_and_send_request(req)?;
        let body = self.dispatch_exclusive(request).await?;
        parse_compose_response(&body, "deliver")
    }

    /// Saves a draft email (`func=mbox:compose`, `action: "save"`, `returnInfo: true`).
    pub async fn save_draft(
        &self,
        req: &MailComposeRequest,
    ) -> Result<MailComposeResult, MailWriteError> {
        let request = self.build_save_draft_request(req)?;
        let body = self.dispatch_exclusive(request).await?;
        parse_compose_response(&body, "save")
    }

    /// Marks one or more messages read or unread (`func=mbox:updateMessageInfos`, `flags.read`).
    pub async fn mark_read(
        &self,
        mids: &[String],
        read: bool,
    ) -> Result<MailMutationResult, MailWriteError> {
        let normalized = validate_mids(mids)?;
        let request = self.build_mark_read_request(&normalized, read)?;
        let body = self.dispatch_exclusive(request).await?;
        classify_coremail_write_response(&body)?;
        Ok(MailMutationResult {
            operation: if read {
                String::from("mark_read")
            } else {
                String::from("mark_unread")
            },
            affected_ids: normalized,
            target_folder_id: None,
        })
    }

    /// Marks one or more messages flagged or unflagged (`func=mbox:updateMessageInfos`, `flags.flagged`).
    pub async fn mark_flagged(
        &self,
        mids: &[String],
        flagged: bool,
    ) -> Result<MailMutationResult, MailWriteError> {
        let normalized = validate_mids(mids)?;
        let request = self.build_mark_flagged_request(&normalized, flagged)?;
        let body = self.dispatch_exclusive(request).await?;
        classify_coremail_write_response(&body)?;
        Ok(MailMutationResult {
            operation: if flagged {
                String::from("mark_flagged")
            } else {
                String::from("mark_unflagged")
            },
            affected_ids: normalized,
            target_folder_id: None,
        })
    }

    /// Moves one or more messages to `target_fid` (`func=mbox:updateMessageInfos`, `fid`).
    pub async fn move_messages(
        &self,
        mids: &[String],
        target_fid: i64,
    ) -> Result<MailMutationResult, MailWriteError> {
        let normalized = validate_mids(mids)?;
        let request = self.build_move_messages_request(&normalized, target_fid)?;
        let body = self.dispatch_exclusive(request).await?;
        classify_coremail_write_response(&body)?;
        Ok(MailMutationResult {
            operation: String::from("move_messages"),
            affected_ids: normalized,
            target_folder_id: Some(target_fid),
        })
    }

    /// Deletes one or more messages permanently (`func=mbox:deleteMessages`) or moves them to Trash (`fid = 4`).
    pub async fn delete_messages(
        &self,
        mids: &[String],
        permanent: bool,
    ) -> Result<MailMutationResult, MailWriteError> {
        let normalized = validate_mids(mids)?;
        let request = self.build_delete_messages_request(&normalized, permanent)?;
        let body = self.dispatch_exclusive(request).await?;
        classify_coremail_write_response(&body)?;
        Ok(MailMutationResult {
            operation: if permanent {
                String::from("delete_permanent")
            } else {
                String::from("move_to_trash")
            },
            affected_ids: normalized,
            target_folder_id: (!permanent).then_some(MAIL_TRASH_FOLDER_ID),
        })
    }

    /// Builds the `POST /coremail/s/json?sid=...&func=mbox:compose` (`action: "deliver"`) request.
    pub fn build_compose_and_send_request(
        &self,
        req: &MailComposeRequest,
    ) -> Result<reqwest::Request, MailWriteError> {
        let payload = build_compose_payload(req, "deliver", true)?;
        self.build_rpc_post(FUNC_COMPOSE, &payload)
    }

    /// Builds the `POST /coremail/s/json?sid=...&func=mbox:compose` (`action: "save"`) request.
    pub fn build_save_draft_request(
        &self,
        req: &MailComposeRequest,
    ) -> Result<reqwest::Request, MailWriteError> {
        let payload = build_compose_payload(req, "save", false)?;
        self.build_rpc_post(FUNC_COMPOSE, &payload)
    }

    /// Builds the `POST /coremail/s/json?sid=...&func=mbox:updateMessageInfos` read-flag request.
    pub fn build_mark_read_request(
        &self,
        mids: &[String],
        read: bool,
    ) -> Result<reqwest::Request, MailWriteError> {
        let payload = build_mark_read_payload(mids, read)?;
        self.build_rpc_post(FUNC_UPDATE_MESSAGE_INFOS, &payload)
    }

    /// Builds the `POST /coremail/s/json?sid=...&func=mbox:updateMessageInfos` flagged-status request.
    pub fn build_mark_flagged_request(
        &self,
        mids: &[String],
        flagged: bool,
    ) -> Result<reqwest::Request, MailWriteError> {
        let payload = build_mark_flagged_payload(mids, flagged)?;
        self.build_rpc_post(FUNC_UPDATE_MESSAGE_INFOS, &payload)
    }

    /// Builds the `POST /coremail/s/json?sid=...&func=mbox:updateMessageInfos` move-folder request.
    pub fn build_move_messages_request(
        &self,
        mids: &[String],
        target_fid: i64,
    ) -> Result<reqwest::Request, MailWriteError> {
        let payload = build_move_messages_payload(mids, target_fid)?;
        self.build_rpc_post(FUNC_UPDATE_MESSAGE_INFOS, &payload)
    }

    /// Builds the delete request (`func=mbox:deleteMessages` if `permanent`, else `func=mbox:updateMessageInfos` with `fid = 4`).
    pub fn build_delete_messages_request(
        &self,
        mids: &[String],
        permanent: bool,
    ) -> Result<reqwest::Request, MailWriteError> {
        if permanent {
            let payload = build_delete_messages_payload(mids)?;
            self.build_rpc_post(FUNC_DELETE_MESSAGES, &payload)
        } else {
            let payload = build_move_messages_payload(mids, MAIL_TRASH_FOLDER_ID)?;
            self.build_rpc_post(FUNC_UPDATE_MESSAGE_INFOS, &payload)
        }
    }

    fn join_path(&self, path: &str) -> Result<Url, MailWriteError> {
        let mut base = self.base_url.clone();
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        base.join(path.trim_start_matches('/'))
            .map_err(|err| MailWriteError::InvalidBaseUrl(err.to_string()))
    }

    fn rpc_url(&self, func: &str) -> Result<Url, MailWriteError> {
        let mut url = self.join_path(MAIL_JSON_RPC_PATH)?;
        url.query_pairs_mut()
            .append_pair("sid", &self.sid)
            .append_pair("func", func);
        Ok(url)
    }

    fn build_rpc_post(
        &self,
        func: &str,
        payload: &Value,
    ) -> Result<reqwest::Request, MailWriteError> {
        let url = self.rpc_url(func)?;
        let mut referer = self.join_path(MAIL_ENTRY_PATH)?;
        referer.query_pairs_mut().append_pair("sid", &self.sid);
        let referer_header = HeaderValue::from_str(referer.as_str())
            .map_err(|err| MailWriteError::InvalidBaseUrl(err.to_string()))?;
        let origin_str = self.base_url.origin().ascii_serialization();
        let origin_header = HeaderValue::from_str(&origin_str)
            .map_err(|err| MailWriteError::InvalidBaseUrl(err.to_string()))?;
        let serialized = serde_json::to_string(payload)
            .map_err(|err| MailWriteError::Parse(err.to_string()))?;

        self.transport
            .client()
            .post(url)
            .header(ACCEPT, "text/x-json, application/json, */*")
            .header(CONTENT_TYPE, COREMAIL_JSON_CONTENT_TYPE)
            .header(reqwest::header::ORIGIN, origin_header)
            .header(REFERER, referer_header)
            .header("X-Requested-With", "XMLHttpRequest")
            .body(serialized)
            .build()
            .map_err(|err| MailWriteError::Transport(TransportError::Request(err)))
    }

    async fn dispatch_exclusive(
        &self,
        request: reqwest::Request,
    ) -> Result<String, MailWriteError> {
        let response = self
            .transport
            .execute_once_exclusive(self.transport.client(), request)
            .await
            .map_err(|err| MailWriteError::Transport(TransportError::Request(err)))?;

        let status = response.status();
        let final_url = response.url().clone();

        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| final_url.join(v).ok());

        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || looks_like_login_url(&final_url)
            || location.as_ref().is_some_and(looks_like_login_url)
        {
            return Err(MailWriteError::SessionExpired);
        }

        if !same_origin(&self.base_url, &final_url) {
            return Err(MailWriteError::UnexpectedOrigin);
        }

        let body = read_text(response)
            .await
            .map_err(|err| MailWriteError::Transport(TransportError::Decode(err)))?;

        if body.len() > MAX_BODY_BYTES {
            return Err(MailWriteError::UnexpectedResponse);
        }
        if looks_like_html(&body) {
            return Err(MailWriteError::SessionExpired);
        }

        // Coremail returns HTTP 202 with `{"code":"FA_INVALID_SESSION"}` on expired sessions,
        // so both 200 and 202 are passed through to the JSON envelope checker.
        if status != StatusCode::OK && status != StatusCode::ACCEPTED {
            return Err(MailWriteError::HttpStatus { status });
        }

        Ok(body)
    }
}

/// Builds and validates the JSON payload for `func=mbox:compose`.
pub fn build_compose_payload(
    req: &MailComposeRequest,
    action: &str,
    require_recipient: bool,
) -> Result<Value, MailWriteError> {
    if !matches!(action, "deliver" | "save") {
        return Err(MailWriteError::InvalidInput(
            "compose action must be 'deliver' or 'save'",
        ));
    }

    let to = validate_address_list(&req.to)?;
    let cc = validate_address_list(&req.cc)?;
    let bcc = validate_address_list(&req.bcc)?;

    if require_recipient && to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return Err(MailWriteError::InvalidInput(
            "at least one recipient (to, cc, or bcc) is required to send",
        ));
    }

    if let Some(account) = &req.account {
        validate_email_address(account)?;
    }

    if req.subject.len() > MAX_SUBJECT_BYTES
        || req.subject.bytes().any(|b| b == b'\r' || b == b'\n' || b == b'\0')
    {
        return Err(MailWriteError::InvalidInput(
            "subject must not contain line breaks or null bytes and must be <= 4096 bytes",
        ));
    }

    if req.content.len() > MAX_CONTENT_BYTES {
        return Err(MailWriteError::InvalidInput(
            "content exceeds maximum size limit",
        ));
    }

    if !require_recipient
        && to.is_empty()
        && cc.is_empty()
        && bcc.is_empty()
        && req.subject.trim().is_empty()
        && req.content.trim().is_empty()
    {
        return Err(MailWriteError::InvalidInput(
            "draft must have at least one recipient, subject, or content",
        ));
    }

    let mut attrs = Map::new();
    if let Some(account) = &req.account {
        attrs.insert(
            String::from("account"),
            Value::String(account.trim().to_owned()),
        );
    }
    attrs.insert(String::from("to"), json!(to));
    attrs.insert(String::from("cc"), json!(cc));
    attrs.insert(String::from("bcc"), json!(bcc));
    attrs.insert(String::from("subject"), Value::String(req.subject.clone()));
    attrs.insert(String::from("content"), Value::String(req.content.clone()));
    attrs.insert(String::from("isHtml"), Value::Bool(req.is_html));

    let mut root = Map::new();
    if let Some(draft_id) = &req.draft_id {
        let cleaned = validate_mid(draft_id)?;
        root.insert(String::from("id"), Value::String(cleaned.to_owned()));
    }
    root.insert(String::from("attrs"), Value::Object(attrs));
    root.insert(String::from("action"), Value::String(action.to_owned()));
    root.insert(String::from("returnInfo"), Value::Bool(true));

    Ok(Value::Object(root))
}

/// Builds and validates the JSON payload for `mark_read` (`func=mbox:updateMessageInfos`).
pub fn build_mark_read_payload(mids: &[String], read: bool) -> Result<Value, MailWriteError> {
    let normalized = validate_mids(mids)?;
    Ok(json!({
        "ids": normalized,
        "attrs": {
            "flags": {
                "read": read,
            }
        }
    }))
}

/// Builds and validates the JSON payload for `mark_flagged` (`func=mbox:updateMessageInfos`).
pub fn build_mark_flagged_payload(mids: &[String], flagged: bool) -> Result<Value, MailWriteError> {
    let normalized = validate_mids(mids)?;
    Ok(json!({
        "ids": normalized,
        "attrs": {
            "flags": {
                "flagged": flagged,
            }
        }
    }))
}

/// Builds and validates the JSON payload for `move_messages` (`func=mbox:updateMessageInfos`).
pub fn build_move_messages_payload(
    mids: &[String],
    target_fid: i64,
) -> Result<Value, MailWriteError> {
    let normalized = validate_mids(mids)?;
    if target_fid <= 0 {
        return Err(MailWriteError::InvalidInput(
            "target_fid must be a positive folder ID",
        ));
    }
    Ok(json!({
        "ids": normalized,
        "attrs": {
            "fid": target_fid,
        }
    }))
}

/// Builds and validates the JSON payload for permanent `delete_messages` (`func=mbox:deleteMessages`).
pub fn build_delete_messages_payload(mids: &[String]) -> Result<Value, MailWriteError> {
    let normalized = validate_mids(mids)?;
    Ok(json!({
        "ids": normalized,
    }))
}

/// Validates and classifies a Coremail JSON-RPC write response envelope (`code == "S_OK"`).
pub fn classify_coremail_write_response(body: &str) -> Result<Value, MailWriteError> {
    if looks_like_html(body) {
        return Err(MailWriteError::SessionExpired);
    }
    let root: Value =
        serde_json::from_str(body).map_err(|err| MailWriteError::Parse(err.to_string()))?;
    let code = root
        .get("code")
        .and_then(Value::as_str)
        .ok_or_else(|| MailWriteError::Parse(String::from("Coremail response missing code")))?;
    if code == COREMAIL_CODE_OK {
        return Ok(root);
    }
    if code == COREMAIL_CODE_INVALID_SESSION
        || code == "FA_UNAUTHORIZED"
        || code == "FA_FORBIDDEN"
        || code.contains("SESSION")
    {
        return Err(MailWriteError::SessionExpired);
    }
    let summary = json_str(&root, &["summary", "message", "msg"]).unwrap_or_default();
    Err(MailWriteError::ApiError {
        code: code.to_owned(),
        summary,
    })
}

/// Parses a `func=mbox:compose` response envelope into [`MailComposeResult`].
pub fn parse_compose_response(body: &str, action: &str) -> Result<MailComposeResult, MailWriteError> {
    let root = classify_coremail_write_response(body)?;
    let mid = match root.get("var") {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Some(Value::Object(obj)) => obj
            .get("mid")
            .or_else(|| obj.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        _ => None,
    };

    Ok(MailComposeResult {
        mid,
        action: action.to_owned(),
        sent: action == "deliver",
    })
}

fn validate_mids(mids: &[String]) -> Result<Vec<String>, MailWriteError> {
    if mids.is_empty() {
        return Err(MailWriteError::InvalidInput(
            "mids must contain at least one message ID",
        ));
    }
    if mids.len() > MAX_BATCH_IDS {
        return Err(MailWriteError::InvalidInput(
            "mids exceeds maximum batch size",
        ));
    }
    let mut normalized = Vec::with_capacity(mids.len());
    for mid in mids {
        normalized.push(validate_mid(mid)?.to_owned());
    }
    Ok(normalized)
}

fn validate_mid(mid: &str) -> Result<&str, MailWriteError> {
    let trimmed = mid.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b.is_ascii_control()) {
        return Err(MailWriteError::InvalidInput(
            "message ID must be non-empty and contain no control characters",
        ));
    }
    Ok(trimmed)
}

fn validate_address_list(addrs: &[String]) -> Result<Vec<String>, MailWriteError> {
    let mut normalized = Vec::with_capacity(addrs.len());
    for addr in addrs {
        let cleaned = validate_email_address(addr)?;
        normalized.push(cleaned.to_owned());
    }
    Ok(normalized)
}

fn validate_email_address(addr: &str) -> Result<&str, MailWriteError> {
    let trimmed = addr.trim();
    if trimmed.is_empty()
        || trimmed.bytes().any(|b| b.is_ascii_control())
        || !trimmed.contains('@')
    {
        return Err(MailWriteError::InvalidInput(
            "email address must be non-empty, contain '@', and have no control characters",
        ));
    }
    Ok(trimmed)
}

fn same_origin(expected: &Url, actual: &Url) -> bool {
    expected.scheme().eq_ignore_ascii_case(actual.scheme())
        && expected.host_str() == actual.host_str()
        && expected.port_or_known_default() == actual.port_or_known_default()
}

fn looks_like_login_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("index.jsp")
        || path.contains("/login")
        || path.contains("/sso")
        || url
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("id.tsinghua.edu.cn"))
}

fn looks_like_html(body: &str) -> bool {
    let trimmed = body.trim_start();
    trimmed.starts_with("<!DOCTYPE")
        || trimmed.starts_with("<!doctype")
        || trimmed.starts_with("<html")
        || trimmed.starts_with("<HTML")
}

fn json_str(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = value.get(*key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_adapter() -> MailWriteAdapter {
        let transport = CampusHttpTransport::new("ThuKit-Test/1.0").expect("transport");
        MailWriteAdapter::new(transport, "TESTSID12345").expect("adapter")
    }

    fn sample_compose_req() -> MailComposeRequest {
        MailComposeRequest {
            account: Some(String::from("alice@mails.tsinghua.edu.cn")),
            to: vec![String::from("bob@tsinghua.edu.cn")],
            cc: vec![String::from("carol@tsinghua.edu.cn")],
            bcc: vec![],
            subject: String::from("Project Update"),
            content: String::from("<p>Hello team</p>"),
            is_html: true,
            draft_id: None,
        }
    }

    #[test]
    fn build_compose_and_send_request_sets_url_headers_and_json() {
        let adapter = test_adapter();
        let req = adapter
            .build_compose_and_send_request(&sample_compose_req())
            .expect("compose request");

        assert_eq!(req.method(), reqwest::Method::POST);
        assert_eq!(
            req.url().as_str(),
            "https://mails.tsinghua.edu.cn/coremail/s/json?sid=TESTSID12345&func=mbox%3Acompose"
        );
        assert_eq!(
            req.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some(COREMAIL_JSON_CONTENT_TYPE)
        );
        assert_eq!(
            req.headers().get(REFERER).and_then(|v| v.to_str().ok()),
            Some("https://mails.tsinghua.edu.cn/coremail/?sid=TESTSID12345")
        );

        let payload: Value =
            serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(payload["action"], "deliver");
        assert_eq!(payload["returnInfo"], true);
        assert_eq!(payload["attrs"]["account"], "alice@mails.tsinghua.edu.cn");
        assert_eq!(payload["attrs"]["to"], json!(["bob@tsinghua.edu.cn"]));
        assert_eq!(payload["attrs"]["cc"], json!(["carol@tsinghua.edu.cn"]));
        assert_eq!(payload["attrs"]["bcc"], json!([]));
        assert_eq!(payload["attrs"]["subject"], "Project Update");
        assert_eq!(payload["attrs"]["content"], "<p>Hello team</p>");
        assert_eq!(payload["attrs"]["isHtml"], true);
    }

    #[test]
    fn build_save_draft_allows_empty_recipients_when_subject_or_content_present() {
        let adapter = test_adapter();
        let draft = MailComposeRequest {
            subject: String::from("WIP Notes"),
            content: String::from("Draft text"),
            is_html: false,
            draft_id: Some(String::from("1:xtbDraft001")),
            ..Default::default()
        };
        let req = adapter
            .build_save_draft_request(&draft)
            .expect("save draft request");
        let payload: Value =
            serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(payload["action"], "save");
        assert_eq!(payload["id"], "1:xtbDraft001");
        assert_eq!(payload["returnInfo"], true);
        assert_eq!(payload["attrs"]["isHtml"], false);
        assert!(payload["attrs"].get("account").is_none());
    }

    #[test]
    fn build_flag_move_and_delete_requests() {
        let adapter = test_adapter();
        let mids = vec![String::from("1:midA"), String::from("1:midB")];

        let read_req = adapter.build_mark_read_request(&mids, true).expect("mark_read");
        assert!(read_req.url().as_str().contains("func=mbox%3AupdateMessageInfos"));
        let read_body: Value =
            serde_json::from_slice(read_req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(read_body["ids"], json!(["1:midA", "1:midB"]));
        assert_eq!(read_body["attrs"]["flags"]["read"], true);

        let flag_req = adapter
            .build_mark_flagged_request(&mids, false)
            .expect("mark_flagged");
        let flag_body: Value =
            serde_json::from_slice(flag_req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(flag_body["attrs"]["flags"]["flagged"], false);

        let move_req = adapter
            .build_move_messages_request(&mids, 12)
            .expect("move_messages");
        let move_body: Value =
            serde_json::from_slice(move_req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(move_body["attrs"]["fid"], 12);

        let trash_req = adapter
            .build_delete_messages_request(&mids, false)
            .expect("soft delete");
        assert!(trash_req.url().as_str().contains("func=mbox%3AupdateMessageInfos"));
        let trash_body: Value =
            serde_json::from_slice(trash_req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(trash_body["attrs"]["fid"], MAIL_TRASH_FOLDER_ID);

        let perm_req = adapter
            .build_delete_messages_request(&mids, true)
            .expect("permanent delete");
        assert!(perm_req.url().as_str().contains("func=mbox%3AdeleteMessages"));
        let perm_body: Value =
            serde_json::from_slice(perm_req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(perm_body, json!({"ids": ["1:midA", "1:midB"]}));
    }

    #[test]
    fn classify_coremail_responses_handles_ok_session_expired_and_api_errors() {
        let ok = parse_compose_response(r#"{"code":"S_OK","var":{"id":"1:sent999"}}"#, "deliver")
            .expect("compose ok");
        assert_eq!(ok.mid.as_deref(), Some("1:sent999"));
        assert_eq!(ok.action, "deliver");
        assert!(ok.sent);

        let draft_ok = parse_compose_response(r#"{"code":"S_OK","var":"1:draft777"}"#, "save")
            .expect("draft ok");
        assert_eq!(draft_ok.mid.as_deref(), Some("1:draft777"));
        assert!(!draft_ok.sent);

        assert!(matches!(
            classify_coremail_write_response(r#"{"code":"FA_INVALID_SESSION"}"#),
            Err(MailWriteError::SessionExpired)
        ));
        assert!(matches!(
            classify_coremail_write_response(r#"{"code":"FA_UNAUTHORIZED"}"#),
            Err(MailWriteError::SessionExpired)
        ));
        assert!(matches!(
            classify_coremail_write_response("<!DOCTYPE html><html>Login</html>"),
            Err(MailWriteError::SessionExpired)
        ));

        match classify_coremail_write_response(
            r#"{"code":"FA_INVALID_PARAMETERS","summary":"Recipient syntax error"}"#,
        ) {
            Err(MailWriteError::ApiError { code, summary }) => {
                assert_eq!(code, "FA_INVALID_PARAMETERS");
                assert_eq!(summary, "Recipient syntax error");
            }
            other => panic!("expected ApiError, got {other:?}"),
        }
    }

    #[test]
    fn validation_rejects_invalid_sid_recipients_headers_mids_and_folders() {
        let transport = CampusHttpTransport::new("ThuKit-Test/1.0").expect("transport");
        assert!(matches!(
            MailWriteAdapter::new(transport, "   "),
            Err(MailWriteError::MissingSessionId)
        ));

        let adapter = test_adapter();

        // Missing recipients on send
        let empty_to = MailComposeRequest {
            subject: String::from("Hello"),
            content: String::from("Body"),
            ..Default::default()
        };
        assert!(matches!(
            adapter.build_compose_and_send_request(&empty_to),
            Err(MailWriteError::InvalidInput(_))
        ));

        // Completely empty draft
        assert!(matches!(
            adapter.build_save_draft_request(&MailComposeRequest::default()),
            Err(MailWriteError::InvalidInput(_))
        ));

        // Header injection in subject
        let mut bad_subject = sample_compose_req();
        bad_subject.subject = String::from("Hello\r\nBcc: evil@example.com");
        assert!(matches!(
            adapter.build_compose_and_send_request(&bad_subject),
            Err(MailWriteError::InvalidInput(_))
        ));

        // Invalid recipient without '@'
        let mut bad_addr = sample_compose_req();
        bad_addr.to = vec![String::from("not-an-email")];
        assert!(matches!(
            adapter.build_compose_and_send_request(&bad_addr),
            Err(MailWriteError::InvalidInput(_))
        ));

        // Empty mids list
        assert!(matches!(
            adapter.build_mark_read_request(&[], true),
            Err(MailWriteError::InvalidInput(_))
        ));

        // Blank mid entry
        assert!(matches!(
            adapter.build_delete_messages_request(&[String::from("   ")], true),
            Err(MailWriteError::InvalidInput(_))
        ));

        // Non-positive folder id
        assert!(matches!(
            adapter.build_move_messages_request(&[String::from("1:midA")], 0),
            Err(MailWriteError::InvalidInput(_))
        ));
    }
}
