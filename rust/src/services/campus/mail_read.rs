//! Read-only adapter for Tsinghua Student Mail (`清华大学电子邮件系统`, `https://mails.tsinghua.edu.cn/`).
//!
//! Live-verified Coremail XT5 endpoints on `https://mails.tsinghua.edu.cn`:
//!
//! * Entry & login portal:
//!   * `GET /` and `GET /coremail/` -> `200 text/html` (`<base href="https://mails.tsinghua.edu.cn/coremail/common/index_cmxt50.jsp">`)
//!   * Login form submission: `POST /coremail/index.jsp?cus=1` (or INFO WebVPN roaming handoff yielding a `sid` query parameter + Coremail session cookies)
//! * Coremail JSON-RPC endpoint:
//!   * `POST /coremail/s/json?sid={sid}&func={func}` (`Content-Type: text/x-json; charset=UTF-8`)
//!   * Invalid or expired sessions return HTTP `202` with `{"code":"FA_INVALID_SESSION"}` (`Content-Type: text/x-json;charset=UTF-8`).
//!   * Verified `func` methods:
//!     * `mbox:getAllFolders` — list mailbox folders and message/unread counts
//!     * `mbox:listMessages` — list message summaries in a folder
//!     * `mbox:readMessage` — read message headers, text/HTML body, and attachment metadata
//!     * `user:getAttrs` — fetch authenticated mailbox address and display name

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, CONTENT_TYPE, HeaderValue, LOCATION, REFERER},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::telemetry::timing::read_text;
use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for Tsinghua Student Mail.
pub const MAIL_BASE_URL: &str = "https://mails.tsinghua.edu.cn";
/// Coremail webmail entry path.
pub const MAIL_ENTRY_PATH: &str = "/coremail/";
/// Coremail login form path.
pub const MAIL_LOGIN_PATH: &str = "/coremail/index.jsp?cus=1";
/// Coremail XT5 JSON-RPC endpoint path.
pub const MAIL_JSON_RPC_PATH: &str = "/coremail/s/json";

/// Coremail JSON-RPC `func` values verified against `mails.tsinghua.edu.cn`.
pub const FUNC_GET_ALL_FOLDERS: &str = "mbox:getAllFolders";
pub const FUNC_LIST_MESSAGES: &str = "mbox:listMessages";
pub const FUNC_READ_MESSAGE: &str = "mbox:readMessage";
pub const FUNC_GET_USER_ATTRS: &str = "user:getAttrs";

/// Coremail success status code.
const COREMAIL_CODE_OK: &str = "S_OK";
/// Coremail invalid/expired session code (observed on HTTP 202 responses).
const COREMAIL_CODE_INVALID_SESSION: &str = "FA_INVALID_SESSION";
/// Content-Type expected by Coremail XT5 JSON-RPC endpoints.
const COREMAIL_JSON_CONTENT_TYPE: &str = "text/x-json; charset=UTF-8";
/// Maximum response size accepted from Coremail endpoints.
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

/// A mailbox folder returned by `func=mbox:getAllFolders`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailFolder {
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,
    pub message_count: u64,
    pub unread_count: u64,
    pub size_bytes: u64,
}

/// Summary metadata for one message returned by `func=mbox:listMessages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailMessageSummary {
    pub id: String,
    pub folder_id: i64,
    pub subject: String,
    pub from: String,
    pub to: Vec<String>,
    pub received_at: Option<DateTime<Utc>>,
    pub sent_at: Option<DateTime<Utc>>,
    pub size_bytes: u64,
    pub unread: bool,
    pub flagged: bool,
    pub has_attachments: bool,
    pub snippet: Option<String>,
}

/// One page of message summaries returned by `func=mbox:listMessages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailMessageListPage {
    pub folder_id: i64,
    pub start: u32,
    pub limit: u32,
    pub total: u64,
    pub messages: Vec<MailMessageSummary>,
}

/// Attachment metadata inside a [`MailMessageDetail`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailAttachment {
    pub part_id: String,
    pub filename: String,
    pub content_type: Option<String>,
    pub size_bytes: u64,
    pub inline: bool,
}

/// Full message payload returned by `func=mbox:readMessage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailMessageDetail {
    pub id: String,
    pub folder_id: Option<i64>,
    pub subject: String,
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub received_at: Option<DateTime<Utc>>,
    pub sent_at: Option<DateTime<Utc>>,
    pub text_body: Option<String>,
    pub html_body: Option<String>,
    pub attachments: Vec<MailAttachment>,
    pub headers: BTreeMap<String, String>,
}

/// Basic account attributes returned by `func=user:getAttrs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailUserProfile {
    pub email: Option<String>,
    pub display_name: Option<String>,
}

/// Compact inbox overview combining unread/total counts and latest messages
/// (suited for dashboard glance cards).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailInboxSummary {
    pub inbox_folder_id: i64,
    pub inbox_name: String,
    pub unread_count: u64,
    pub total_count: u64,
    pub latest_messages: Vec<MailMessageSummary>,
}

/// Errors returned by [`MailAdapter`] and its Coremail parsers.
#[derive(Debug, Error)]
pub enum MailAdapterError {
    #[error("invalid mail base URL: {0}")]
    InvalidBaseUrl(String),

    #[error("Coremail session ID (sid) is missing or empty")]
    MissingSessionId,

    #[error("Coremail session is invalid or expired")]
    SessionExpired,

    #[error("Coremail redirected to an unexpected origin")]
    UnexpectedOrigin,

    #[error("Coremail HTTP request failed: {0}")]
    Transport(#[from] TransportError),

    #[error("Coremail returned unexpected HTTP status {status}")]
    HttpStatus { status: StatusCode },

    #[error("Coremail API error ({code}): {summary}")]
    ApiError { code: String, summary: String },

    #[error("Coremail response could not be parsed: {0}")]
    Parse(String),

    #[error("Coremail response exceeded size limit or was not JSON")]
    UnexpectedResponse,
}

/// Read-only HTTP adapter for Tsinghua Student Mail (Coremail XT5).
#[derive(Clone)]
pub struct MailAdapter {
    transport: CampusHttpTransport,
    base_url: Url,
    sid: String,
}

impl std::fmt::Debug for MailAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailAdapter")
            .field("base_url", &self.base_url.as_str())
            .field("sid", &"<redacted>")
            .finish()
    }
}

impl MailAdapter {
    /// Creates an adapter targeting `https://mails.tsinghua.edu.cn` with an active Coremail `sid`.
    pub fn new(
        transport: CampusHttpTransport,
        sid: impl Into<String>,
    ) -> Result<Self, MailAdapterError> {
        let base_url = Url::parse(MAIL_BASE_URL)
            .map_err(|err| MailAdapterError::InvalidBaseUrl(err.to_string()))?;
        Self::with_base_url(transport, base_url, sid)
    }

    /// Creates an adapter targeting a custom origin (for tests or WebVPN/proxy setups).
    pub fn with_base_url(
        transport: CampusHttpTransport,
        base_url: Url,
        sid: impl Into<String>,
    ) -> Result<Self, MailAdapterError> {
        if !matches!(base_url.scheme(), "http" | "https") || base_url.host_str().is_none() {
            return Err(MailAdapterError::InvalidBaseUrl(
                base_url.as_str().to_owned(),
            ));
        }
        let sid = sid.into().trim().to_owned();
        if sid.is_empty() {
            return Err(MailAdapterError::MissingSessionId);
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
    pub fn set_sid(&mut self, sid: impl Into<String>) -> Result<(), MailAdapterError> {
        let sid = sid.into().trim().to_owned();
        if sid.is_empty() {
            return Err(MailAdapterError::MissingSessionId);
        }
        self.sid = sid;
        Ok(())
    }

    /// Returns a reference to the underlying shared transport.
    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Lists all mailbox folders via `POST /coremail/s/json?sid=...&func=mbox:getAllFolders`.
    pub async fn list_folders(&self) -> Result<Vec<MailFolder>, MailAdapterError> {
        let payload = json!({
            "stats": true,
            "threads": false,
        });
        let body = self.rpc_post(FUNC_GET_ALL_FOLDERS, &payload).await?;
        parse_folders_response(&body)
    }

    /// Lists message summaries in `folder_id` via `POST /coremail/s/json?sid=...&func=mbox:listMessages`.
    pub async fn list_messages(
        &self,
        folder_id: i64,
        start: u32,
        limit: u32,
    ) -> Result<MailMessageListPage, MailAdapterError> {
        let clamped_limit = limit.clamp(1, 200);
        let payload = json!({
            "fid": folder_id,
            "start": start,
            "limit": clamped_limit,
            "order": "date",
            "desc": true,
            "returnTotal": true,
        });
        let body = self.rpc_post(FUNC_LIST_MESSAGES, &payload).await?;
        parse_messages_response(&body, folder_id, start, clamped_limit)
    }

    /// Reads one message by Coremail `mid` via `POST /coremail/s/json?sid=...&func=mbox:readMessage`.
    pub async fn read_message(
        &self,
        message_id: &str,
        mark_read: bool,
    ) -> Result<MailMessageDetail, MailAdapterError> {
        let mid = message_id.trim();
        if mid.is_empty() {
            return Err(MailAdapterError::Parse(String::from(
                "message_id must not be empty",
            )));
        }
        let payload = json!({
            "id": mid,
            "mode": "both",
            "markRead": mark_read,
        });
        let body = self.rpc_post(FUNC_READ_MESSAGE, &payload).await?;
        parse_message_detail_response_with_fallback(&body, Some(mid))
    }

    /// Fetches authenticated mailbox attributes via `POST /coremail/s/json?sid=...&func=user:getAttrs`.
    pub async fn user_profile(&self) -> Result<MailUserProfile, MailAdapterError> {
        let payload = json!({
            "attrIds": ["email", "true_name"],
        });
        let body = self.rpc_post(FUNC_GET_USER_ATTRS, &payload).await?;
        parse_user_profile_response(&body)
    }

    /// Builds a compact inbox summary (unread count, total count, and latest messages)
    /// by querying `mbox:getAllFolders` and `mbox:listMessages` on the inbox folder
    /// (Coremail folder `id == 1`, falling back to the first folder named `"收件箱"`/`"INBOX"`).
    pub async fn inbox_summary(
        &self,
        latest_limit: u32,
    ) -> Result<MailInboxSummary, MailAdapterError> {
        let folders = self.list_folders().await?;
        let inbox = folders
            .iter()
            .find(|f| f.id == 1)
            .or_else(|| {
                folders.iter().find(|f| {
                    f.name == "收件箱" || f.name.eq_ignore_ascii_case("inbox")
                })
            });
        let (inbox_folder_id, inbox_name, unread_count, folder_total) = match inbox {
            Some(f) => (f.id, f.name.clone(), f.unread_count, Some(f.message_count)),
            None => (1, String::from("收件箱"), 0, None),
        };
        let page = self
            .list_messages(inbox_folder_id, 0, latest_limit.clamp(1, 50))
            .await?;
        Ok(MailInboxSummary {
            inbox_folder_id,
            inbox_name,
            unread_count,
            total_count: folder_total.unwrap_or(page.total),
            latest_messages: page.messages,
        })
    }

    fn join_path(&self, path: &str) -> Result<Url, MailAdapterError> {
        let mut base = self.base_url.clone();
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        base.join(path.trim_start_matches('/'))
            .map_err(|err| MailAdapterError::InvalidBaseUrl(err.to_string()))
    }

    fn rpc_url(&self, func: &str) -> Result<Url, MailAdapterError> {
        let mut url = self.join_path(MAIL_JSON_RPC_PATH)?;
        url.query_pairs_mut()
            .append_pair("sid", &self.sid)
            .append_pair("func", func);
        Ok(url)
    }

    async fn rpc_post(&self, func: &str, payload: &Value) -> Result<String, MailAdapterError> {
        let url = self.rpc_url(func)?;
        let mut referer = self.join_path(MAIL_ENTRY_PATH)?;
        referer.query_pairs_mut().append_pair("sid", &self.sid);
        let referer_header = HeaderValue::from_str(referer.as_str())
            .map_err(|err| MailAdapterError::InvalidBaseUrl(err.to_string()))?;
        let origin_str = self.base_url.origin().ascii_serialization();
        let origin_header = HeaderValue::from_str(&origin_str)
            .map_err(|err| MailAdapterError::InvalidBaseUrl(err.to_string()))?;
        let serialized = serde_json::to_string(payload)
            .map_err(|err| MailAdapterError::Parse(err.to_string()))?;

        let req = self
            .transport
            .client()
            .post(url)
            .header(ACCEPT, "text/x-json, application/json, */*")
            .header(CONTENT_TYPE, COREMAIL_JSON_CONTENT_TYPE)
            .header(reqwest::header::ORIGIN, origin_header)
            .header(REFERER, referer_header)
            .header("X-Requested-With", "XMLHttpRequest")
            .body(serialized);
        let response = self
            .transport
            .send(req)
            .await
            .map_err(|err| MailAdapterError::Transport(TransportError::Request(err)))?;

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
            return Err(MailAdapterError::SessionExpired);
        }

        if !same_origin(&self.base_url, &final_url) {
            return Err(MailAdapterError::UnexpectedOrigin);
        }

        let body = read_text(response)
            .await
            .map_err(|err| MailAdapterError::Transport(TransportError::Decode(err)))?;

        if body.len() > MAX_BODY_BYTES {
            return Err(MailAdapterError::UnexpectedResponse);
        }
        if looks_like_html(&body) {
            return Err(MailAdapterError::SessionExpired);
        }

        // Coremail returns HTTP 202 with `{"code":"FA_INVALID_SESSION"}` on expired sessions,
        // so both 200 and 202 are passed through to the JSON envelope checker.
        if status != StatusCode::OK && status != StatusCode::ACCEPTED {
            return Err(MailAdapterError::HttpStatus { status });
        }

        Ok(body)
    }
}

/// Extracts the Coremail `sid` query parameter from a post-login or SSO redirect URL.
pub fn extract_sid_from_url(url: &Url) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case("sid"))
        .map(|(_, v)| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Extracts a Coremail `sid` token from an HTML redirect or Coremail web shell body
/// (e.g., `<meta http-equiv="refresh" ...?sid=...>`, `location.href="...?sid=..."`,
/// or inline JS `sid: "..."`).
pub fn extract_sid_from_html(body: &str) -> Option<String> {
    fn clean_sid(raw: &str) -> Option<String> {
        let token: String = raw
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .collect();
        if token.len() >= 8 && token.len() <= 128 {
            Some(token)
        } else {
            None
        }
    }

    let bytes = body.as_bytes();
    let lower = body.to_ascii_lowercase();
    for needle in ["?sid=", "&sid=", "&amp;sid="] {
        let mut offset = 0;
        while let Some(pos) = lower[offset..].find(needle) {
            let start = offset + pos + needle.len();
            if start < bytes.len() {
                if let Some(sid) = clean_sid(&body[start..]) {
                    return Some(sid);
                }
            }
            offset = start;
        }
    }
    for needle in [
        r#""sid":""#,
        r#""sid": ""#,
        "'sid':'",
        "'sid': '",
        r#"sid:""#,
        r#"sid: ""#,
    ] {
        let mut offset = 0;
        while let Some(pos) = lower[offset..].find(needle) {
            let start = offset + pos + needle.len();
            if start < bytes.len() {
                if let Some(sid) = clean_sid(&body[start..]) {
                    return Some(sid);
                }
            }
            offset = start;
        }
    }
    None
}

/// Reads an unexpired Coremail `Coremail.sid` or `sid` cookie from the shared jar.
pub fn extract_sid_from_cookies(
    jar: &crate::transport::CampusCookieStore,
    base_url: &Url,
) -> Option<String> {
    jar.with_cookie_store(|store| {
        store
            .iter_unexpired()
            .filter(|c| c.domain.matches(base_url))
            .find(|c| {
                let name = c.name();
                name.eq_ignore_ascii_case("Coremail.sid") || name.eq_ignore_ascii_case("sid")
            })
            .map(|c| c.value().trim().to_owned())
            .filter(|v| !v.is_empty())
    })
    .ok()
    .flatten()
}

/// Derives the Coremail base URL from a post-SSO URL, preserving any WebVPN path
/// prefix (such as `/https/<encoded_host>/`) before `/coremail/`.
pub fn derive_mail_base_url(final_url: &Url) -> Url {
    let mut base_url = final_url.clone();
    base_url.set_query(None);
    base_url.set_fragment(None);
    let path_lower = base_url.path().to_ascii_lowercase();
    if let Some(idx) = path_lower.find("/coremail/") {
        let prefix = format!("{}/", &base_url.path()[..idx]);
        base_url.set_path(&prefix);
    } else if path_lower.ends_with("/coremail") {
        let idx = base_url.path().len() - "/coremail".len();
        let prefix = format!("{}/", &base_url.path()[..idx]);
        base_url.set_path(&prefix);
    } else {
        base_url.set_path("/");
    }
    base_url
}

/// Parses a `func=mbox:getAllFolders` JSON response.
pub fn parse_folders_response(body: &str) -> Result<Vec<MailFolder>, MailAdapterError> {
    let root = unwrap_coremail_ok(body)?;
    let list = root
        .get("var")
        .and_then(Value::as_array)
        .ok_or_else(|| MailAdapterError::Parse(String::from("folders response missing var array")))?;

    let mut folders = Vec::with_capacity(list.len());
    for item in list {
        let id = json_i64(item, &["id", "fid"]).ok_or_else(|| {
            MailAdapterError::Parse(String::from("folder entry missing id/fid"))
        })?;
        let name = json_str(item, &["name"]).ok_or_else(|| {
            MailAdapterError::Parse(String::from("folder entry missing name"))
        })?;
        let parent_id = json_i64(item, &["parent", "parentId"]).filter(|&p| p > 0);
        let stats = item.get("stats");
        let message_count = stats
            .and_then(|s| json_u64(s, &["messageCount", "total"]))
            .or_else(|| json_u64(item, &["messageCount", "total"]))
            .unwrap_or(0);
        let unread_count = stats
            .and_then(|s| json_u64(s, &["unreadMessageCount", "unread"]))
            .or_else(|| json_u64(item, &["unreadMessageCount", "unread"]))
            .unwrap_or(0);
        let size_bytes = stats
            .and_then(|s| json_u64(s, &["messageSize", "size"]))
            .or_else(|| json_u64(item, &["messageSize", "size"]))
            .unwrap_or(0);

        folders.push(MailFolder {
            id,
            name,
            parent_id,
            message_count,
            unread_count,
            size_bytes,
        });
    }
    Ok(folders)
}

/// Parses a `func=mbox:listMessages` JSON response.
pub fn parse_messages_response(
    body: &str,
    folder_id: i64,
    start: u32,
    limit: u32,
) -> Result<MailMessageListPage, MailAdapterError> {
    let root = unwrap_coremail_ok(body)?;
    let list = root
        .get("var")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            MailAdapterError::Parse(String::from("listMessages response missing var array"))
        })?;

    let mut messages = Vec::with_capacity(list.len());
    for item in list {
        let id = json_str(item, &["id", "mid"]).ok_or_else(|| {
            MailAdapterError::Parse(String::from("message summary missing id/mid"))
        })?;
        let fid = json_i64(item, &["fid"]).unwrap_or(folder_id);
        let subject = json_str(item, &["subject"]).unwrap_or_default();
        let from = json_str(item, &["from"]).unwrap_or_default();
        let to = parse_address_list(item.get("to"));
        let received_at = item
            .get("receivedDate")
            .or_else(|| item.get("receiveDate"))
            .and_then(parse_coremail_timestamp);
        let sent_at = item.get("sentDate").and_then(parse_coremail_timestamp);
        let size_bytes = json_u64(item, &["size"]).unwrap_or(0);
        let flags = item.get("flags");
        // Coremail XT5 omits `flags.read` when a message is unread (e.g.
        // `flags: {}` or `flags: {"archived": true}`) and only sets
        // `flags.read: true` once read.
        let unread = flags
            .and_then(|f| f.get("read"))
            .and_then(Value::as_bool)
            .map(|read| !read)
            .or_else(|| item.get("unread").and_then(Value::as_bool))
            .unwrap_or_else(|| flags.and_then(Value::as_object).is_some());
        let flagged = flags
            .and_then(|f| f.get("flagged"))
            .and_then(Value::as_bool)
            .or_else(|| item.get("flagged").and_then(Value::as_bool))
            .unwrap_or(false);
        let has_attachments = flags
            .and_then(|f| f.get("attached"))
            .and_then(Value::as_bool)
            .or_else(|| item.get("attached").and_then(Value::as_bool))
            .unwrap_or(false);
        let snippet = json_str(item, &["summary", "abstract"]);

        messages.push(MailMessageSummary {
            id,
            folder_id: fid,
            subject,
            from,
            to,
            received_at,
            sent_at,
            size_bytes,
            unread,
            flagged,
            has_attachments,
            snippet,
        });
    }

    let total = json_u64(&root, &["total"]).unwrap_or(messages.len() as u64);

    Ok(MailMessageListPage {
        folder_id,
        start,
        limit,
        total,
        messages,
    })
}

/// Parses a `func=mbox:readMessage` JSON response.
pub fn parse_message_detail_response(body: &str) -> Result<MailMessageDetail, MailAdapterError> {
    parse_message_detail_response_with_fallback(body, None)
}

fn parse_message_detail_response_with_fallback(
    body: &str,
    fallback_mid: Option<&str>,
) -> Result<MailMessageDetail, MailAdapterError> {
    let root = unwrap_coremail_ok(body)?;
    let var = root
        .get("var")
        .filter(|v| v.is_object())
        .ok_or_else(|| {
            MailAdapterError::Parse(String::from("readMessage response missing var object"))
        })?;

    let id = json_str(var, &["id", "mid"])
        .or_else(|| fallback_mid.map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned))
        .ok_or_else(|| {
            MailAdapterError::Parse(String::from("message detail missing id/mid"))
        })?;
    let folder_id = json_i64(var, &["fid"]);
    let subject = json_str(var, &["subject"]).unwrap_or_default();
    let from = extract_mail_sender(var);
    let to = parse_address_list(var.get("to"));
    let cc = parse_address_list(var.get("cc"));
    let received_at = var
        .get("receivedDate")
        .or_else(|| var.get("receiveDate"))
        .and_then(parse_coremail_timestamp);
    let sent_at = var.get("sentDate").and_then(parse_coremail_timestamp);

    let raw_text_body = var
        .get("text")
        .and_then(|v| v.get("content").and_then(Value::as_str).or_else(|| v.as_str()))
        .map(str::to_owned);
    let html_body = var
        .get("html")
        .and_then(|v| v.get("content").and_then(Value::as_str).or_else(|| v.as_str()))
        .map(str::to_owned);
    let text_body = resolve_readable_text_body(raw_text_body, html_body.as_deref());

    let attachments = var
        .get("attachments")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|att| {
                    let part_id = att
                        .get("id")
                        .and_then(value_to_string)
                        .or_else(|| json_str(att, &["partId"]))?;
                    let filename = json_str(att, &["filename", "name"])
                        .unwrap_or_else(|| String::from("attachment"));
                    let content_type = json_str(att, &["contentType", "type"]);
                    let size_bytes = json_u64(att, &["size", "estimateSize"]).unwrap_or(0);
                    let inline = att
                        .get("inlined")
                        .or_else(|| att.get("inline"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    Some(MailAttachment {
                        part_id,
                        filename,
                        content_type,
                        size_bytes,
                        inline,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut headers = BTreeMap::new();
    if let Some(obj) = var.get("headers").and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(s) = value_to_string(v) {
                headers.insert(k.clone(), s);
            }
        }
    }

    Ok(MailMessageDetail {
        id,
        folder_id,
        subject,
        from,
        to,
        cc,
        received_at,
        sent_at,
        text_body,
        html_body,
        attachments,
        headers,
    })
}

/// Parses a `func=user:getAttrs` JSON response.
pub fn parse_user_profile_response(body: &str) -> Result<MailUserProfile, MailAdapterError> {
    let root = unwrap_coremail_ok(body)?;
    let var = root
        .get("var")
        .filter(|v| v.is_object())
        .ok_or_else(|| {
            MailAdapterError::Parse(String::from("user:getAttrs response missing var object"))
        })?;
    Ok(MailUserProfile {
        email: json_str(var, &["email", "primary_email"]),
        display_name: json_str(var, &["true_name", "name"]),
    })
}


fn extract_mail_sender(var: &Value) -> String {
    if let Some(s) = json_str(var, &["from", "sender"]) {
        if !s.trim().is_empty() {
            return s;
        }
    }
    let from_list = parse_address_list(var.get("from"));
    if !from_list.is_empty() {
        return from_list.join(", ");
    }
    let sender_list = parse_address_list(var.get("sender"));
    if !sender_list.is_empty() {
        return sender_list.join(", ");
    }
    if let Some(headers) = var.get("headers").and_then(Value::as_object) {
        for key in ["From", "from", "Sender", "sender", "Reply-To"] {
            if let Some(val) = headers.get(key) {
                if let Some(s) = value_to_string(val) {
                    if !s.trim().is_empty() {
                        return s;
                    }
                }
                let list = parse_address_list(Some(val));
                if !list.is_empty() {
                    return list.join(", ");
                }
            }
        }
    }
    String::new()
}

pub(crate) fn is_placeholder_mail_text_body(text: &str) -> bool {
    let compact: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact.is_empty() {
        return true;
    }
    matches!(
        compact.as_str(),
        "请使用html模式阅读"
            | "请使用html方式阅读"
            | "请使用html格式阅读"
            | "请用html模式阅读"
            | "请切换至html模式阅读"
            | "pleaseviewthisemailinhtmlmode"
            | "pleaseusehtmlmodetoread"
    ) || (compact.len() <= 48 && compact.contains("请使用html模式阅读"))
}

fn resolve_readable_text_body(
    raw_text_body: Option<String>,
    html_body: Option<&str>,
) -> Option<String> {
    if let Some(text) = raw_text_body.as_deref() {
        if !is_placeholder_mail_text_body(text) {
            return raw_text_body;
        }
    }
    if let Some(html) = html_body {
        let converted = html_to_readable_text(html);
        if !converted.is_empty() {
            return Some(converted);
        }
    }
    raw_text_body
}

fn strip_html_blocks(input: &str, tag_name: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let open_pat = format!("<{tag_name}");
    let close_pat = format!("</{tag_name}");
    while cursor < input.len() {
        let rest = &input[cursor..];
        let lower_rest = rest.to_ascii_lowercase();
        let Some(rel_start) = lower_rest.find(&open_pat) else {
            out.push_str(rest);
            break;
        };
        let after_name = rel_start + open_pat.len();
        let next_byte = lower_rest.as_bytes().get(after_name).copied();
        let is_tag_boundary = matches!(
            next_byte,
            None | Some(b'>' | b' ' | b'\t' | b'\r' | b'\n' | b'/')
        );
        if !is_tag_boundary {
            out.push_str(&rest[..after_name]);
            cursor += after_name;
            continue;
        }
        out.push_str(&rest[..rel_start]);
        let after_open = &lower_rest[after_name..];
        if let Some(rel_close) = after_open.find(&close_pat) {
            let close_start = cursor + after_name + rel_close + close_pat.len();
            if let Some(gt) = input[close_start..].find('>') {
                cursor = close_start + gt + 1;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    out
}

fn strip_html_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while cursor < input.len() {
        let rest = &input[cursor..];
        let Some(start) = rest.find("<!--") else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            cursor += start + 4 + end + 3;
        } else {
            break;
        }
    }
    out
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi_rel) = input[i + 1..].find(';') {
                if semi_rel > 0 && semi_rel <= 12 {
                    let entity = &input[i + 1..i + 1 + semi_rel];
                    let decoded: Option<String> = match entity {
                        "nbsp" => Some(" ".to_owned()),
                        "amp" => Some("&".to_owned()),
                        "lt" => Some("<".to_owned()),
                        "gt" => Some(">".to_owned()),
                        "quot" => Some("\"".to_owned()),
                        "apos" | "#39" | "#x27" | "#X27" => Some("'".to_owned()),
                        "mdash" => Some("—".to_owned()),
                        "ndash" => Some("–".to_owned()),
                        "copy" => Some("©".to_owned()),
                        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                            u32::from_str_radix(&entity[2..], 16)
                                .ok()
                                .and_then(char::from_u32)
                                .map(|c| c.to_string())
                        }
                        _ if entity.starts_with('#') => entity[1..]
                            .parse::<u32>()
                            .ok()
                            .and_then(char::from_u32)
                            .map(|c| c.to_string()),
                        _ => None,
                    };
                    if let Some(rep) = decoded {
                        out.push_str(&rep);
                        i += semi_rel + 2;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn html_to_readable_text(html: &str) -> String {
    let mut s = strip_html_comments(html);
    for tag in ["head", "style", "script", "noscript", "title"] {
        s = strip_html_blocks(&s, tag);
    }
    // Strip tags while inserting structural newlines for block/break elements.
    let mut plain = String::with_capacity(s.len());
    let mut chars = s.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch == '<' {
            let mut end_idx = idx + 1;
            let mut found_gt = false;
            while let Some((j, c2)) = chars.next() {
                end_idx = j + c2.len_utf8();
                if c2 == '>' {
                    found_gt = true;
                    break;
                }
            }
            if found_gt {
                let tag_inner = s[idx + 1..end_idx - 1].trim();
                let is_closing = tag_inner.starts_with('/');
                let name: String = tag_inner
                    .trim_start_matches('/')
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect::<String>()
                    .to_ascii_lowercase();
                if name == "br" || name == "hr" {
                    plain.push('\n');
                } else if !is_closing && name == "li" {
                    if !plain.ends_with('\n') && !plain.is_empty() {
                        plain.push('\n');
                    }
                    plain.push_str("• ");
                } else if is_closing
                    && matches!(
                        name.as_str(),
                        "p" | "div"
                            | "tr"
                            | "li"
                            | "pre"
                            | "blockquote"
                            | "section"
                            | "article"
                            | "table"
                            | "h1"
                            | "h2"
                            | "h3"
                            | "h4"
                            | "h5"
                            | "h6"
                    )
                {
                    plain.push('\n');
                } else if is_closing && matches!(name.as_str(), "td" | "th") {
                    plain.push(' ');
                }
            }
        } else {
            plain.push(ch);
        }
    }

    let decoded = decode_html_entities(&plain)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{00a0}', " ");

    let mut lines = Vec::new();
    let mut consecutive_empty = 0usize;
    for raw_line in decoded.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            consecutive_empty += 1;
            if consecutive_empty <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            consecutive_empty = 0;
            lines.push(trimmed.to_owned());
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn unwrap_coremail_ok(body: &str) -> Result<Value, MailAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| MailAdapterError::Parse(err.to_string()))?;
    let code = root
        .get("code")
        .and_then(Value::as_str)
        .ok_or_else(|| MailAdapterError::Parse(String::from("Coremail response missing code")))?;
    if code == COREMAIL_CODE_OK {
        return Ok(root);
    }
    if code == COREMAIL_CODE_INVALID_SESSION
        || code == "FA_UNAUTHORIZED"
        || code == "FA_FORBIDDEN"
        || code.contains("SESSION")
    {
        return Err(MailAdapterError::SessionExpired);
    }
    let summary = json_str(&root, &["summary", "message", "msg"]).unwrap_or_default();
    Err(MailAdapterError::ApiError {
        code: code.to_owned(),
        summary,
    })
}

fn parse_address_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        Some(Value::String(s)) => s
            .split([',', ';'])
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_coremail_timestamp(value: &Value) -> Option<DateTime<Utc>> {
    if let Some(ts) = value.as_i64() {
        if ts <= 0 {
            return None;
        }
        return if ts >= 1_000_000_000_000 {
            DateTime::from_timestamp_millis(ts)
        } else {
            DateTime::from_timestamp(ts, 0)
        };
    }
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Ok(ts) = trimmed.parse::<i64>() {
            return parse_coremail_timestamp(&Value::from(ts));
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return Some(dt.with_timezone(&Utc));
        }
        if let Ok(dt) = DateTime::parse_from_rfc2822(trimmed) {
            return Some(dt.with_timezone(&Utc));
        }
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
            return Some(naive.and_utc());
        }
    }
    None
}

fn json_i64(obj: &Value, keys: &[&str]) -> Option<i64> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(n) = val.as_i64() {
                return Some(n);
            }
            if let Some(s) = val.as_str().and_then(|s| s.trim().parse::<i64>().ok()) {
                return Some(s);
            }
        }
    }
    None
}

fn json_u64(obj: &Value, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(n) = val.as_u64() {
                return Some(n);
            }
            if let Some(s) = val.as_str().and_then(|s| s.trim().parse::<u64>().ok()) {
                return Some(s);
            }
        }
    }
    None
}

fn json_str(obj: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = obj.get(*key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn value_to_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn same_origin(expected: &Url, actual: &Url) -> bool {
    expected.scheme() == actual.scheme()
        && expected.host_str() == actual.host_str()
        && expected.port_or_known_default() == actual.port_or_known_default()
}

fn looks_like_login_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path == "/"
        || path == "/coremail"
        || path == "/coremail/"
        || path.ends_with("/index.jsp")
        || path.contains("login")
}

fn looks_like_html(body: &str) -> bool {
    let trimmed = body.trim_start();
    trimmed.starts_with("<!DOCTYPE")
        || trimmed.starts_with("<!doctype")
        || trimmed.starts_with("<html")
        || trimmed.starts_with("<HTML")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_invalid_session_returns_session_expired() {
        let body = r#"{ "code":"FA_INVALID_SESSION"}"#;
        assert!(matches!(
            parse_folders_response(body),
            Err(MailAdapterError::SessionExpired)
        ));
        assert!(matches!(
            parse_messages_response(body, 1, 0, 20),
            Err(MailAdapterError::SessionExpired)
        ));
        assert!(matches!(
            parse_message_detail_response(body),
            Err(MailAdapterError::SessionExpired)
        ));
    }

    #[test]
    fn parse_folders_list() {
        let body = r#"{
            "code": "S_OK",
            "var": [
                {
                    "id": 1,
                    "name": "收件箱",
                    "parent": 0,
                    "stats": {
                        "messageCount": 42,
                        "unreadMessageCount": 3,
                        "messageSize": 1048576
                    }
                },
                {
                    "id": 3,
                    "name": "已发送",
                    "parent": 0,
                    "stats": {
                        "messageCount": 12,
                        "unreadMessageCount": 0,
                        "messageSize": 204800
                    }
                }
            ]
        }"#;
        let folders = parse_folders_response(body).expect("folders should parse");
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0].id, 1);
        assert_eq!(folders[0].name, "收件箱");
        assert_eq!(folders[0].parent_id, None);
        assert_eq!(folders[0].message_count, 42);
        assert_eq!(folders[0].unread_count, 3);
        assert_eq!(folders[0].size_bytes, 1_048_576);
    }

    #[test]
    fn parse_messages_list_and_flags() {
        let body = r#"{
            "code": "S_OK",
            "total": 25,
            "var": [
                {
                    "id": "1tbiAQABf2cDefGH",
                    "fid": 1,
                    "subject": "2026秋季期末考试安排通知",
                    "from": "\"教务处\" <jwc@tsinghua.edu.cn>",
                    "to": ["student@mails.tsinghua.edu.cn"],
                    "receivedDate": "2026-12-12T09:30:00+08:00",
                    "sentDate": "Sat, 12 Dec 2026 09:29:50 +0800",
                    "size": 8192,
                    "flags": {
                        "read": false,
                        "flagged": true,
                        "attached": true
                    },
                    "summary": "请各位同学按时参加期末考试..."
                }
            ]
        }"#;
        let page = parse_messages_response(body, 1, 0, 20).expect("messages should parse");
        assert_eq!(page.folder_id, 1);
        assert_eq!(page.total, 25);
        assert_eq!(page.messages.len(), 1);
        let msg = &page.messages[0];
        assert_eq!(msg.id, "1tbiAQABf2cDefGH");
        assert_eq!(msg.subject, "2026秋季期末考试安排通知");
        assert!(msg.unread);
        assert!(msg.flagged);
        assert!(msg.has_attachments);
        assert!(msg.received_at.is_some());
        assert!(msg.sent_at.is_some());
        assert_eq!(msg.to, vec!["student@mails.tsinghua.edu.cn"]);
    }

    #[test]
    fn parse_messages_list_treats_sparse_coremail_flags_without_read_as_unread() {
        let body = r#"{
            "code": "S_OK",
            "total": 2,
            "var": [
                {
                    "id": "1:unread_sparse",
                    "fid": 1,
                    "subject": "Unread sparse",
                    "from": "a@mails.tsinghua.edu.cn",
                    "flags": {"archived": true}
                },
                {
                    "id": "1:read_explicit",
                    "fid": 1,
                    "subject": "Read explicit",
                    "from": "a@mails.tsinghua.edu.cn",
                    "flags": {"archived": true, "read": true}
                }
            ]
        }"#;
        let page = parse_messages_response(body, 1, 0, 20).expect("sparse flags should parse");
        assert_eq!(page.messages.len(), 2);
        assert!(page.messages[0].unread);
        assert!(!page.messages[1].unread);
    }

    #[test]
    fn parse_message_detail_with_bodies_attachments_and_headers() {
        let body = r#"{
            "code": "S_OK",
            "var": {
                "id": "1tbiAQABf2cDefGH",
                "fid": 1,
                "subject": "实验报告要求",
                "from": "ta@mails.tsinghua.edu.cn",
                "to": "a@mails.tsinghua.edu.cn, b@mails.tsinghua.edu.cn",
                "cc": ["prof@tsinghua.edu.cn"],
                "receivedDate": "2026-12-12 10:00:00",
                "text": { "content": "请于周五前提交实验报告。" },
                "html": { "content": "<p>请于周五前提交实验报告。</p>" },
                "attachments": [
                    {
                        "id": "2",
                        "filename": "lab_spec.pdf",
                        "contentType": "application/pdf",
                        "size": 524288,
                        "inlined": false
                    }
                ],
                "headers": {
                    "Message-ID": "<abc123@mails.tsinghua.edu.cn>"
                }
            }
        }"#;
        let detail = parse_message_detail_response(body).expect("detail should parse");
        assert_eq!(detail.id, "1tbiAQABf2cDefGH");
        assert_eq!(detail.folder_id, Some(1));
        assert_eq!(detail.to.len(), 2);
        assert_eq!(detail.cc, vec!["prof@tsinghua.edu.cn"]);
        assert_eq!(
            detail.text_body.as_deref(),
            Some("请于周五前提交实验报告。")
        );
        assert_eq!(
            detail.html_body.as_deref(),
            Some("<p>请于周五前提交实验报告。</p>")
        );
        assert_eq!(detail.attachments.len(), 1);
        assert_eq!(detail.attachments[0].filename, "lab_spec.pdf");
        assert!(!detail.attachments[0].inline);
        assert_eq!(
            detail.headers.get("Message-ID").map(String::as_str),
            Some("<abc123@mails.tsinghua.edu.cn>")
        );
    }

    #[test]
    fn extract_sid_and_validate_adapter() {
        let url = Url::parse("https://mails.tsinghua.edu.cn/coremail/XT5/index.jsp?sid=BAaBcDeFgHiJkLmN")
            .expect("url");
        assert_eq!(
            extract_sid_from_url(&url).as_deref(),
            Some("BAaBcDeFgHiJkLmN")
        );

        let transport = CampusHttpTransport::new("thukit-test/0.1").expect("transport");
        assert!(matches!(
            MailAdapter::new(transport.clone(), "   "),
            Err(MailAdapterError::MissingSessionId)
        ));

        let adapter = MailAdapter::new(transport, "BAaBcDeFgHiJkLmN").expect("adapter");
        let rpc = adapter.rpc_url(FUNC_GET_ALL_FOLDERS).expect("rpc url");
        assert_eq!(
            rpc.as_str(),
            "https://mails.tsinghua.edu.cn/coremail/s/json?sid=BAaBcDeFgHiJkLmN&func=mbox%3AgetAllFolders"
        );
    }

    #[test]
    fn extracts_sid_from_html_cookies_and_derives_webvpn_base_url() {
        let html_meta = r#"<html><meta http-equiv="refresh" content="0;url=/coremail/XT5/index.jsp?sid=BAaBcDeFgHiJkLmN"></html>"#;
        assert_eq!(
            extract_sid_from_html(html_meta).as_deref(),
            Some("BAaBcDeFgHiJkLmN")
        );

        let html_js = r#"<script>window.gMain={"sid": "XYz1234567890abc"};</script>"#;
        assert_eq!(
            extract_sid_from_html(html_js).as_deref(),
            Some("XYz1234567890abc")
        );

        let direct = Url::parse("https://mails.tsinghua.edu.cn/coremail/XT5/index.jsp?sid=TEST12345678")
            .expect("url");
        assert_eq!(
            derive_mail_base_url(&direct).as_str(),
            "https://mails.tsinghua.edu.cn/"
        );

        let webvpn = Url::parse(
            "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421/coremail/XT5/index.jsp?sid=TEST12345678",
        )
        .expect("webvpn url");
        assert_eq!(
            derive_mail_base_url(&webvpn).as_str(),
            "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421/"
        );

        let transport = CampusHttpTransport::new("thukit-test/0.1").expect("transport");
        let origin = Url::parse(MAIL_BASE_URL).expect("origin");
        transport.cookie_jar().add_cookie_str(
            "Coremail.sid=COOKIE_SID_12345; Domain=mails.tsinghua.edu.cn; Path=/",
            &origin,
        );
        assert_eq!(
            extract_sid_from_cookies(transport.cookie_jar(), &origin).as_deref(),
            Some("COOKIE_SID_12345")
        );
    }

    #[test]
    fn read_message_parses_array_from_and_html_fallback_for_placeholder_text() {
        let body = r#"{
            "code": "S_OK",
            "var": {
                "id": "lib-001",
                "fid": 1,
                "subject": "预约成功通知",
                "from": ["清华大学图书馆 <scanner@tsinghua.edu.cn>"],
                "to": ["student@mails.tsinghua.edu.cn"],
                "text": { "content": "请使用HTML模式阅读" },
                "html": {
                    "content": "<style>body{color:red}</style><PRE style=\"WORD-WRAP: break-word\">亲爱的读者：<br>您的图书预约已成功-&gt;请在3日内取书。&nbsp;</PRE><script>alert(1)</script>"
                }
            }
        }"#;
        let detail = parse_message_detail_response(body).expect("should parse detail");
        assert_eq!(detail.from, "清华大学图书馆 <scanner@tsinghua.edu.cn>");
        let text = detail.text_body.expect("should populate readable text body");
        assert!(text.contains("亲爱的读者："), "got: {text}");
        assert!(text.contains("您的图书预约已成功->请在3日内取书。"), "got: {text}");
        assert!(!text.contains("color:red"));
        assert!(!text.contains("alert(1)"));
        assert!(!text.contains("请使用HTML模式阅读"));
    }
}
