//! Tsinghua Cloud Drive (清华云盘, `https://cloud.tsinghua.edu.cn/`) write adapter
//! targeting Seafile Pro Web API v2 / v2.1.
//!
//! This module pairs with [`crate::cloud_read`], sharing its base URL
//! (`CLOUD_BASE_URL`), [`CloudAuth`] modes (`Token`, `Bearer`, `SessionCookie`),
//! [`CloudShareLink`], [`CloudSharePermissions`], and [`CampusHttpTransport`].
//!
//! Every mutating request is dispatched exactly once via
//! [`CampusHttpTransport::execute_once_exclusive`] so an unconfirmed write is
//! never silently retried.
//!
//! ## Endpoints
//!
//! * `POST /api2/repos/{repo_id}/dir/?p={path}` (`operation=mkdir`) — [`CloudWriteAdapter::create_dir`]
//! * `DELETE /api2/repos/{repo_id}/dir/?p={path}` — [`CloudWriteAdapter::delete_dir`]
//! * `DELETE /api2/repos/{repo_id}/file/?p={path}` — [`CloudWriteAdapter::delete_file`]
//! * `POST /api2/repos/{repo_id}/{dir|file}/?p={path}` (`operation=rename&newname=...`) — [`CloudWriteAdapter::rename_entry`]
//! * `GET /api2/repos/{repo_id}/upload-link/?p={parent_dir}` — [`CloudWriteAdapter::get_upload_link`]
//! * `POST {upload_link}` (multipart/form-data) — [`CloudWriteAdapter::upload_file_bytes`]
//! * `POST /api/v2.1/share-links/` — [`CloudWriteAdapter::create_share_link`]
//! * `DELETE /api/v2.1/share-links/{token}/` — [`CloudWriteAdapter::delete_share_link`]

use std::{fmt, time::Duration};

use reqwest::{
    StatusCode, Url,
    cookie::CookieStore as _,
    header::{
        ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue, LOCATION, ORIGIN, REFERER,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    cloud_read::{
        CLOUD_BASE_URL, CLOUD_SHARE_LINKS_PATH, CloudAuth, CloudShareLink, CloudSharePermissions,
    },
    transport::{CampusHttpTransport, TransportError},
};

/// CSRF header name required by Seafile / Django when authenticating via session cookie.
pub const CLOUD_CSRF_HEADER: &str = "X-CSRFToken";
/// Default CSRF cookie name set by Seafile / Seahub Web UI (`CSRF_COOKIE_NAME = 'sfcsrftoken'`).
pub const CLOUD_CSRF_COOKIE_NAME: &str = "sfcsrftoken";
/// Legacy Django default CSRF cookie name supported as a fallback.
const LEGACY_CSRF_COOKIE_NAME: &str = "csrftoken";

const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_UPLOAD_BYTES: usize = 256 * 1024 * 1024;
const MAX_ENTRY_NAME_LEN: usize = 255;
const MAX_SHARE_TOKEN_LEN: usize = 128;

/// Receipt returned by directory/file creation, deletion, rename, and share-link deletion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudWriteReceipt {
    pub operation: String,
    pub repo_id: Option<String>,
    pub path: Option<String>,
    pub detail: Option<String>,
}

/// Result returned after uploading a file via a Seafile `seafhttp/upload-api` link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudUploadResult {
    /// Seafile object ID returned by the upload server, if present.
    pub id: Option<String>,
    /// Uploaded filename reported by the server (or echoed from request).
    pub name: String,
    /// Uploaded file size in bytes.
    pub size: u64,
    /// Raw trimmed server response body.
    pub raw_response: String,
}

/// Errors returned by [`CloudWriteAdapter`] and its validators/parsers.
#[derive(Debug, Error)]
pub enum CloudWriteError {
    #[error("invalid cloud base URL: {0}")]
    InvalidBaseUrl(String),

    #[error("invalid cloud write input: {0}")]
    InvalidInput(&'static str),

    #[error("cloud HTTP write request failed")]
    Transport(#[source] TransportError),

    #[error("cloud write requires authentication or token/session has expired")]
    Unauthorized,

    #[error("cloud resource not found: {message}")]
    NotFound { message: String },

    #[error("cloud write returned HTTP status {status}")]
    HttpStatus {
        status: StatusCode,
        detail: Option<String>,
    },

    #[error("failed to parse cloud write response: {0}")]
    Parse(String),

    #[error("cloud write response exceeded size limit")]
    ResponseTooLarge,
}

/// Single-dispatch async write client for Tsinghua Cloud Drive (Seafile Pro Web API v2 / v2.1).
pub struct CloudWriteAdapter {
    transport: CampusHttpTransport,
    base_url: Url,
    auth: CloudAuth,
    csrf_token: Option<String>,
}

impl fmt::Debug for CloudWriteAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CloudWriteAdapter")
            .field("base_url", &self.base_url.as_str())
            .field("auth", &self.auth)
            .field("has_csrf_token", &self.csrf_token.is_some())
            .finish()
    }
}

impl CloudWriteAdapter {
    /// Creates a write adapter targeting `https://cloud.tsinghua.edu.cn` with the given auth mode.
    pub fn with_auth(auth: CloudAuth) -> Result<Self, CloudWriteError> {
        let transport = CampusHttpTransport::with_timeout(DEFAULT_USER_AGENT, DEFAULT_TIMEOUT)
            .map_err(CloudWriteError::Transport)?;
        Self::with_transport(transport, CLOUD_BASE_URL, auth)
    }

    /// Creates a write adapter wrapping an existing [`CampusHttpTransport`], base URL, and auth mode.
    pub fn with_transport(
        transport: CampusHttpTransport,
        base_url: &str,
        auth: CloudAuth,
    ) -> Result<Self, CloudWriteError> {
        let parsed = Url::parse(base_url.trim_end_matches('/'))
            .map_err(|err| CloudWriteError::InvalidBaseUrl(err.to_string()))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(CloudWriteError::InvalidBaseUrl(
                parsed.as_str().to_owned(),
            ));
        }
        Ok(Self {
            transport,
            base_url: parsed,
            auth,
            csrf_token: None,
        })
    }

    /// Attaches an explicit `X-CSRFToken` value for `CloudAuth::SessionCookie` write calls.
    ///
    /// When unset, `SessionCookie` requests automatically look up the `csrftoken` cookie
    /// from the underlying [`CampusHttpTransport`] cookie jar.
    pub fn with_csrf_token(mut self, csrf_token: impl Into<String>) -> Result<Self, CloudWriteError> {
        self.set_csrf_token(csrf_token)?;
        Ok(self)
    }

    /// Replaces the explicit `X-CSRFToken` value.
    pub fn set_csrf_token(&mut self, csrf_token: impl Into<String>) -> Result<(), CloudWriteError> {
        let trimmed = csrf_token.into().trim().to_owned();
        if trimmed.is_empty() || trimmed.bytes().any(|b| b.is_ascii_control()) {
            return Err(CloudWriteError::InvalidInput(
                "csrf_token must be non-empty and contain no control characters",
            ));
        }
        self.csrf_token = Some(trimmed);
        Ok(())
    }

    /// Returns a reference to the underlying [`CampusHttpTransport`].
    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Returns the configured base URL.
    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// Returns the configured authentication mode.
    pub fn auth(&self) -> &CloudAuth {
        &self.auth
    }

    /// Creates a directory (`POST /api2/repos/{repo_id}/dir/?p={path}`, `operation=mkdir`).
    pub async fn create_dir(
        &self,
        repo_id: &str,
        path: &str,
    ) -> Result<CloudWriteReceipt, CloudWriteError> {
        let normalized_repo = validate_repo_id(repo_id)?;
        let normalized_path = validate_entry_path(path)?;
        let request = self.build_create_dir_request(normalized_repo, &normalized_path)?;
        let body = self.dispatch_exclusive(request).await?;
        Ok(CloudWriteReceipt {
            operation: String::from("mkdir"),
            repo_id: Some(normalized_repo.to_owned()),
            path: Some(normalized_path),
            detail: parse_optional_detail(&body),
        })
    }

    /// Deletes a directory (`DELETE /api2/repos/{repo_id}/dir/?p={path}`).
    pub async fn delete_dir(
        &self,
        repo_id: &str,
        path: &str,
    ) -> Result<CloudWriteReceipt, CloudWriteError> {
        let normalized_repo = validate_repo_id(repo_id)?;
        let normalized_path = validate_entry_path(path)?;
        let request = self.build_delete_dir_request(normalized_repo, &normalized_path)?;
        let body = self.dispatch_exclusive(request).await?;
        Ok(CloudWriteReceipt {
            operation: String::from("delete_dir"),
            repo_id: Some(normalized_repo.to_owned()),
            path: Some(normalized_path),
            detail: parse_optional_detail(&body),
        })
    }

    /// Deletes a file (`DELETE /api2/repos/{repo_id}/file/?p={path}`).
    pub async fn delete_file(
        &self,
        repo_id: &str,
        path: &str,
    ) -> Result<CloudWriteReceipt, CloudWriteError> {
        let normalized_repo = validate_repo_id(repo_id)?;
        let normalized_path = validate_entry_path(path)?;
        let request = self.build_delete_file_request(normalized_repo, &normalized_path)?;
        let body = self.dispatch_exclusive(request).await?;
        Ok(CloudWriteReceipt {
            operation: String::from("delete_file"),
            repo_id: Some(normalized_repo.to_owned()),
            path: Some(normalized_path),
            detail: parse_optional_detail(&body),
        })
    }

    /// Renames a file or directory (`POST /api2/repos/{repo_id}/{dir|file}/?p={path}`,
    /// form `operation=rename&newname=...`).
    pub async fn rename_entry(
        &self,
        repo_id: &str,
        path: &str,
        new_name: &str,
        is_dir: bool,
    ) -> Result<CloudWriteReceipt, CloudWriteError> {
        let normalized_repo = validate_repo_id(repo_id)?;
        let normalized_path = validate_entry_path(path)?;
        let normalized_name = validate_entry_name(new_name)?;
        let request =
            self.build_rename_entry_request(normalized_repo, &normalized_path, normalized_name, is_dir)?;
        let body = self.dispatch_exclusive(request).await?;
        Ok(CloudWriteReceipt {
            operation: if is_dir {
                String::from("rename_dir")
            } else {
                String::from("rename_file")
            },
            repo_id: Some(normalized_repo.to_owned()),
            path: Some(normalized_path),
            detail: parse_optional_detail(&body),
        })
    }

    /// Requests a one-time upload link (`GET /api2/repos/{repo_id}/upload-link/?p={parent_dir}`).
    pub async fn get_upload_link(
        &self,
        repo_id: &str,
        parent_dir: &str,
    ) -> Result<String, CloudWriteError> {
        let request = self.build_get_upload_link_request(repo_id, parent_dir)?;
        let body = self.dispatch_exclusive(request).await?;
        parse_upload_link(&body)
    }

    /// Uploads raw file bytes via multipart/form-data to a Seafile upload link.
    pub async fn upload_file_bytes(
        &self,
        upload_link: &str,
        parent_dir: &str,
        filename: &str,
        bytes: &[u8],
        replace: bool,
    ) -> Result<CloudUploadResult, CloudWriteError> {
        let boundary = format!("----ThuKitCloudBoundary{}", Uuid::new_v4().simple());
        let normalized_name = validate_entry_name(filename)?;
        let request = self.build_upload_file_request(
            upload_link,
            parent_dir,
            normalized_name,
            bytes,
            replace,
            &boundary,
        )?;
        let body = self.dispatch_exclusive(request).await?;
        parse_upload_response(&body, normalized_name, bytes.len() as u64)
    }

    /// Creates a Seafile share link (`POST /api/v2.1/share-links/`).
    pub async fn create_share_link(
        &self,
        repo_id: &str,
        path: &str,
        password: Option<&str>,
        expire_days: Option<u32>,
        permissions: Option<&CloudSharePermissions>,
    ) -> Result<CloudShareLink, CloudWriteError> {
        let request = self.build_create_share_link_request(
            repo_id,
            path,
            password,
            expire_days,
            permissions,
        )?;
        let body = self.dispatch_exclusive(request).await?;
        parse_share_link(&body)
    }

    /// Deletes a Seafile share link (`DELETE /api/v2.1/share-links/{token}/`).
    pub async fn delete_share_link(&self, token: &str) -> Result<CloudWriteReceipt, CloudWriteError> {
        let normalized_token = validate_share_token(token)?;
        let request = self.build_delete_share_link_request(normalized_token)?;
        let body = self.dispatch_exclusive(request).await?;
        Ok(CloudWriteReceipt {
            operation: String::from("delete_share_link"),
            repo_id: None,
            path: Some(normalized_token.to_owned()),
            detail: parse_optional_detail(&body),
        })
    }

    /// Builds the `POST /api2/repos/{repo_id}/dir/?p={path}` (`operation=mkdir`) request without sending it.
    pub fn build_create_dir_request(
        &self,
        repo_id: &str,
        path: &str,
    ) -> Result<reqwest::Request, CloudWriteError> {
        let repo_id = validate_repo_id(repo_id)?;
        let normalized_path = validate_entry_path(path)?;
        let url = self.endpoint(&format!("/api2/repos/{repo_id}/dir/"))?;
        let builder = self
            .apply_auth_and_csrf(self.transport.client().post(url), true)?
            .header(ACCEPT, "application/json")
            .query(&[("p", normalized_path.as_str())])
            .form(&[("operation", "mkdir")]);
        builder
            .build()
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))
    }

    /// Builds the `DELETE /api2/repos/{repo_id}/dir/?p={path}` request without sending it.
    pub fn build_delete_dir_request(
        &self,
        repo_id: &str,
        path: &str,
    ) -> Result<reqwest::Request, CloudWriteError> {
        let repo_id = validate_repo_id(repo_id)?;
        let normalized_path = validate_entry_path(path)?;
        let url = self.endpoint(&format!("/api2/repos/{repo_id}/dir/"))?;
        let builder = self
            .apply_auth_and_csrf(self.transport.client().delete(url), true)?
            .header(ACCEPT, "application/json")
            .query(&[("p", normalized_path.as_str())]);
        builder
            .build()
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))
    }

    /// Builds the `DELETE /api2/repos/{repo_id}/file/?p={path}` request without sending it.
    pub fn build_delete_file_request(
        &self,
        repo_id: &str,
        path: &str,
    ) -> Result<reqwest::Request, CloudWriteError> {
        let repo_id = validate_repo_id(repo_id)?;
        let normalized_path = validate_entry_path(path)?;
        let url = self.endpoint(&format!("/api2/repos/{repo_id}/file/"))?;
        let builder = self
            .apply_auth_and_csrf(self.transport.client().delete(url), true)?
            .header(ACCEPT, "application/json")
            .query(&[("p", normalized_path.as_str())]);
        builder
            .build()
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))
    }

    /// Builds the `POST /api2/repos/{repo_id}/{dir|file}/?p={path}` rename request without sending it.
    pub fn build_rename_entry_request(
        &self,
        repo_id: &str,
        path: &str,
        new_name: &str,
        is_dir: bool,
    ) -> Result<reqwest::Request, CloudWriteError> {
        let repo_id = validate_repo_id(repo_id)?;
        let normalized_path = validate_entry_path(path)?;
        let new_name = validate_entry_name(new_name)?;
        let kind = if is_dir { "dir" } else { "file" };
        let url = self.endpoint(&format!("/api2/repos/{repo_id}/{kind}/"))?;
        let builder = self
            .apply_auth_and_csrf(self.transport.client().post(url), true)?
            .header(ACCEPT, "application/json")
            .query(&[("p", normalized_path.as_str())])
            .form(&[("operation", "rename"), ("newname", new_name)]);
        builder
            .build()
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))
    }

    /// Builds the `GET /api2/repos/{repo_id}/upload-link/?p={parent_dir}` request without sending it.
    pub fn build_get_upload_link_request(
        &self,
        repo_id: &str,
        parent_dir: &str,
    ) -> Result<reqwest::Request, CloudWriteError> {
        let repo_id = validate_repo_id(repo_id)?;
        let normalized_dir = validate_dir_or_root_path(parent_dir)?;
        let url = self.endpoint(&format!("/api2/repos/{repo_id}/upload-link/"))?;
        let builder = self
            .apply_auth_and_csrf(self.transport.client().get(url), false)?
            .header(ACCEPT, "application/json")
            .query(&[("p", normalized_dir.as_str())]);
        builder
            .build()
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))
    }

    /// Builds the multipart `POST {upload_link}` upload request without sending it.
    pub fn build_upload_file_request(
        &self,
        upload_link: &str,
        parent_dir: &str,
        filename: &str,
        bytes: &[u8],
        replace: bool,
        boundary: &str,
    ) -> Result<reqwest::Request, CloudWriteError> {
        let mut url = validate_upload_link(upload_link)?;
        if !url.query_pairs().any(|(k, _)| k == "ret-json") {
            url.query_pairs_mut().append_pair("ret-json", "1");
        }
        let normalized_dir = validate_dir_or_root_path(parent_dir)?;
        let filename = validate_entry_name(filename)?;
        validate_boundary(boundary)?;
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(CloudWriteError::InvalidInput(
                "file exceeds maximum upload size",
            ));
        }

        let body = encode_multipart_upload(&normalized_dir, filename, bytes, replace, boundary);
        let content_type = format!("multipart/form-data; boundary={boundary}");
        let mut builder = self
            .transport
            .client()
            .post(url)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, content_type)
            .body(body);

        // Attach Authorization header if configured with a token/bearer; seafhttp upload links
        // carry their own one-time token in the path, while cookie-based calls rely on the jar.
        match &self.auth {
            CloudAuth::Token(tok) => {
                let cleaned = tok.trim();
                if !cleaned.is_empty() {
                    let val = HeaderValue::from_str(&format!("Token {cleaned}"))
                        .map_err(|_| CloudWriteError::InvalidInput("invalid token characters"))?;
                    builder = builder.header(AUTHORIZATION, val);
                }
            }
            CloudAuth::Bearer(tok) => {
                let cleaned = tok.trim();
                if !cleaned.is_empty() {
                    let val = HeaderValue::from_str(&format!("Bearer {cleaned}")).map_err(
                        |_| CloudWriteError::InvalidInput("invalid bearer token characters"),
                    )?;
                    builder = builder.header(AUTHORIZATION, val);
                }
            }
            CloudAuth::Anonymous | CloudAuth::SessionCookie => {}
        }

        builder
            .build()
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))
    }

    /// Builds the `POST /api/v2.1/share-links/` JSON request without sending it.
    pub fn build_create_share_link_request(
        &self,
        repo_id: &str,
        path: &str,
        password: Option<&str>,
        expire_days: Option<u32>,
        permissions: Option<&CloudSharePermissions>,
    ) -> Result<reqwest::Request, CloudWriteError> {
        let payload = build_create_share_link_payload(
            repo_id,
            path,
            password,
            expire_days,
            permissions,
        )?;
        let url = self.endpoint(CLOUD_SHARE_LINKS_PATH)?;
        let serialized = serde_json::to_string(&payload)
            .map_err(|err| CloudWriteError::Parse(err.to_string()))?;
        let builder = self
            .apply_auth_and_csrf(self.transport.client().post(url), true)?
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .body(serialized);
        builder
            .build()
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))
    }

    /// Builds the `DELETE /api/v2.1/share-links/{token}/` request without sending it.
    pub fn build_delete_share_link_request(
        &self,
        token: &str,
    ) -> Result<reqwest::Request, CloudWriteError> {
        let token = validate_share_token(token)?;
        let url = self.endpoint(&format!("{CLOUD_SHARE_LINKS_PATH}{token}/"))?;
        let builder = self
            .apply_auth_and_csrf(self.transport.client().delete(url), true)?
            .header(ACCEPT, "application/json");
        builder
            .build()
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))
    }

    fn endpoint(&self, path: &str) -> Result<Url, CloudWriteError> {
        self.base_url
            .join(path)
            .map_err(|err| CloudWriteError::InvalidBaseUrl(err.to_string()))
    }

    fn resolve_csrf_token(&self) -> Option<String> {
        if let Some(token) = &self.csrf_token {
            return Some(token.clone());
        }
        let header = self.transport.cookie_jar().cookies(&self.base_url)?;
        let raw = header.to_str().ok()?;
        extract_cookie_value(raw, CLOUD_CSRF_COOKIE_NAME)
            .or_else(|| extract_cookie_value(raw, LEGACY_CSRF_COOKIE_NAME))
    }

    fn apply_auth_and_csrf(
        &self,
        mut builder: reqwest::RequestBuilder,
        is_mutating: bool,
    ) -> Result<reqwest::RequestBuilder, CloudWriteError> {
        match &self.auth {
            CloudAuth::Anonymous => return Err(CloudWriteError::Unauthorized),
            CloudAuth::Token(tok) => {
                let cleaned = tok.trim();
                if cleaned.is_empty() {
                    return Err(CloudWriteError::Unauthorized);
                }
                let val = HeaderValue::from_str(&format!("Token {cleaned}"))
                    .map_err(|_| CloudWriteError::InvalidInput("invalid token characters"))?;
                builder = builder.header(AUTHORIZATION, val);
            }
            CloudAuth::Bearer(tok) => {
                let cleaned = tok.trim();
                if cleaned.is_empty() {
                    return Err(CloudWriteError::Unauthorized);
                }
                let val = HeaderValue::from_str(&format!("Bearer {cleaned}"))
                    .map_err(|_| CloudWriteError::InvalidInput("invalid bearer token characters"))?;
                builder = builder.header(AUTHORIZATION, val);
            }
            CloudAuth::SessionCookie => {
                if is_mutating {
                    if let Some(csrf) = self.resolve_csrf_token() {
                        let csrf_name = HeaderName::from_static("x-csrftoken");
                        let csrf_val = HeaderValue::from_str(&csrf).map_err(|_| {
                            CloudWriteError::InvalidInput("invalid csrf token characters")
                        })?;
                        builder = builder.header(csrf_name, csrf_val);
                    }
                    let origin_str = self.base_url.origin().ascii_serialization();
                    if origin_str != "null" {
                        let origin_val = HeaderValue::from_str(&origin_str)
                            .map_err(|err| CloudWriteError::InvalidBaseUrl(err.to_string()))?;
                        builder = builder.header(ORIGIN, origin_val);
                    }
                    let referer_url = self.endpoint("/")?;
                    let referer_val = HeaderValue::from_str(referer_url.as_str())
                        .map_err(|err| CloudWriteError::InvalidBaseUrl(err.to_string()))?;
                    builder = builder.header(REFERER, referer_val);
                }
            }
        }
        Ok(builder)
    }

    async fn dispatch_exclusive(
        &self,
        request: reqwest::Request,
    ) -> Result<String, CloudWriteError> {
        let response = self
            .transport
            .execute_once_exclusive(self.transport.client(), request)
            .await
            .map_err(|err| CloudWriteError::Transport(TransportError::Request(err)))?;
        let status = response.status();
        let final_url = response.url().clone();
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| final_url.join(v).ok());

        if looks_like_login_url(&final_url) || location.as_ref().is_some_and(looks_like_login_url) {
            return Err(CloudWriteError::Unauthorized);
        }
        if status == StatusCode::MOVED_PERMANENTLY
            && location
                .as_ref()
                .is_some_and(|loc| loc.origin() != self.base_url.origin())
        {
            return Err(CloudWriteError::HttpStatus {
                status,
                detail: Some(String::from("unexpected cross-origin redirect")),
            });
        }

        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|err| CloudWriteError::Transport(TransportError::Decode(err)))?;
        if body.len() > MAX_RESPONSE_BYTES {
            return Err(CloudWriteError::ResponseTooLarge);
        }
        classify_cloud_write_status(status, &body)?;
        Ok(body)
    }
}

/// Builds the JSON payload for `POST /api/v2.1/share-links/`.
pub fn build_create_share_link_payload(
    repo_id: &str,
    path: &str,
    password: Option<&str>,
    expire_days: Option<u32>,
    permissions: Option<&CloudSharePermissions>,
) -> Result<Value, CloudWriteError> {
    let repo_id = validate_repo_id(repo_id)?;
    let normalized_path = validate_dir_or_root_path(path)?;

    let mut map = Map::new();
    map.insert(String::from("repo_id"), Value::String(repo_id.to_owned()));
    map.insert(String::from("path"), Value::String(normalized_path));

    if let Some(pwd) = password {
        let trimmed = pwd.trim();
        if trimmed.is_empty() || trimmed.bytes().any(|b| b.is_ascii_control()) {
            return Err(CloudWriteError::InvalidInput(
                "share link password must be non-empty and contain no control characters",
            ));
        }
        map.insert(String::from("password"), Value::String(trimmed.to_owned()));
    }

    if let Some(days) = expire_days {
        if days == 0 {
            return Err(CloudWriteError::InvalidInput(
                "expire_days must be greater than zero",
            ));
        }
        map.insert(String::from("expire_days"), json!(days));
    }

    if let Some(perms) = permissions {
        map.insert(
            String::from("permissions"),
            json!({
                "can_edit": perms.can_edit,
                "can_download": perms.can_download,
                "can_upload": perms.can_upload,
            }),
        );
    }

    Ok(Value::Object(map))
}

/// Encodes a Seafile `seafhttp/upload-api` multipart/form-data request body.
pub fn encode_multipart_upload(
    parent_dir: &str,
    filename: &str,
    bytes: &[u8],
    replace: bool,
    boundary: &str,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 512);
    let safe_filename = filename.replace('"', "_");

    append_text_part(&mut body, boundary, "parent_dir", parent_dir);
    append_text_part(&mut body, boundary, "replace", if replace { "1" } else { "0" });

    body.extend_from_slice(b"--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"file\"; filename=\"");
    body.extend_from_slice(safe_filename.as_bytes());
    body.extend_from_slice(b"\"\r\nContent-Type: application/octet-stream\r\n\r\n");
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(b"--\r\n");

    body
}

fn append_text_part(body: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    body.extend_from_slice(b"--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"");
    body.extend_from_slice(name.as_bytes());
    body.extend_from_slice(b"\"\r\n\r\n");
    body.extend_from_slice(value.as_bytes());
    body.extend_from_slice(b"\r\n");
}

/// Validates a Seafile repository identifier.
pub fn validate_repo_id(repo_id: &str) -> Result<&str, CloudWriteError> {
    let trimmed = repo_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(CloudWriteError::InvalidInput(
            "repo_id must be a non-empty alphanumeric/hyphen identifier",
        ));
    }
    Ok(trimmed)
}

/// Validates a Seafile path that must point to a non-root file or directory.
/// Rejects empty paths, root `/`, path traversal segments (`..` or `.`), backslashes, and control characters.
pub fn validate_entry_path(path: &str) -> Result<String, CloudWriteError> {
    let normalized = validate_dir_or_root_path(path)?;
    if normalized == "/" {
        return Err(CloudWriteError::InvalidInput(
            "entry path must not be the library root '/'",
        ));
    }
    Ok(normalized)
}

/// Validates a Seafile directory or file path where library root `/` is permitted.
/// Rejects empty paths, path traversal (`..` or `.`), backslashes, and control characters.
pub fn validate_dir_or_root_path(path: &str) -> Result<String, CloudWriteError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(CloudWriteError::InvalidInput("path must not be empty"));
    }
    if trimmed.bytes().any(|b| b == b'\0' || b.is_ascii_control()) {
        return Err(CloudWriteError::InvalidInput(
            "path must not contain control characters",
        ));
    }
    if trimmed.contains('\\') {
        return Err(CloudWriteError::InvalidInput(
            "path must use forward slashes only",
        ));
    }

    let mut segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." {
            return Err(CloudWriteError::InvalidInput(
                "path must not contain '.' or '..' traversal segments",
            ));
        }
        segments.push(seg);
    }

    if segments.is_empty() {
        Ok(String::from("/"))
    } else {
        Ok(format!("/{}", segments.join("/")))
    }
}

/// Validates a single entry name (for `rename_entry` or `upload_file_bytes`).
pub fn validate_entry_name(name: &str) -> Result<&str, CloudWriteError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ENTRY_NAME_LEN {
        return Err(CloudWriteError::InvalidInput(
            "name must be non-empty and at most 255 bytes",
        ));
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.bytes().any(|b| b == b'\0' || b.is_ascii_control())
    {
        return Err(CloudWriteError::InvalidInput(
            "name must be a single path segment without slashes, traversal, or control characters",
        ));
    }
    Ok(trimmed)
}

/// Validates a Seafile share-link token.
pub fn validate_share_token(token: &str) -> Result<&str, CloudWriteError> {
    let trimmed = token.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_SHARE_TOKEN_LEN
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(CloudWriteError::InvalidInput(
            "share link token must be a non-empty alphanumeric/hyphen identifier",
        ));
    }
    Ok(trimmed)
}

fn validate_upload_link(upload_link: &str) -> Result<Url, CloudWriteError> {
    let trimmed = upload_link.trim();
    if trimmed.is_empty() {
        return Err(CloudWriteError::InvalidInput(
            "upload_link must not be empty",
        ));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|_| CloudWriteError::InvalidInput("upload_link must be a valid URL"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(CloudWriteError::InvalidInput(
            "upload_link must use http or https",
        ));
    }
    Ok(parsed)
}

fn validate_boundary(boundary: &str) -> Result<(), CloudWriteError> {
    if boundary.is_empty()
        || boundary.len() > 70
        || !boundary
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(CloudWriteError::InvalidInput(
            "invalid multipart boundary",
        ));
    }
    Ok(())
}

/// Classifies HTTP status codes and response bodies for Seafile write endpoints.
pub fn classify_cloud_write_status(status: StatusCode, body: &str) -> Result<(), CloudWriteError> {
    if looks_like_login_html(body) {
        return Err(CloudWriteError::Unauthorized);
    }
    if status.is_success() || status == StatusCode::MOVED_PERMANENTLY {
        return Ok(());
    }
    let detail = extract_error_detail(body);
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(CloudWriteError::Unauthorized),
        StatusCode::NOT_FOUND => Err(CloudWriteError::NotFound {
            message: detail.unwrap_or_else(|| String::from("resource not found")),
        }),
        _ => Err(CloudWriteError::HttpStatus { status, detail }),
    }
}

/// Parses `GET /api2/repos/{repo_id}/upload-link/?p={parent_dir}` which returns a JSON URL string.
pub fn parse_upload_link(body: &str) -> Result<String, CloudWriteError> {
    let val: Value =
        serde_json::from_str(body).map_err(|err| CloudWriteError::Parse(err.to_string()))?;
    let raw = val
        .as_str()
        .ok_or_else(|| {
            CloudWriteError::Parse(String::from("upload link payload is not a JSON string"))
        })?
        .trim();
    let parsed = Url::parse(raw)
        .map_err(|err| CloudWriteError::Parse(format!("invalid upload URL: {err}")))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(CloudWriteError::Parse(String::from(
            "upload URL must use http or https",
        )));
    }
    Ok(parsed.to_string())
}

/// Parses a Seafile `seafhttp/upload-api` response (JSON array, JSON object, JSON string, or plain text ID).
pub fn parse_upload_response(
    body: &str,
    fallback_name: &str,
    fallback_size: u64,
) -> Result<CloudUploadResult, CloudWriteError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(CloudWriteError::Parse(String::from(
            "empty upload response body",
        )));
    }

    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        match val {
            Value::Array(items) => {
                let first = items.first().and_then(Value::as_object).ok_or_else(|| {
                    CloudWriteError::Parse(String::from(
                        "upload JSON array response missing file object",
                    ))
                })?;
                let id = str_field(first, "id").filter(|s| !s.is_empty());
                let name = str_field(first, "name")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| fallback_name.to_owned());
                let size = first
                    .get("size")
                    .and_then(Value::as_u64)
                    .unwrap_or(fallback_size);
                return Ok(CloudUploadResult {
                    id,
                    name,
                    size,
                    raw_response: trimmed.to_owned(),
                });
            }
            Value::Object(obj) => {
                if let Some(err_msg) = str_field(&obj, "error")
                    .or_else(|| str_field(&obj, "error_msg"))
                    .filter(|s| !s.is_empty())
                {
                    return Err(CloudWriteError::Parse(err_msg));
                }
                let id = str_field(&obj, "id").filter(|s| !s.is_empty());
                let name = str_field(&obj, "name")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| fallback_name.to_owned());
                let size = obj
                    .get("size")
                    .and_then(Value::as_u64)
                    .unwrap_or(fallback_size);
                return Ok(CloudUploadResult {
                    id,
                    name,
                    size,
                    raw_response: trimmed.to_owned(),
                });
            }
            Value::String(id) => {
                let cleaned = id.trim().to_owned();
                if cleaned.is_empty() {
                    return Err(CloudWriteError::Parse(String::from(
                        "upload response returned empty file id",
                    )));
                }
                return Ok(CloudUploadResult {
                    id: Some(cleaned),
                    name: fallback_name.to_owned(),
                    size: fallback_size,
                    raw_response: trimmed.to_owned(),
                });
            }
            _ => {
                return Err(CloudWriteError::Parse(String::from(
                    "unexpected JSON type in upload response",
                )));
            }
        }
    }

    // Seafile's default upload-api without `ret-json=1` returns a plain-text object ID.
    Ok(CloudUploadResult {
        id: Some(trimmed.to_owned()),
        name: fallback_name.to_owned(),
        size: fallback_size,
        raw_response: trimmed.to_owned(),
    })
}

/// Parses a single share link object returned by `POST /api/v2.1/share-links/`.
pub fn parse_share_link(body: &str) -> Result<CloudShareLink, CloudWriteError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| CloudWriteError::Parse(err.to_string()))?;
    let obj = root
        .as_object()
        .ok_or_else(|| CloudWriteError::Parse(String::from("share link payload is not an object")))?;

    let token = str_field(obj, "token")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CloudWriteError::Parse(String::from("share link missing token")))?;
    let link = str_field(obj, "link").unwrap_or_default();
    let repo_id = str_field(obj, "repo_id").unwrap_or_default();
    let repo_name = str_field(obj, "repo_name").filter(|s| !s.is_empty());
    let path = str_field(obj, "path").unwrap_or_default();
    let obj_name = str_field(obj, "obj_name").filter(|s| !s.is_empty());
    let is_dir = obj.get("is_dir").and_then(Value::as_bool).unwrap_or(false);
    let is_expired = obj
        .get("is_expired")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let expire_date = str_field(obj, "expire_date").filter(|s| !s.is_empty());
    let ctime = str_field(obj, "ctime").filter(|s| !s.is_empty());
    let view_cnt = obj.get("view_cnt").and_then(Value::as_u64).unwrap_or(0);
    let username = str_field(obj, "username").filter(|s| !s.is_empty());

    let perms_obj = obj.get("permissions").and_then(Value::as_object);
    let permissions = CloudSharePermissions {
        can_edit: perms_obj
            .and_then(|p| p.get("can_edit"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_download: perms_obj
            .and_then(|p| p.get("can_download"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
        can_upload: perms_obj
            .and_then(|p| p.get("can_upload"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };

    Ok(CloudShareLink {
        token,
        link,
        repo_id,
        repo_name,
        path,
        obj_name,
        is_dir,
        is_expired,
        expire_date,
        ctime,
        view_cnt,
        username,
        permissions,
    })
}

fn extract_cookie_value(cookie_header: &str, name: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        if k.trim().eq_ignore_ascii_case(name) {
            let val = v.trim();
            if !val.is_empty() {
                return Some(val.to_owned());
            }
        }
    }
    None
}

fn looks_like_login_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.contains("/accounts/login") || path.contains("/oauth/login") || path.starts_with("/sso/")
}

fn looks_like_login_html(body: &str) -> bool {
    let trimmed = body.trim_start();
    if !(trimmed.starts_with("<!DOCTYPE html")
        || trimmed.starts_with("<!doctype html")
        || trimmed.starts_with("<html"))
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("/accounts/login")
        || lower.contains("oauth.tsinghua.edu.cn")
        || lower.contains("name=\"password\"")
}

fn extract_error_detail(body: &str) -> Option<String> {
    let val: Value = serde_json::from_str(body).ok()?;
    let obj = val.as_object()?;
    str_field(obj, "detail")
        .or_else(|| str_field(obj, "error_msg"))
        .or_else(|| str_field(obj, "error"))
        .filter(|s| !s.is_empty())
}

fn parse_optional_detail(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(Value::String(s)) = serde_json::from_str::<Value>(trimmed) {
        let cleaned = s.trim();
        return (!cleaned.is_empty()).then(|| cleaned.to_owned());
    }
    Some(trimmed.to_owned())
}

fn str_field(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token_adapter() -> CloudWriteAdapter {
        CloudWriteAdapter::with_auth(CloudAuth::Token(String::from("test-api-token-123")))
            .expect("adapter")
    }

    fn cookie_adapter_with_jar() -> CloudWriteAdapter {
        let transport =
            CampusHttpTransport::with_timeout(DEFAULT_USER_AGENT, DEFAULT_TIMEOUT).expect("transport");
        let base = Url::parse(CLOUD_BASE_URL).expect("base url");
        transport
            .cookie_jar()
            .add_cookie_str("sessionid=sess-abc; Path=/; Secure", &base);
        transport
            .cookie_jar()
            .add_cookie_str("csrftoken=csrf-xyz-789; Path=/; Secure", &base);
        CloudWriteAdapter::with_transport(transport, CLOUD_BASE_URL, CloudAuth::SessionCookie)
            .expect("adapter")
    }

    #[test]
    fn build_create_dir_request_sets_url_auth_and_form() {
        let adapter = token_adapter();
        let req = adapter
            .build_create_dir_request("repo-01", "courses/2026")
            .expect("create_dir request");
        assert_eq!(req.method(), reqwest::Method::POST);
        assert_eq!(
            req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api2/repos/repo-01/dir/?p=%2Fcourses%2F2026"
        );
        assert_eq!(
            req.headers().get(AUTHORIZATION).and_then(|v| v.to_str().ok()),
            Some("Token test-api-token-123")
        );
        let body = req
            .body()
            .and_then(|b| b.as_bytes())
            .expect("form body bytes");
        assert_eq!(std::str::from_utf8(body).unwrap(), "operation=mkdir");
    }

    #[test]
    fn build_delete_dir_and_file_requests() {
        let adapter = token_adapter();

        let dir_req = adapter
            .build_delete_dir_request("repo-01", "/old_dir")
            .expect("delete_dir");
        assert_eq!(dir_req.method(), reqwest::Method::DELETE);
        assert_eq!(
            dir_req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api2/repos/repo-01/dir/?p=%2Fold_dir"
        );

        let file_req = adapter
            .build_delete_file_request("repo-01", "/docs/report.pdf")
            .expect("delete_file");
        assert_eq!(file_req.method(), reqwest::Method::DELETE);
        assert_eq!(
            file_req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api2/repos/repo-01/file/?p=%2Fdocs%2Freport.pdf"
        );
    }

    #[test]
    fn build_rename_entry_request_handles_dir_and_file() {
        let adapter = token_adapter();

        let dir_req = adapter
            .build_rename_entry_request("repo-01", "/drafts", "archive", true)
            .expect("rename dir");
        assert_eq!(dir_req.method(), reqwest::Method::POST);
        assert_eq!(
            dir_req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api2/repos/repo-01/dir/?p=%2Fdrafts"
        );
        let dir_body = std::str::from_utf8(dir_req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(dir_body, "operation=rename&newname=archive");

        let file_req = adapter
            .build_rename_entry_request("repo-01", "/notes/a.md", "b.md", false)
            .expect("rename file");
        assert_eq!(
            file_req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api2/repos/repo-01/file/?p=%2Fnotes%2Fa.md"
        );
        let file_body = std::str::from_utf8(file_req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(file_body, "operation=rename&newname=b.md");
    }

    #[test]
    fn session_cookie_attaches_csrf_token_from_jar_and_referer() {
        let adapter = cookie_adapter_with_jar();
        let req = adapter
            .build_create_dir_request("repo-01", "/notes")
            .expect("create_dir");
        assert!(req.headers().get(AUTHORIZATION).is_none());
        assert_eq!(
            req.headers().get("x-csrftoken").and_then(|v| v.to_str().ok()),
            Some("csrf-xyz-789")
        );
        assert_eq!(
            req.headers().get(ORIGIN).and_then(|v| v.to_str().ok()),
            Some("https://cloud.tsinghua.edu.cn")
        );
        assert_eq!(
            req.headers().get(REFERER).and_then(|v| v.to_str().ok()),
            Some("https://cloud.tsinghua.edu.cn/")
        );
    }

    #[test]
    fn session_cookie_prefers_seafile_sfcsrftoken_over_legacy_csrftoken() {
        let transport =
            CampusHttpTransport::with_timeout(DEFAULT_USER_AGENT, DEFAULT_TIMEOUT).expect("transport");
        let base = Url::parse(CLOUD_BASE_URL).expect("base url");
        transport
            .cookie_jar()
            .add_cookie_str("sessionid=sess-abc; Path=/; Secure", &base);
        transport
            .cookie_jar()
            .add_cookie_str("csrftoken=legacy-csrf; Path=/; Secure", &base);
        transport
            .cookie_jar()
            .add_cookie_str("sfcsrftoken=seafile-csrf-real; Path=/; Secure", &base);
        let adapter =
            CloudWriteAdapter::with_transport(transport, CLOUD_BASE_URL, CloudAuth::SessionCookie)
                .expect("adapter");
        let req = adapter
            .build_create_dir_request("repo-01", "/THUdo")
            .expect("create_dir");
        assert_eq!(
            req.headers().get("x-csrftoken").and_then(|v| v.to_str().ok()),
            Some("seafile-csrf-real")
        );
    }

    #[test]
    fn anonymous_auth_is_rejected_for_writes() {
        let adapter = CloudWriteAdapter::with_auth(CloudAuth::Anonymous).expect("adapter");
        let err = adapter
            .build_create_dir_request("repo-01", "/notes")
            .unwrap_err();
        assert!(matches!(err, CloudWriteError::Unauthorized));
    }

    #[test]
    fn build_get_upload_link_allows_root_and_subdir() {
        let adapter = token_adapter();
        let root_req = adapter
            .build_get_upload_link_request("repo-01", "/")
            .expect("root upload link");
        assert_eq!(root_req.method(), reqwest::Method::GET);
        assert_eq!(
            root_req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api2/repos/repo-01/upload-link/?p=%2F"
        );

        let sub_req = adapter
            .build_get_upload_link_request("repo-01", "hw/week1")
            .expect("subdir upload link");
        assert_eq!(
            sub_req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api2/repos/repo-01/upload-link/?p=%2Fhw%2Fweek1"
        );
    }

    #[test]
    fn build_upload_file_request_encodes_multipart_fields() {
        let adapter = token_adapter();
        let link = "https://cloud.tsinghua.edu.cn/seafhttp/upload-api/upload-token-1";
        let req = adapter
            .build_upload_file_request(link, "/docs", "hello.txt", b"hello world", true, "TESTBOUNDARY")
            .expect("upload request");
        assert_eq!(req.method(), reqwest::Method::POST);
        assert_eq!(
            req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/seafhttp/upload-api/upload-token-1?ret-json=1"
        );
        assert_eq!(
            req.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("multipart/form-data; boundary=TESTBOUNDARY")
        );
        let body = std::str::from_utf8(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(body.contains("name=\"parent_dir\"\r\n\r\n/docs\r\n"));
        assert!(body.contains("name=\"replace\"\r\n\r\n1\r\n"));
        assert!(body.contains("name=\"file\"; filename=\"hello.txt\""));
        assert!(body.contains("\r\n\r\nhello world\r\n--TESTBOUNDARY--\r\n"));

        // Existing ret-json query parameter must not be duplicated.
        let link_with_ret =
            "https://cloud.tsinghua.edu.cn/seafhttp/upload-api/upload-token-1?ret-json=1";
        let req2 = adapter
            .build_upload_file_request(
                link_with_ret,
                "/",
                "hello.txt",
                b"hi",
                false,
                "TESTBOUNDARY",
            )
            .expect("upload request with existing ret-json");
        assert_eq!(req2.url().as_str(), link_with_ret);
    }

    #[test]
    fn build_create_and_delete_share_link_requests() {
        let adapter = token_adapter();
        let perms = CloudSharePermissions {
            can_edit: false,
            can_download: true,
            can_upload: false,
        };
        let create_req = adapter
            .build_create_share_link_request("repo-01", "/paper.pdf", Some("pass1234"), Some(7), Some(&perms))
            .expect("create share link");
        assert_eq!(create_req.method(), reqwest::Method::POST);
        assert_eq!(
            create_req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api/v2.1/share-links/"
        );
        let payload: Value =
            serde_json::from_slice(create_req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(payload["repo_id"], "repo-01");
        assert_eq!(payload["path"], "/paper.pdf");
        assert_eq!(payload["password"], "pass1234");
        assert_eq!(payload["expire_days"], 7);
        assert_eq!(payload["permissions"]["can_download"], true);
        assert_eq!(payload["permissions"]["can_edit"], false);

        let del_req = adapter
            .build_delete_share_link_request("abcd1234ef")
            .expect("delete share link");
        assert_eq!(del_req.method(), reqwest::Method::DELETE);
        assert_eq!(
            del_req.url().as_str(),
            "https://cloud.tsinghua.edu.cn/api/v2.1/share-links/abcd1234ef/"
        );
    }

    #[test]
    fn input_validation_rejects_empty_root_and_path_traversal() {
        let adapter = token_adapter();

        assert!(matches!(
            adapter.build_create_dir_request("repo-01", ""),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_create_dir_request("repo-01", "/"),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_delete_file_request("repo-01", "/a/../secret"),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_get_upload_link_request("repo-01", "../escape"),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_get_upload_link_request("repo-01", ""),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_rename_entry_request("repo-01", "/a.txt", "../b.txt", false),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_rename_entry_request("repo-01", "/a.txt", "sub/b.txt", false),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_create_dir_request("../bad", "/ok"),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_delete_share_link_request("bad/token"),
            Err(CloudWriteError::InvalidInput(_))
        ));
        assert!(matches!(
            adapter.build_create_share_link_request("repo-01", "/a.pdf", None, Some(0), None),
            Err(CloudWriteError::InvalidInput(_))
        ));
    }

    #[test]
    fn parse_upload_link_and_upload_responses() {
        let link = parse_upload_link(
            r#""https://cloud.tsinghua.edu.cn/seafhttp/upload-api/abc-123""#,
        )
        .expect("upload link");
        assert_eq!(
            link,
            "https://cloud.tsinghua.edu.cn/seafhttp/upload-api/abc-123"
        );

        let arr_res = parse_upload_response(
            r#"[{"name":"notes.txt","id":"0123456789abcdef","size":42}]"#,
            "fallback.txt",
            10,
        )
        .expect("array upload response");
        assert_eq!(arr_res.id.as_deref(), Some("0123456789abcdef"));
        assert_eq!(arr_res.name, "notes.txt");
        assert_eq!(arr_res.size, 42);

        let plain_res = parse_upload_response("deadbeef01234567", "notes.txt", 11)
            .expect("plain upload response");
        assert_eq!(plain_res.id.as_deref(), Some("deadbeef01234567"));
        assert_eq!(plain_res.name, "notes.txt");
        assert_eq!(plain_res.size, 11);
    }

    #[test]
    fn parse_share_link_response_extracts_fields() {
        let raw = r#"{
            "token": "tok998877",
            "link": "https://cloud.tsinghua.edu.cn/f/tok998877/",
            "repo_id": "repo-01",
            "repo_name": "My Library",
            "path": "/paper.pdf",
            "obj_name": "paper.pdf",
            "is_dir": false,
            "is_expired": false,
            "expire_date": "2026-12-20T00:00:00+08:00",
            "view_cnt": 0,
            "permissions": {"can_edit": false, "can_download": true, "can_upload": false}
        }"#;
        let parsed = parse_share_link(raw).expect("share link");
        assert_eq!(parsed.token, "tok998877");
        assert_eq!(parsed.repo_id, "repo-01");
        assert_eq!(parsed.path, "/paper.pdf");
        assert!(parsed.permissions.can_download);
        assert!(!parsed.permissions.can_edit);
    }

    #[test]
    fn classify_status_detects_auth_expired_not_found_and_html_login() {
        assert!(matches!(
            classify_cloud_write_status(
                StatusCode::UNAUTHORIZED,
                r#"{"detail":"Invalid token."}"#
            ),
            Err(CloudWriteError::Unauthorized)
        ));
        assert!(matches!(
            classify_cloud_write_status(
                StatusCode::FORBIDDEN,
                r#"{"detail":"Authentication credentials were not provided."}"#
            ),
            Err(CloudWriteError::Unauthorized)
        ));
        assert!(matches!(
            classify_cloud_write_status(
                StatusCode::OK,
                "<!DOCTYPE html><html><body><form action=\"/accounts/login/\"></form></body></html>"
            ),
            Err(CloudWriteError::Unauthorized)
        ));
        assert!(matches!(
            classify_cloud_write_status(
                StatusCode::NOT_FOUND,
                r#"{"error_msg":"File not found."}"#
            ),
            Err(CloudWriteError::NotFound { .. })
        ));
        assert!(classify_cloud_write_status(StatusCode::CREATED, r#""success""#).is_ok());
    }
}
