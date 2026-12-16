//! Tsinghua Cloud Drive (清华云盘, `https://cloud.tsinghua.edu.cn/`) read adapter
//! targeting Seafile Pro Web API v2 / v2.1.
//!
//! ## Verified Live Endpoints (`cloud.tsinghua.edu.cn`, Seafile Pro `11.0.21`)
//!
//! * **Public (no authentication required)**:
//!   - `GET /api2/server-info/` -> `{"version": "11.0.21", "encrypted_library_version": 2, "features": ["seafile-basic", "seafile-pro", "file-search"]}`
//! * **Authenticated** (accepts Seafile `Authorization: Token <api_token>`,
//!   `Authorization: Bearer <token>`, or a browser `sessionid` cookie established
//!   via Tsinghua OAuth SSO: `/accounts/login/` -> `/sso/` -> `/oauth/login/` ->
//!   `https://oauth.tsinghua.edu.cn/thu-oauth/auth?client_id=YPXT&...`; unauthenticated
//!   calls return HTTP `403` `{"detail":"Authentication credentials were not provided."}`):
//!   - `GET /api2/repos/` — list accessible libraries (`list_libraries`)
//!   - `GET /api2/repos/{repo_id}/dir/?p={path}` — list directory entries (`list_directory`)
//!   - `GET /api/v2.1/search-file/?q={query}` — full-text / filename search (`search_files`)
//!   - `GET /api2/repos/{repo_id}/file/?p={path}` — resolve temporary download URL (`file_download_link`)
//!   - `GET /api/v2.1/share-links/` — list share links (`list_share_links`)

use std::{fmt, time::Duration};

use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, AUTHORIZATION, HeaderValue, LOCATION},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for Tsinghua Cloud Drive (Seafile Pro).
pub const CLOUD_BASE_URL: &str = "https://cloud.tsinghua.edu.cn";

/// Public server information endpoint (`GET`, no auth).
pub const CLOUD_SERVER_INFO_PATH: &str = "/api2/server-info/";
/// Libraries list endpoint (`GET`, authenticated).
pub const CLOUD_REPOS_PATH: &str = "/api2/repos/";
/// Seafile Pro file search endpoint (`GET`, authenticated).
pub const CLOUD_SEARCH_FILE_PATH: &str = "/api2/search/";
/// Share links list endpoint (`GET`, authenticated).
pub const CLOUD_SHARE_LINKS_PATH: &str = "/api/v2.1/share-links/";
/// Account info endpoint (`GET`, authenticated).
pub const CLOUD_ACCOUNT_INFO_PATH: &str = "/api2/account/info/";
/// Web SSO login entry (`GET`, redirects to `/sso/` -> `/oauth/login/` -> Tsinghua OAuth).
pub const CLOUD_SSO_LOGIN_PATH: &str = "/accounts/login/";

const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Authentication mode for [`CloudAdapter`].
#[derive(Clone, PartialEq, Eq, Default)]
pub enum CloudAuth {
    /// No credentials (only public endpoints like `server_info` will succeed).
    #[default]
    Anonymous,
    /// Seafile Web API v2 token (`Authorization: Token <token>`).
    Token(String),
    /// Bearer token (`Authorization: Bearer <token>`).
    Bearer(String),
    /// Relies on cookies (e.g. `sessionid`) already stored in [`CampusHttpTransport`].
    SessionCookie,
}

impl fmt::Debug for CloudAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Anonymous => write!(f, "CloudAuth::Anonymous"),
            Self::Token(_) => write!(f, "CloudAuth::Token(<redacted>)"),
            Self::Bearer(_) => write!(f, "CloudAuth::Bearer(<redacted>)"),
            Self::SessionCookie => write!(f, "CloudAuth::SessionCookie"),
        }
    }
}

/// Public server metadata from `GET /api2/server-info/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudServerInfo {
    pub version: String,
    pub encrypted_library_version: Option<u32>,
    pub features: Vec<String>,
}

/// One Seafile library (repository) from `GET /api2/repos/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudLibrary {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub owner_name: Option<String>,
    pub size: u64,
    /// Last modification Unix timestamp in seconds.
    pub mtime: i64,
    /// Permission string (`"rw"`, `"r"`, etc.).
    pub permission: String,
    pub encrypted: bool,
    /// Library type (`"repo"`, `"mine"`, `"shared"`, `"group"`, etc.).
    pub repo_type: String,
    pub root: Option<String>,
    pub version: Option<u32>,
}

/// One file or directory entry from `GET /api2/repos/{repo_id}/dir/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudDirEntry {
    pub id: String,
    pub name: String,
    /// `"file"` or `"dir"`.
    pub entry_type: String,
    /// File size in bytes (`None` for directories).
    pub size: Option<u64>,
    /// Last modification Unix timestamp in seconds.
    pub mtime: i64,
    pub permission: Option<String>,
    pub modifier_email: Option<String>,
    pub modifier_name: Option<String>,
    pub parent_dir: Option<String>,
}

/// One search match from `GET /api/v2.1/search-file/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudSearchHit {
    pub repo_id: String,
    pub repo_name: Option<String>,
    pub fullpath: String,
    pub name: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub mtime: Option<i64>,
    pub content_highlight: Option<String>,
}

/// Paginated search results from `GET /api/v2.1/search-file/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudSearchPage {
    pub query: String,
    pub total: u64,
    pub has_more: bool,
    pub results: Vec<CloudSearchHit>,
}

/// Permissions attached to a Seafile share link.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CloudSharePermissions {
    pub can_edit: bool,
    pub can_download: bool,
    pub can_upload: bool,
}

/// One share link from `GET /api/v2.1/share-links/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudShareLink {
    pub token: String,
    pub link: String,
    pub repo_id: String,
    pub repo_name: Option<String>,
    pub path: String,
    pub obj_name: Option<String>,
    pub is_dir: bool,
    pub is_expired: bool,
    pub expire_date: Option<String>,
    pub ctime: Option<String>,
    pub view_cnt: u64,
    pub username: Option<String>,
    pub permissions: CloudSharePermissions,
}

/// Errors returned by [`CloudAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum CloudAdapterError {
    #[error("invalid cloud base URL: {0}")]
    InvalidBaseUrl(String),

    #[error("invalid cloud request input: {0}")]
    InvalidInput(&'static str),

    #[error("cloud HTTP request failed")]
    Transport(#[source] TransportError),

    #[error("cloud request requires authentication or token/session is invalid")]
    Unauthorized,

    #[error("cloud resource not found: {message}")]
    NotFound { message: String },

    #[error("cloud request returned HTTP status {status}")]
    HttpStatus {
        status: StatusCode,
        detail: Option<String>,
    },

    #[error("cloud response exceeded size limit")]
    ResponseTooLarge,

    #[error("failed to parse cloud API payload: {0}")]
    Parse(String),
}

impl CloudAdapterError {
    /// Returns `true` if the error indicates missing, invalid, or expired credentials.
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Unauthorized)
    }
}

/// Async client wrapping [`CampusHttpTransport`] for Tsinghua Cloud Drive (Seafile Web API).
pub struct CloudAdapter {
    transport: CampusHttpTransport,
    base_url: Url,
    auth: CloudAuth,
}

impl CloudAdapter {
    /// Creates an anonymous adapter targeting `https://cloud.tsinghua.edu.cn`.
    pub fn new() -> Result<Self, CloudAdapterError> {
        Self::with_auth(CloudAuth::Anonymous)
    }

    /// Creates an adapter targeting `https://cloud.tsinghua.edu.cn` with the given auth mode.
    pub fn with_auth(auth: CloudAuth) -> Result<Self, CloudAdapterError> {
        let transport = CampusHttpTransport::with_timeout(DEFAULT_USER_AGENT, DEFAULT_TIMEOUT)
            .map_err(CloudAdapterError::Transport)?;
        Self::with_transport(transport, CLOUD_BASE_URL, auth)
    }

    /// Creates an adapter wrapping an existing [`CampusHttpTransport`], base URL, and auth mode.
    pub fn with_transport(
        transport: CampusHttpTransport,
        base_url: &str,
        auth: CloudAuth,
    ) -> Result<Self, CloudAdapterError> {
        let parsed = Url::parse(base_url.trim_end_matches('/'))
            .map_err(|err| CloudAdapterError::InvalidBaseUrl(err.to_string()))?;
        Ok(Self {
            transport,
            base_url: parsed,
            auth,
        })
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

    /// Fetches public server metadata (`GET /api2/server-info/`). No auth required.
    pub async fn server_info(&self) -> Result<CloudServerInfo, CloudAdapterError> {
        let url = self.endpoint(CLOUD_SERVER_INFO_PATH)?;
        let request = self
            .transport
            .client()
            .get(url)
            .header(ACCEPT, "application/json");
        let body = self.send_and_read(request).await?;
        parse_server_info(&body)
    }

    /// Lists accessible libraries (`GET /api2/repos/`).
    pub async fn list_libraries(&self) -> Result<Vec<CloudLibrary>, CloudAdapterError> {
        let url = self.endpoint(CLOUD_REPOS_PATH)?;
        let request = self
            .apply_auth(self.transport.client().get(url))?
            .header(ACCEPT, "application/json");
        let body = self.send_and_read(request).await?;
        parse_libraries(&body)
    }

    /// Lists entries in a library directory (`GET /api2/repos/{repo_id}/dir/?p={path}`).
    pub async fn list_directory(
        &self,
        repo_id: &str,
        path: &str,
    ) -> Result<Vec<CloudDirEntry>, CloudAdapterError> {
        let repo_id = validate_repo_id(repo_id)?;
        let normalized_path = normalize_seafile_path(path);
        let url = self.endpoint(&format!("/api2/repos/{repo_id}/dir/"))?;
        let request = self
            .apply_auth(self.transport.client().get(url))?
            .header(ACCEPT, "application/json")
            .query(&[("p", normalized_path.as_str())]);
        let body = self.send_and_read(request).await?;
        parse_dir_entries(&body)
    }

    /// Searches files across libraries (`GET /api/v2.1/search-file/`).
    pub async fn search_files(
        &self,
        query: &str,
        repo_id: Option<&str>,
        page: Option<u32>,
        per_page: Option<u32>,
    ) -> Result<CloudSearchPage, CloudAdapterError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(CloudAdapterError::InvalidInput("search query cannot be empty"));
        }
        let mut params: Vec<(&str, String)> = vec![("q", trimmed.to_owned())];
        if let Some(id) = repo_id {
            params.push(("search_repo", validate_repo_id(id)?.to_owned()));
        } else {
            params.push(("search_repo", "all".to_owned()));
        }
        if let Some(p) = page {
            if p == 0 {
                return Err(CloudAdapterError::InvalidInput("page must be >= 1"));
            }
            params.push(("page", p.to_string()));
        }
        if let Some(pp) = per_page {
            if pp == 0 || pp > 100 {
                return Err(CloudAdapterError::InvalidInput("per_page must be between 1 and 100"));
            }
            params.push(("per_page", pp.to_string()));
        }

        let url = self.endpoint(CLOUD_SEARCH_FILE_PATH)?;
        let request = self
            .apply_auth(self.transport.client().get(url))?
            .header(ACCEPT, "application/json")
            .query(&params);
        let body = self.send_and_read(request).await?;
        parse_search_files(&body, trimmed)
    }

    /// Resolves a temporary direct download URL for a file
    /// (`GET /api2/repos/{repo_id}/file/?p={path}`).
    pub async fn file_download_link(
        &self,
        repo_id: &str,
        path: &str,
        reuse: bool,
    ) -> Result<String, CloudAdapterError> {
        let repo_id = validate_repo_id(repo_id)?;
        let normalized_path = normalize_seafile_path(path);
        if normalized_path == "/" {
            return Err(CloudAdapterError::InvalidInput("file path cannot be root '/'"));
        }
        let mut params = vec![("p", normalized_path.as_str())];
        if reuse {
            params.push(("reuse", "1"));
        }
        let url = self.endpoint(&format!("/api2/repos/{repo_id}/file/"))?;
        let request = self
            .apply_auth(self.transport.client().get(url))?
            .header(ACCEPT, "application/json")
            .query(&params);
        let body = self.send_and_read(request).await?;
        parse_download_link(&body)
    }

    /// Lists share links (`GET /api/v2.1/share-links/`), optionally filtered by
    /// `repo_id` and `path`.
    pub async fn list_share_links(
        &self,
        repo_id: Option<&str>,
        path: Option<&str>,
    ) -> Result<Vec<CloudShareLink>, CloudAdapterError> {
        let mut params: Vec<(&str, String)> = Vec::new();
        if let Some(id) = repo_id {
            params.push(("repo_id", validate_repo_id(id)?.to_owned()));
        }
        if let Some(p) = path {
            params.push(("path", normalize_seafile_path(p)));
        }
        let url = self.endpoint(CLOUD_SHARE_LINKS_PATH)?;
        let request = self
            .apply_auth(self.transport.client().get(url))?
            .header(ACCEPT, "application/json")
            .query(&params);
        let body = self.send_and_read(request).await?;
        parse_share_links(&body)
    }

    fn endpoint(&self, path: &str) -> Result<Url, CloudAdapterError> {
        self.base_url
            .join(path)
            .map_err(|err| CloudAdapterError::InvalidBaseUrl(err.to_string()))
    }

    fn apply_auth(
        &self,
        builder: reqwest::RequestBuilder,
    ) -> Result<reqwest::RequestBuilder, CloudAdapterError> {
        match &self.auth {
            CloudAuth::Anonymous | CloudAuth::SessionCookie => Ok(builder),
            CloudAuth::Token(tok) => {
                let cleaned = tok.trim();
                if cleaned.is_empty() {
                    return Err(CloudAdapterError::Unauthorized);
                }
                let val = HeaderValue::from_str(&format!("Token {cleaned}"))
                    .map_err(|_| CloudAdapterError::InvalidInput("invalid token characters"))?;
                Ok(builder.header(AUTHORIZATION, val))
            }
            CloudAuth::Bearer(tok) => {
                let cleaned = tok.trim();
                if cleaned.is_empty() {
                    return Err(CloudAdapterError::Unauthorized);
                }
                let val = HeaderValue::from_str(&format!("Bearer {cleaned}"))
                    .map_err(|_| CloudAdapterError::InvalidInput("invalid bearer token characters"))?;
                Ok(builder.header(AUTHORIZATION, val))
            }
        }
    }

    async fn send_and_read(
        &self,
        builder: reqwest::RequestBuilder,
    ) -> Result<String, CloudAdapterError> {
        const MAX_TRANSIENT_RETRIES: usize = 2;
        const MAX_REDIRECT_HOPS: usize = 3;
        const BACKOFF_MS: [u64; 2] = [250, 600];

        let mut current = builder;
        let mut redirect_hops = 0usize;
        let mut retry_attempt = 0usize;

        loop {
            let retry_clone = current.try_clone();
            let response = match self.transport.send(current).await {
                Ok(resp) => resp,
                Err(err) => {
                    if retry_attempt < MAX_TRANSIENT_RETRIES
                        && is_transient_cloud_transport_error(&err)
                        && let Some(cloned) = retry_clone
                    {
                        let delay = BACKOFF_MS[retry_attempt.min(BACKOFF_MS.len() - 1)];
                        retry_attempt += 1;
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                        current = cloned;
                        continue;
                    }
                    return Err(CloudAdapterError::Transport(TransportError::Request(err)));
                }
            };

            let status = response.status();
            let resp_url = response.url().clone();

            if status.is_redirection() {
                if let Some(loc) = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|v| v.to_str().ok())
                {
                    if let Ok(target) = resp_url.join(loc) {
                        if looks_like_cloud_login_url(&target) {
                            return Err(CloudAdapterError::Unauthorized);
                        }
                        let same_origin = target.scheme() == self.base_url.scheme()
                            && target.host_str() == self.base_url.host_str()
                            && target.port_or_known_default()
                                == self.base_url.port_or_known_default();
                        if same_origin && redirect_hops < MAX_REDIRECT_HOPS {
                            redirect_hops += 1;
                            current = self
                                .apply_auth(self.transport.client().get(target))?
                                .header(ACCEPT, "application/json");
                            continue;
                        }
                    } else if loc.to_ascii_lowercase().contains("login") {
                        return Err(CloudAdapterError::Unauthorized);
                    }
                }
            }

            if is_transient_cloud_http_status(status)
                && retry_attempt < MAX_TRANSIENT_RETRIES
                && let Some(cloned) = retry_clone
            {
                let delay = BACKOFF_MS[retry_attempt.min(BACKOFF_MS.len() - 1)];
                retry_attempt += 1;
                tokio::time::sleep(Duration::from_millis(delay)).await;
                current = cloned;
                continue;
            }

            if looks_like_cloud_login_url(&resp_url) {
                return Err(CloudAdapterError::Unauthorized);
            }

            let body = crate::telemetry::timing::read_text(response)
                .await
                .map_err(|err| CloudAdapterError::Transport(TransportError::Decode(err)))?;
            if body.len() > MAX_BODY_BYTES {
                return Err(CloudAdapterError::ResponseTooLarge);
            }
            classify_status(status, &body)?;
            return Ok(body);
        }
    }
}

fn validate_repo_id(repo_id: &str) -> Result<&str, CloudAdapterError> {
    let trimmed = repo_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(CloudAdapterError::InvalidInput(
            "repo_id must be a non-empty alphanumeric/hyphen identifier",
        ));
    }
    Ok(trimmed)
}

fn normalize_seafile_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "/" {
        "/".to_owned()
    } else if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!("/{trimmed}")
    }
}

fn is_transient_cloud_transport_error(err: &reqwest::Error) -> bool {
    err.is_connect() || err.is_timeout() || err.is_request()
}

fn is_transient_cloud_http_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
    )
}

fn looks_like_cloud_login_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    host == "id.tsinghua.edu.cn"
        || host == "oauth.tsinghua.edu.cn"
        || path.contains("/accounts/login")
        || path.contains("/sso/")
        || path.contains("/oauth/login")
        || path.contains("shiblogin")
}

fn looks_like_cloud_login_html(body: &str) -> bool {
    let trimmed = body.trim_start();
    if !trimmed.starts_with('<') {
        return false;
    }
    let lower = trimmed[..trimmed.len().min(4096)].to_ascii_lowercase();
    lower.contains("accounts/login")
        || lower.contains("id.tsinghua.edu.cn")
        || lower.contains("oauth.tsinghua.edu.cn")
        || lower.contains("shiblogin")
        || lower.contains("请登录")
        || lower.contains("用户登录")
}

fn classify_status(status: StatusCode, body: &str) -> Result<(), CloudAdapterError> {
    if looks_like_cloud_login_html(body) {
        return Err(CloudAdapterError::Unauthorized);
    }
    if status.is_success() {
        return Ok(());
    }
    let detail = extract_error_detail(body);
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(CloudAdapterError::Unauthorized),
        StatusCode::NOT_FOUND => Err(CloudAdapterError::NotFound {
            message: detail.unwrap_or_else(|| "resource not found".to_owned()),
        }),
        _ => Err(CloudAdapterError::HttpStatus { status, detail }),
    }
}

fn extract_error_detail(body: &str) -> Option<String> {
    let val: Value = serde_json::from_str(body).ok()?;
    let obj = val.as_object()?;
    str_field(obj, "detail")
        .or_else(|| str_field(obj, "error_msg"))
        .or_else(|| str_field(obj, "error"))
}

/// Parses `GET /api2/server-info/`.
pub fn parse_server_info(body: &str) -> Result<CloudServerInfo, CloudAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| CloudAdapterError::Parse(err.to_string()))?;
    let obj = root
        .as_object()
        .ok_or_else(|| CloudAdapterError::Parse("server-info root is not an object".to_owned()))?;
    let version = str_field(obj, "version")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CloudAdapterError::Parse("server-info missing version".to_owned()))?;
    let encrypted_library_version = obj
        .get("encrypted_library_version")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let features = obj
        .get("features")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    Ok(CloudServerInfo {
        version,
        encrypted_library_version,
        features,
    })
}

/// Parses `GET /api2/repos/`.
pub fn parse_libraries(body: &str) -> Result<Vec<CloudLibrary>, CloudAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| CloudAdapterError::Parse(err.to_string()))?;
    let arr = root
        .as_array()
        .ok_or_else(|| CloudAdapterError::Parse("repos payload is not an array".to_owned()))?;

    let mut libraries = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or_else(|| CloudAdapterError::Parse("repo item is not an object".to_owned()))?;
        let id = str_field(obj, "id")
            .ok_or_else(|| CloudAdapterError::Parse("repo item missing id".to_owned()))?;
        let name = str_field(obj, "name").unwrap_or_default();
        let owner = str_field(obj, "owner").unwrap_or_default();
        let owner_name = str_field(obj, "owner_name").filter(|s| !s.is_empty());
        let size = obj.get("size").and_then(Value::as_u64).unwrap_or(0);
        let mtime = obj.get("mtime").and_then(Value::as_i64).unwrap_or(0);
        let permission = str_field(obj, "permission").unwrap_or_default();
        let encrypted = obj
            .get("encrypted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let repo_type = str_field(obj, "type").unwrap_or_else(|| "repo".to_owned());
        let root = str_field(obj, "root").filter(|s| !s.is_empty());
        let version = obj
            .get("version")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());

        libraries.push(CloudLibrary {
            id,
            name,
            owner,
            owner_name,
            size,
            mtime,
            permission,
            encrypted,
            repo_type,
            root,
            version,
        });
    }
    Ok(libraries)
}

/// Parses `GET /api2/repos/{repo_id}/dir/`.
pub fn parse_dir_entries(body: &str) -> Result<Vec<CloudDirEntry>, CloudAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| CloudAdapterError::Parse(err.to_string()))?;
    let arr = root
        .as_array()
        .ok_or_else(|| CloudAdapterError::Parse("dir payload is not an array".to_owned()))?;

    let mut entries = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or_else(|| CloudAdapterError::Parse("dir entry is not an object".to_owned()))?;
        let id = str_field(obj, "id").unwrap_or_default();
        let name = str_field(obj, "name")
            .ok_or_else(|| CloudAdapterError::Parse("dir entry missing name".to_owned()))?;
        let entry_type = str_field(obj, "type").unwrap_or_else(|| "file".to_owned());
        let size = obj.get("size").and_then(Value::as_u64);
        let mtime = obj.get("mtime").and_then(Value::as_i64).unwrap_or(0);
        let permission = str_field(obj, "permission").filter(|s| !s.is_empty());
        let modifier_email = str_field(obj, "modifier_email").filter(|s| !s.is_empty());
        let modifier_name = str_field(obj, "modifier_name").filter(|s| !s.is_empty());
        let parent_dir = str_field(obj, "parent_dir").filter(|s| !s.is_empty());

        entries.push(CloudDirEntry {
            id,
            name,
            entry_type,
            size,
            mtime,
            permission,
            modifier_email,
            modifier_name,
            parent_dir,
        });
    }
    Ok(entries)
}

/// Parses `GET /api/v2.1/search-file/`.
pub fn parse_search_files(body: &str, query: &str) -> Result<CloudSearchPage, CloudAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| CloudAdapterError::Parse(err.to_string()))?;
    let obj = root
        .as_object()
        .ok_or_else(|| CloudAdapterError::Parse("search-file root is not an object".to_owned()))?;
    let total = obj.get("total").and_then(Value::as_u64).unwrap_or(0);
    let has_more = obj
        .get("has_more")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let raw_results = obj
        .get("results")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut results = Vec::with_capacity(raw_results.len());
    for item in raw_results {
        let Some(entry) = item.as_object() else { continue };
        let repo_id = str_field(entry, "repo_id").unwrap_or_default();
        let repo_name = str_field(entry, "repo_name").filter(|s| !s.is_empty());
        let fullpath = str_field(entry, "fullpath").unwrap_or_default();
        let name = str_field(entry, "name").unwrap_or_else(|| {
            fullpath
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned()
        });
        let is_dir = entry
            .get("is_dir")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let size = entry.get("size").and_then(Value::as_u64);
        let mtime = entry.get("last_modified").and_then(Value::as_i64).or_else(|| {
            entry.get("mtime").and_then(Value::as_i64)
        });
        let content_highlight = str_field(entry, "content_highlight").filter(|s| !s.is_empty());

        results.push(CloudSearchHit {
            repo_id,
            repo_name,
            fullpath,
            name,
            is_dir,
            size,
            mtime,
            content_highlight,
        });
    }

    Ok(CloudSearchPage {
        query: query.to_owned(),
        total,
        has_more,
        results,
    })
}

/// Parses `GET /api2/repos/{repo_id}/file/?p={path}` which returns a JSON-encoded URL string.
pub fn parse_download_link(body: &str) -> Result<String, CloudAdapterError> {
    let val: Value =
        serde_json::from_str(body).map_err(|err| CloudAdapterError::Parse(err.to_string()))?;
    let raw = val
        .as_str()
        .ok_or_else(|| CloudAdapterError::Parse("download link payload is not a JSON string".to_owned()))?
        .trim();
    let parsed = Url::parse(raw)
        .map_err(|err| CloudAdapterError::Parse(format!("invalid download URL: {err}")))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(CloudAdapterError::Parse(
            "download URL must use http or https".to_owned(),
        ));
    }
    Ok(parsed.to_string())
}

/// Parses `GET /api/v2.1/share-links/`.
pub fn parse_share_links(body: &str) -> Result<Vec<CloudShareLink>, CloudAdapterError> {
    let root: Value =
        serde_json::from_str(body).map_err(|err| CloudAdapterError::Parse(err.to_string()))?;
    let arr = root
        .as_array()
        .ok_or_else(|| CloudAdapterError::Parse("share-links payload is not an array".to_owned()))?;

    let mut links = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or_else(|| CloudAdapterError::Parse("share link item is not an object".to_owned()))?;
        let token = str_field(obj, "token")
            .ok_or_else(|| CloudAdapterError::Parse("share link missing token".to_owned()))?;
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

        links.push(CloudShareLink {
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
        });
    }
    Ok(links)
}

fn str_field(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_server_info_payload() {
        let body = r#"{"version": "11.0.21", "encrypted_library_version": 2, "features": ["seafile-basic", "seafile-pro", "file-search"]}"#;
        let info = parse_server_info(body).expect("server-info should parse");
        assert_eq!(info.version, "11.0.21");
        assert_eq!(info.encrypted_library_version, Some(2));
        assert_eq!(
            info.features,
            vec!["seafile-basic", "seafile-pro", "file-search"]
        );
    }

    #[test]
    fn parses_libraries_payload() {
        let body = r#"[
            {
                "id": "8c123456-7890-4abc-def0-123456789abc",
                "name": "我的资料库",
                "owner": "student@mails.tsinghua.edu.cn",
                "owner_name": "张三",
                "size": 1048576,
                "mtime": 1765500000,
                "permission": "rw",
                "encrypted": false,
                "type": "repo",
                "root": "abc123",
                "version": 1
            }
        ]"#;
        let libs = parse_libraries(body).expect("libraries should parse");
        assert_eq!(libs.len(), 1);
        assert_eq!(libs[0].name, "我的资料库");
        assert_eq!(libs[0].size, 1_048_576);
        assert!(!libs[0].encrypted);
    }

    #[test]
    fn parses_dir_entries_payload() {
        let body = r#"[
            {
                "id": "0000000000000000000000000000000000000000",
                "name": "homework",
                "type": "dir",
                "mtime": 1765500010,
                "permission": "rw",
                "parent_dir": "/"
            },
            {
                "id": "1111111111111111111111111111111111111111",
                "name": "report.pdf",
                "type": "file",
                "size": 245760,
                "mtime": 1765500020,
                "permission": "rw",
                "modifier_email": "student@mails.tsinghua.edu.cn",
                "modifier_name": "张三",
                "parent_dir": "/"
            }
        ]"#;
        let entries = parse_dir_entries(body).expect("dir entries should parse");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].entry_type, "dir");
        assert_eq!(entries[0].size, None);
        assert_eq!(entries[1].entry_type, "file");
        assert_eq!(entries[1].size, Some(245_760));
    }

    #[test]
    fn parses_search_files_payload() {
        let body = r#"{
            "total": 2,
            "has_more": false,
            "results": [
                {
                    "repo_id": "8c123456-7890-4abc-def0-123456789abc",
                    "repo_name": "课程资料",
                    "fullpath": "/CS/rust_notes.md",
                    "name": "rust_notes.md",
                    "is_dir": false,
                    "size": 4096,
                    "last_modified": 1765500050,
                    "content_highlight": "Ownership in <em>Rust</em>"
                }
            ]
        }"#;
        let page = parse_search_files(body, "Rust").expect("search files should parse");
        assert_eq!(page.total, 2);
        assert!(!page.has_more);
        assert_eq!(page.results.len(), 1);
        assert_eq!(page.results[0].fullpath, "/CS/rust_notes.md");
        assert_eq!(page.results[0].mtime, Some(1_765_500_050));
    }

    #[test]
    fn parses_download_link_and_share_links() {
        let dl_body = r#""https://cloud.tsinghua.edu.cn/seafhttp/files/abc-123/report.pdf""#;
        let url = parse_download_link(dl_body).expect("download link should parse");
        assert_eq!(
            url,
            "https://cloud.tsinghua.edu.cn/seafhttp/files/abc-123/report.pdf"
        );

        let shares_body = r#"[
            {
                "token": "deadbeef1234",
                "link": "https://cloud.tsinghua.edu.cn/f/deadbeef1234/",
                "repo_id": "8c123456-7890-4abc-def0-123456789abc",
                "repo_name": "课程资料",
                "path": "/report.pdf",
                "obj_name": "report.pdf",
                "is_dir": false,
                "is_expired": false,
                "expire_date": "2027-01-01T00:00:00+08:00",
                "ctime": "2026-12-12T10:00:00+08:00",
                "view_cnt": 7,
                "username": "student@mails.tsinghua.edu.cn",
                "permissions": {
                    "can_edit": false,
                    "can_download": true,
                    "can_upload": false
                }
            }
        ]"#;
        let links = parse_share_links(shares_body).expect("share links should parse");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].token, "deadbeef1234");
        assert_eq!(links[0].view_cnt, 7);
        assert!(links[0].permissions.can_download);
        assert!(!links[0].permissions.can_edit);
    }

    #[test]
    fn classifies_403_unauthenticated_response() {
        let err = classify_status(
            StatusCode::FORBIDDEN,
            r#"{"detail":"Authentication credentials were not provided."}"#,
        )
        .expect_err("403 must be unauthorized");
        assert!(err.is_unauthorized());
    }

    #[test]
    fn redacts_tokens_in_debug_output() {
        let auth = CloudAuth::Token("super-secret-token".to_owned());
        let rendered = format!("{auth:?}");
        assert!(!rendered.contains("super-secret-token"));
        assert!(rendered.contains("redacted"));
    }

    #[test]
    fn cloud_login_redirect_and_html_login_classify_as_unauthorized() {
        assert!(looks_like_cloud_login_url(
            &Url::parse("https://cloud.tsinghua.edu.cn/accounts/login/?next=/api2/repos/").unwrap()
        ));
        assert!(looks_like_cloud_login_url(
            &Url::parse("https://id.tsinghua.edu.cn/do/off/ui/auth/login/form").unwrap()
        ));
        assert!(looks_like_cloud_login_url(
            &Url::parse("https://oauth.tsinghua.edu.cn/thu-oauth/auth").unwrap()
        ));
        assert!(!looks_like_cloud_login_url(
            &Url::parse("https://cloud.tsinghua.edu.cn/api2/repos/").unwrap()
        ));

        assert!(matches!(
            classify_status(
                StatusCode::OK,
                "<!doctype html><html><body><a href='/accounts/login/'>请登录</a></body></html>"
            ),
            Err(CloudAdapterError::Unauthorized)
        ));
        assert!(is_transient_cloud_http_status(StatusCode::BAD_GATEWAY));
        assert!(is_transient_cloud_http_status(StatusCode::SERVICE_UNAVAILABLE));
        assert!(is_transient_cloud_http_status(StatusCode::GATEWAY_TIMEOUT));
        assert!(!is_transient_cloud_http_status(StatusCode::FORBIDDEN));
    }
}
