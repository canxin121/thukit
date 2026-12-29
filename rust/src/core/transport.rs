use std::{
    fmt,
    io::{BufReader, Cursor},
    path::Path,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use reqwest::{
    Client, Method, RequestBuilder, StatusCode, Url,
    cookie::CookieStore as ReqwestCookieStore,
    header::{CONTENT_TYPE, HeaderValue},
    redirect::Policy,
};
use serde::{Serialize, de::DeserializeOwned};
use thiserror::Error;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_REDIRECT_HOPS: usize = 10;
const ALLOWED_HTTPS_TO_HTTP_REDIRECT_HOSTS: &[&str] = &["zhjw.cic.tsinghua.edu.cn"];

pub struct CampusCookieStore {
    inner: RwLock<cookie_store::CookieStore>,
}

/// The transport-level persistence boundary is enabled only after the Rust
/// runtime has completed a current, account-bound Identity proof.  Keeping
/// this state inside the shared transport means clones held by service
/// adapters all observe the same enable/disable decision and all responses
/// use the same Cookie snapshot writer.
#[derive(Clone)]
struct CookieSnapshotWriter {
    lease: crate::session_persistence::SessionLease,
    root: std::path::PathBuf,
    username: String,
    device_fingerprint: String,
    /// This is a navigation checkpoint only; it is never used as current
    /// authentication proof.  Keep it alongside response-level Cookie
    /// refreshes so a new Cookie snapshot does not accidentally erase the
    /// last known non-sensitive checkpoint.
    portal_bootstrap_completed: bool,
    /// Tracks the last persisted serialized Cookie Jar bytes so pure read-only
    /// responses without `Set-Cookie` or jar mutations skip redundant disk
    /// locking and `fsync`.
    last_persisted_cookies: Arc<std::sync::Mutex<Option<Vec<u8>>>>,
}

impl Default for CampusCookieStore {
    fn default() -> Self {
        Self {
            inner: RwLock::new(cookie_store::CookieStore::default()),
        }
    }
}

impl fmt::Debug for CampusCookieStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self
            .inner
            .read()
            .map(|store| store.iter_unexpired().count())
            .unwrap_or_default();
        formatter
            .debug_struct("CampusCookieStore")
            .field("cookie_count", &count)
            .finish()
    }
}

impl CampusCookieStore {
    /// Start a fresh primary authentication context after the old gateway
    /// explicitly required login. THU Info clears its cookie jar here. Keep
    /// independently scoped service cookies, but never carry expired gateway,
    /// OAuth or Identity cookies into the new primary callback chain.
    pub(crate) fn clear_primary_authentication_context(
        &self,
        identity: &Url,
        oauth: &Url,
        webvpn: &Url,
    ) -> Result<(), String> {
        let mut store = self
            .inner
            .write()
            .map_err(|_| String::from("cookie store lock unavailable"))?;
        let keys = store
            .iter_any()
            .filter(|cookie| {
                let path: &str = cookie.path.as_ref();
                let gateway = cookie.domain.matches(webvpn);
                let mapped_service = gateway
                    && ["/http/", "/https/", "/http-", "/https-"]
                        .iter()
                        .any(|prefix| path.starts_with(prefix));
                !mapped_service
                    && (gateway || cookie.domain.matches(identity) || cookie.domain.matches(oauth))
            })
            .filter_map(|cookie| {
                Some((
                    cookie.domain.as_cow()?.into_owned(),
                    cookie.path.as_ref().to_owned(),
                    cookie.name().to_owned(),
                ))
            })
            .collect::<Vec<_>>();
        for (domain, path, name) in keys {
            store.remove(&domain, &path, &name);
        }
        Ok(())
    }

    pub fn add_cookie_str(&self, value: &str, url: &Url) {
        let Some(cookie) = cookie_store::RawCookie::parse(value)
            .ok()
            .map(|cookie| cookie.into_owned())
        else {
            return;
        };
        if let Ok(mut store) = self.inner.write() {
            store.store_response_cookies(std::iter::once(cookie), url);
        }
    }

    pub(crate) fn snapshot_bytes(&self) -> Result<Vec<u8>, String> {
        let store = self
            .inner
            .read()
            .map_err(|_| String::from("cookie store lock unavailable"))?;
        let mut output = Vec::new();
        cookie_store::serde::json::save_incl_expired_and_nonpersistent(&store, &mut output)
            .map_err(|_| String::from("cookie store serialization failed"))?;
        Ok(output)
    }

    pub(crate) fn snapshot_bytes_excluding_usereg(
        &self,
        usereg_target_prefix: &str,
    ) -> Result<Vec<u8>, String> {
        let raw = self.snapshot_bytes()?;
        let mut store = cookie_store::serde::json::load(BufReader::new(Cursor::new(raw)))
            .map_err(|_| String::from("cookie store snapshot is invalid"))?;
        let keys = store
            .iter_any()
            .filter(|cookie| {
                let domain_matches_usereg = cookie
                    .domain
                    .as_cow()
                    .is_some_and(|d| d.eq_ignore_ascii_case("usereg.tsinghua.edu.cn") || d.to_ascii_lowercase().ends_with(".usereg.tsinghua.edu.cn"));
                let path_matches_usereg = !usereg_target_prefix.is_empty()
                    && cookie.path.as_ref().starts_with(usereg_target_prefix);
                domain_matches_usereg || path_matches_usereg
            })
            .filter_map(|cookie| {
                Some((
                    cookie.domain.as_cow()?.into_owned(),
                    cookie.path.as_ref().to_owned(),
                    cookie.name().to_owned(),
                ))
            })
            .collect::<Vec<_>>();
        for (domain, path, name) in keys {
            store.remove(&domain, &path, &name);
        }
        let mut output = Vec::new();
        cookie_store::serde::json::save_incl_expired_and_nonpersistent(&store, &mut output)
            .map_err(|_| String::from("cookie store serialization failed"))?;
        Ok(output)
    }

    pub(crate) fn with_cookie_store<F, R>(&self, f: F) -> Result<R, String>
    where
        F: FnOnce(&cookie_store::CookieStore) -> R,
    {
        let store = self
            .inner
            .read()
            .map_err(|_| String::from("cookie store lock unavailable"))?;
        Ok(f(&store))
    }

    pub(crate) fn restore_bytes(&self, bytes: &[u8]) -> Result<usize, String> {
        let restored = cookie_store::serde::json::load(BufReader::new(Cursor::new(bytes)))
            .map_err(|_| String::from("cookie store snapshot is invalid"))?;
        let count = restored.iter_unexpired().count();
        let mut store = self
            .inner
            .write()
            .map_err(|_| String::from("cookie store lock unavailable"))?;
        *store = restored;
        Ok(count)
    }

    /// Serializes only `yuketang.cn` / `*.yuketang.cn` cookies from this jar so
    /// Hetang Yuketang's independent session can be persisted without mixing
    /// Tsinghua Identity cookies.
    pub(crate) fn snapshot_yuketang_bytes(&self) -> Result<Option<Vec<u8>>, String> {
        let raw = self.snapshot_bytes()?;
        let mut store = cookie_store::serde::json::load(BufReader::new(Cursor::new(raw)))
            .map_err(|_| String::from("cookie store snapshot is invalid"))?;
        let non_yuketang_keys = store
            .iter_any()
            .filter(|cookie| {
                !cookie
                    .domain
                    .as_cow()
                    .is_some_and(|d| is_yuketang_cookie_domain(&d))
            })
            .filter_map(|cookie| {
                Some((
                    cookie.domain.as_cow()?.into_owned(),
                    cookie.path.as_ref().to_owned(),
                    cookie.name().to_owned(),
                ))
            })
            .collect::<Vec<_>>();
        for (domain, path, name) in non_yuketang_keys {
            store.remove(&domain, &path, &name);
        }
        if store.iter_unexpired().next().is_none() {
            return Ok(None);
        }
        let mut output = Vec::new();
        cookie_store::serde::json::save_incl_expired_and_nonpersistent(&store, &mut output)
            .map_err(|_| String::from("cookie store serialization failed"))?;
        Ok(Some(output))
    }

    /// Merges unexpired `yuketang.cn` / `*.yuketang.cn` cookies from a serialized
    /// snapshot into this jar without overwriting Tsinghua Identity cookies.
    pub(crate) fn merge_yuketang_bytes(&self, bytes: &[u8]) -> Result<usize, String> {
        let restored = cookie_store::serde::json::load(BufReader::new(Cursor::new(bytes)))
            .map_err(|_| String::from("yuketang cookie snapshot is invalid"))?;
        let entries = restored
            .iter_unexpired()
            .filter_map(|cookie| {
                let domain = cookie.domain.as_cow()?;
                if !is_yuketang_cookie_domain(&domain) {
                    return None;
                }
                let host = domain.trim_start_matches('.');
                if host.is_empty() {
                    return None;
                }
                let path = cookie.path.as_ref();
                let path = if path.starts_with('/') { path } else { "/" };
                let url = Url::parse(&format!("https://{host}{path}")).ok()?;
                Some((cookie.clone(), url))
            })
            .collect::<Vec<_>>();
        let mut store = self
            .inner
            .write()
            .map_err(|_| String::from("cookie store lock unavailable"))?;
        let mut inserted = 0usize;
        for (cookie, url) in entries {
            if store.insert(cookie, &url).is_ok() {
                inserted += 1;
            }
        }
        Ok(inserted)
    }
}

fn is_yuketang_cookie_domain(domain: &str) -> bool {
    let trimmed = domain.trim().trim_start_matches('.').to_ascii_lowercase();
    trimmed == "yuketang.cn" || trimmed.ends_with(".yuketang.cn")
}

impl ReqwestCookieStore for CampusCookieStore {
    fn set_cookies(&self, values: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let cookies = values.filter_map(|value| {
            value
                .to_str()
                .ok()
                .and_then(|value| cookie_store::RawCookie::parse(value).ok())
                .map(|cookie| cookie.into_owned())
        });
        if let Ok(mut store) = self.inner.write() {
            store.store_response_cookies(cookies, url);
        }
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let store = self.inner.read().ok()?;
        // Match domain, Secure, path and expiry in CookieStore first. HTTP
        // cookie serialization must then put more-specific paths first
        // (RFC 6265 section 5.4); hash-map iteration is not browser ordering.
        // Do not collapse same-name cookies or move them between origins.
        let mut matching = store.matches(url);
        matching.sort_by_key(|cookie| std::cmp::Reverse(cookie.path.len()));
        let value = matching
            .into_iter()
            .map(|cookie| {
                let (name, value) = cookie.name_value();
                format!("{name}={value}")
            })
            .collect::<Vec<_>>()
            .join("; ");
        if value.is_empty() {
            None
        } else {
            HeaderValue::from_str(&value).ok()
        }
    }
}

#[derive(Debug, Error)]
pub enum JsonpError {
    #[error("expected callback {expected:?}, found {actual:?}")]
    CallbackMismatch { expected: String, actual: String },

    #[error("the response callback name is invalid: {actual:?}")]
    InvalidCallback { actual: String },

    #[error("callback {callback:?} has an empty payload")]
    EmptyPayload { callback: String },

    #[error("the expected callback name is invalid: {expected:?}")]
    InvalidExpectedCallback { expected: String },

    #[error("the JSONP envelope is malformed: {message}")]
    MalformedEnvelope { message: &'static str },

    #[error("the JSONP response contains non-whitespace content after its payload")]
    TrailingContent,

    #[error("the JSONP payload could not be decoded: {message}")]
    PayloadDecode { message: String },
}

#[derive(Error)]
pub enum TransportError {
    #[error("invalid request URL: {0}")]
    InvalidUrl(String),

    #[error("HTTP request failed: {0}")]
    Request(#[source] reqwest::Error),

    #[error("HTTP response returned {status}")]
    HttpStatus { status: StatusCode, body: String },

    #[error("response body could not be decoded: {0}")]
    Decode(#[source] reqwest::Error),

    #[error("response body could not be decoded: {message}")]
    DecodeBody { message: String },

    #[error("invalid JSONP response: {0}")]
    Jsonp(#[from] JsonpError),
}

/// A text response with the metadata needed to classify legacy campus pages.
/// The body is kept private to this module's callers and is redacted from
/// debug output because it may contain login HTML or one-time tokens.
pub struct CampusTextResponse {
    pub status: StatusCode,
    pub final_url: Url,
    pub content_type: Option<String>,
    /// A redirect which the shared policy deliberately stopped before
    /// following. This is retained for login-expiry classification and is
    /// intentionally omitted from Debug output because it may carry a ticket.
    pub(crate) redirect_location: Option<String>,
    pub body: String,
}

impl fmt::Debug for CampusTextResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampusTextResponse")
            .field("status", &self.status)
            // Auth material can appear in URL userinfo, path, query or
            // fragment. Retain only the origin in diagnostics, not a URL
            // whose query merely happened to be stripped.
            .field("origin", &self.final_url.origin().ascii_serialization())
            .field("content_type", &self.content_type)
            .field(
                "redirect_location_present",
                &self.redirect_location.is_some(),
            )
            .field("body_len", &self.body.len())
            .finish()
    }
}

impl fmt::Debug for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl(_) => formatter.write_str("TransportError::InvalidUrl(..)"),
            Self::Request(_) => formatter.write_str("TransportError::Request(..)"),
            Self::HttpStatus { status, body } => formatter
                .debug_struct("TransportError::HttpStatus")
                .field("status", status)
                .field("body_len", &body.len())
                .finish(),
            Self::Decode(_) => formatter.write_str("TransportError::Decode(..)"),
            Self::DecodeBody { message } => formatter
                .debug_struct("TransportError::DecodeBody")
                .field("message", message)
                .finish(),
            Self::Jsonp(error) => formatter
                .debug_tuple("TransportError::Jsonp")
                .field(error)
                .finish(),
        }
    }
}

/// A witness for one recovery attempt. A changed transport (primary login
/// reset) or a potentially one-shot dispatch prevents automatic replay.
pub(crate) struct ReplayFence {
    counter: Arc<AtomicU64>,
    value: u64,
}
impl ReplayFence {
    pub(crate) fn permits_probe_retry(&self, transport: &CampusHttpTransport) -> bool {
        Arc::ptr_eq(&self.counter, &transport.replay_counter)
            && self.counter.load(Ordering::Relaxed) == self.value
    }
}

pub struct CampusHttpTransport {
    client: Client,
    cookie_jar: Arc<CampusCookieStore>,
    cookie_snapshot_writer: Arc<RwLock<Option<CookieSnapshotWriter>>>,
    replay_counter: Arc<AtomicU64>,
    timeout: Duration,
    user_agent: String,
    use_campus_gate: bool,
}

impl Clone for CampusHttpTransport {
    fn clone(&self) -> Self {
        Self {
            client: self.client.clone(),
            cookie_jar: Arc::clone(&self.cookie_jar),
            cookie_snapshot_writer: Arc::clone(&self.cookie_snapshot_writer),
            replay_counter: Arc::clone(&self.replay_counter),
            timeout: self.timeout,
            user_agent: self.user_agent.clone(),
            use_campus_gate: self.use_campus_gate,
        }
    }
}

impl CampusHttpTransport {
    pub fn new(user_agent: &str) -> Result<Self, TransportError> {
        Self::with_timeout(user_agent, DEFAULT_TIMEOUT)
    }

    pub fn with_timeout(user_agent: &str, timeout: Duration) -> Result<Self, TransportError> {
        Self::build_transport(user_agent, timeout, true)
    }

    /// Creates a Cookie-free transport for independent third-party vendors
    /// (such as dorm laundry or bottled water APIs) that do not share Tsinghua
    /// campus authentication or campus server rate limits. Requests dispatched
    /// on this transport bypass the Tsinghua campus `RequestGate` so third-party
    /// POSTs never stall campus traffic and campus auth never stalls them.
    pub fn third_party_with_timeout(
        user_agent: &str,
        timeout: Duration,
    ) -> Result<Self, TransportError> {
        Self::build_transport(user_agent, timeout, false)
    }

    fn build_transport(
        user_agent: &str,
        timeout: Duration,
        use_campus_gate: bool,
    ) -> Result<Self, TransportError> {
        let cookie_jar = Arc::new(CampusCookieStore::default());
        let builder = Client::builder()
            .tls_backend_preconfigured(build_ring_webpki_tls_config())
            .cookie_provider(Arc::clone(&cookie_jar))
            // Redirect hops are dispatched explicitly below so they obey the
            // same request gate rather than bursting inside reqwest.
            .redirect(Policy::none())
            // A transport failure does not establish whether a one-time
            // ticket or authentication POST was consumed. Never replay it.
            .retry(reqwest::retry::never())
            .timeout(timeout)
            .user_agent(user_agent)
            // Several legacy Tsinghua form endpoints advertise HTTP/2 but
            // intermittently reset AJAX POST streams. The current public
            // reference clients use HTTP/1.1 for these requests, so keep the
            // shared campus transport on the interoperable protocol.
            .http1_only()
            // The identity service sometimes closes an idle HTTP/1.1 keep
            // alive between SEND_CODE and VERITY_CODE. Reusing that stale
            // connection makes reqwest fail before receiving an HTTP response.
            // Cookies remain shared in the jar; only idle socket reuse is
            // disabled for legacy campus endpoints.
            .pool_max_idle_per_host(0);
        #[cfg(test)]
        let builder = builder.no_proxy();
        let client = builder
            .build()
            .map_err(TransportError::Request)?;

        Ok(Self {
            client,
            cookie_jar,
            cookie_snapshot_writer: Arc::new(RwLock::new(None)),
            replay_counter: Arc::new(AtomicU64::new(0)),
            timeout,
            user_agent: user_agent.to_owned(),
            use_campus_gate,
        })
    }

    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    pub(crate) fn replay_fence(&self) -> ReplayFence {
        ReplayFence {
            counter: Arc::clone(&self.replay_counter),
            value: self.replay_counter.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn dispatch_requires_exclusivity(request: &reqwest::Request) -> bool {
        let path = request.url().path();
        !matches!(*request.method(), Method::GET | Method::HEAD)
            || request
                .url()
                .query_pairs()
                .any(|(key, _)| matches!(key.as_ref(), "ticket" | "code" | "SAMLResponse"))
            || [
                "checkSingle",
                "redirect2Jsp",
                "onlineAppRedirect",
                "/thu-oauth/",
                "/lb-auth/",
            ]
            .iter()
            .any(|part| path.contains(part))
            // These GETs mutate authentication state too. Their HTTP verb
            // must not let image refresh or srun login/logout share read slots.
            || ["/site/captcha", "/cgi-bin/get_challenge", "/cgi-bin/srun_portal"]
                .iter()
                .any(|route| path.trim_end_matches('/').ends_with(route))
    }

    fn record_potentially_consuming_dispatch(&self, request: &reqwest::Request) {
        if Self::dispatch_requires_exclusivity(request) {
            self.replay_counter.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn cookie_jar(&self) -> &Arc<CampusCookieStore> {
        &self.cookie_jar
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Enables best-effort Cookie snapshot refreshes for the current,
    /// account-bound live Identity session.  This is deliberately a private
    /// Rust runtime hook: callers cannot enable it from Flutter or from an
    /// unproven restored Cookie snapshot.
    pub(crate) fn enable_cookie_snapshot_persistence(
        &self,
        root: &Path,
        username: &str,
        device_fingerprint: &str,
        portal_bootstrap_completed: bool,
    ) -> Result<(), String> {
        let lease = crate::session_persistence::SessionLease::current(root)?
            .ok_or_else(|| "session authority revoked".to_owned())?;
        self.enable_cookie_snapshot_persistence_with_lease(
            root,
            username,
            device_fingerprint,
            portal_bootstrap_completed,
            lease,
        )
    }

    pub(crate) fn enable_cookie_snapshot_persistence_with_lease(
        &self,
        root: &Path,
        username: &str,
        device_fingerprint: &str,
        portal_bootstrap_completed: bool,
        lease: crate::session_persistence::SessionLease,
    ) -> Result<(), String> {
        if !lease.belongs_to(root) || !lease.is_current() {
            return Err("session authority revoked".to_owned());
        }
        // Validate the same account/device boundary used by the JSON
        // session file before installing the writer. The sample payload is
        // never written; it only reuses the persistence type's validation.
        let snapshot = crate::session_persistence::ResumeSnapshot::new(username, b"[]")?
            .with_device_fingerprint(device_fingerprint)?;
        let _ = snapshot;
        if !root.is_absolute() {
            return Err(String::from("resume session root must be absolute"));
        }
        let initial_cookies = self.cookie_jar.snapshot_bytes().ok();
        let writer = CookieSnapshotWriter {
            lease,
            root: root.to_owned(),
            username: username.trim().to_owned(),
            device_fingerprint: device_fingerprint.to_owned(),
            portal_bootstrap_completed,
            last_persisted_cookies: Arc::new(std::sync::Mutex::new(initial_cookies)),
        };
        let mut current = self
            .cookie_snapshot_writer
            .write()
            .map_err(|_| String::from("cookie snapshot writer lock unavailable"))?;
        *current = Some(writer);
        Ok(())
    }

    /// Stops response-level snapshot writes before an explicit logout, a new
    /// login boundary, or a failed Identity proof.  The caller owns any
    /// separate removal of the old durable snapshot.
    pub(crate) fn disable_cookie_snapshot_persistence(&self) {
        if let Ok(mut current) = self.cookie_snapshot_writer.write() {
            *current = None;
        }
    }

    /// Saves the current Cookie jar after a response has been received.  This
    /// intentionally runs before any caller consumes or parses the body, so a
    /// refreshed Cookie is not lost merely because the business payload is
    /// malformed.  Only acquires `AUTHORITY_LOCK` and flushes to disk when the
    /// response carried a `Set-Cookie` header or the serialized Cookie jar
    /// actually changed, avoiding redundant `fsync` contention on read-only
    /// GET responses.  All failures are best effort and use a fixed telemetry
    /// reason; no Cookie, account, URL, or response body crosses diagnostics.
    fn persist_cookie_snapshot_after_response(&self, has_set_cookie: bool) {
        let writer = match self.cookie_snapshot_writer.read() {
            Ok(current) => current.clone(),
            Err(_) => {
                tracing::warn!(
                    target: "thukit::storage",
                    event = "resume_cookie_snapshot_refresh_failed",
                    reason = "storage_io"
                );
                return;
            }
        };
        let Some(writer) = writer else {
            return;
        };
        let cookies = match self.cookie_jar.snapshot_bytes() {
            Ok(bytes) => bytes,
            Err(_) => {
                tracing::warn!(
                    target: "thukit::storage",
                    event = "resume_cookie_snapshot_refresh_failed",
                    reason = "storage_io"
                );
                return;
            }
        };
        if !has_set_cookie {
            let unchanged = writer
                .last_persisted_cookies
                .lock()
                .ok()
                .is_some_and(|guard| guard.as_deref() == Some(cookies.as_slice()));
            if unchanged {
                return;
            }
        }
        let result = (|| {
            let snapshot =
                crate::session_persistence::ResumeSnapshot::new(&writer.username, &cookies)?
                    .with_device_fingerprint(&writer.device_fingerprint)?;
            let mut snapshot = snapshot;
            snapshot.portal_bootstrap_completed = writer.portal_bootstrap_completed;
            writer
                .lease
                .with_current(|| crate::session_persistence::save_at_root(&writer.root, &snapshot))
        })();
        match result {
            Ok(()) => {
                if let Ok(mut guard) = writer.last_persisted_cookies.lock() {
                    *guard = Some(cookies);
                }
            }
            Err(_) => {
                tracing::warn!(
                    target: "thukit::storage",
                    event = "resume_cookie_snapshot_refresh_failed",
                    reason = "storage_io"
                );
            }
        }
    }

    /// Executes a builder through the shared pacing and redirect boundary.
    /// `client()` is for building requests, not for bypassing this method.
    pub(crate) async fn send(
        &self,
        builder: RequestBuilder,
    ) -> Result<reqwest::Response, reqwest::Error> {
        self.execute(builder.build()?).await
    }

    pub(crate) async fn execute(
        &self,
        mut request: reqwest::Request,
    ) -> Result<reqwest::Response, reqwest::Error> {
        let initial_method = request.method().clone();
        let mut previous = Vec::new();
        for hop in 0..=MAX_REDIRECT_HOPS {
            let replay = request.try_clone();
            let response = self.execute_once(&self.client, request).await?;
            let status = response.status();
            if !matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) || hop == MAX_REDIRECT_HOPS {
                return Ok(response);
            }
            let Some(target) = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| response.url().join(value).ok())
            else {
                return Ok(response);
            };
            previous.push(response.url().clone());
            if !redirect_is_safe_for_method(&previous, &target, &initial_method) {
                tracing::warn!(target:"thukit::security",event="redirect_blocked",endpoint=crate::telemetry::endpoint(response.url()),mapping_relation=redirect_mapping_relation(response.url(),&target),route_class=redirect_target_class(response.url(),&target),reason="origin_or_mapping",hop=hop as u64,http_status=status.as_u16());
                return Ok(response);
            }
            tracing::trace!(target:"thukit::http",event="redirect_followed",endpoint=crate::telemetry::endpoint(&target),hop=hop as u64,http_status=status.as_u16());
            let Some(mut next) = replay else {
                // Streaming request bodies cannot be replayed safely.
                return Ok(response);
            };
            if matches!(status.as_u16(), 301 | 302 | 303) {
                if next.method() != Method::GET && next.method() != Method::HEAD {
                    *next.method_mut() = Method::GET;
                }
                *next.body_mut() = None;
                for name in [
                    reqwest::header::CONTENT_LENGTH,
                    CONTENT_TYPE,
                    reqwest::header::TRANSFER_ENCODING,
                    reqwest::header::CONTENT_ENCODING,
                ] {
                    next.headers_mut().remove(name);
                }
            }
            // Each hop must consult the Cookie jar, including cookies set by
            // its immediate predecessor. Do not carry an old explicit Cookie.
            next.headers_mut().remove(reqwest::header::COOKIE);
            next.headers_mut().remove(reqwest::header::HOST);
            if next.url().scheme() != target.scheme() {
                next.headers_mut().remove(reqwest::header::AUTHORIZATION);
                next.headers_mut()
                    .remove(reqwest::header::PROXY_AUTHORIZATION);
                next.headers_mut().remove(reqwest::header::REFERER);
            }
            *next.url_mut() = target;
            request = next;
        }
        unreachable!("the bounded redirect loop returns on its last hop")
    }

    /// Identity needs to inspect intermediate Set-Cookie evidence itself.
    /// Its no-redirect client still uses the same process-wide gate.
    pub(crate) async fn execute_once(
        &self,
        client: &Client,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, reqwest::Error> {
        self.execute_once_with_exclusivity(client, request, None)
            .await
    }

    /// Dispatches one state-changing request that is shaped as a read.
    ///
    /// A few mutating endpoints are GETs carrying a CSRF value, so
    /// [`Self::dispatch_requires_exclusivity`] cannot recognise them from the
    /// request alone. Such a request still must not overlap the bounded read
    /// slots, and it must never be re-dispatched by the redirect loop: a second
    /// send of a write whose effect is unknown is a replay of it. This method
    /// therefore takes the whole gate and returns the first response, redirect
    /// or not, for the caller to judge.
    pub(crate) async fn execute_once_exclusive(
        &self,
        client: &Client,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, reqwest::Error> {
        self.execute_once_with_exclusivity(client, request, Some(true))
            .await
    }

    async fn execute_once_with_exclusivity(
        &self,
        client: &Client,
        request: reqwest::Request,
        exclusive: Option<bool>,
    ) -> Result<reqwest::Response, reqwest::Error> {
        let mut trace = crate::telemetry::HttpTrace::begin(&request);
        if !self.use_campus_gate || crate::request_gate::is_loopback(request.url()) {
            trace.dispatched();
            self.record_potentially_consuming_dispatch(&request);
            let mut result = client.execute(request).await;
            trace.finish(&mut result);
            if let Ok(ref response) = result {
                let has_set_cookie = response
                    .headers()
                    .contains_key(reqwest::header::SET_COOKIE);
                self.persist_cookie_snapshot_after_response(has_set_cookie);
            }
            return result;
        }
        let gate = crate::request_gate::campus_request_gate();
        let exclusive = exclusive.unwrap_or_else(|| Self::dispatch_requires_exclusivity(&request));
        let (_permit, queue_wait, rate_wait) = gate.acquire_for(exclusive).await;
        trace.waited(queue_wait, rate_wait);
        trace.dispatched();
        self.record_potentially_consuming_dispatch(&request);
        let mut result = client.execute(request).await;
        trace.finish(&mut result);
        let response = result?;
        let has_set_cookie = response
            .headers()
            .contains_key(reqwest::header::SET_COOKIE);
        self.persist_cookie_snapshot_after_response(has_set_cookie);
        gate.observe_response(response.status(), response.headers())
            .await;
        Ok(response)
    }

    pub async fn get_text(&self, endpoint: &str) -> Result<String, TransportError> {
        let request = self.build_request(Method::GET, endpoint)?;
        self.send_text(request).await
    }

    /// Fetches text while retaining the final URL and content type. Legacy
    /// Registrar endpoints return HTTP 200 HTML timeout pages, so callers
    /// need this metadata before attempting JSONP decoding.
    pub async fn get_text_response(
        &self,
        endpoint: &str,
    ) -> Result<CampusTextResponse, TransportError> {
        let request = self.build_request(Method::GET, endpoint)?;
        self.send_text_response(request).await
    }

    pub async fn get_text_with_query<Q>(
        &self,
        endpoint: &str,
        query: &Q,
    ) -> Result<String, TransportError>
    where
        Q: Serialize + ?Sized,
    {
        let request = self.build_get_request(endpoint, query)?;
        self.send_text(request).await
    }

    pub async fn get_json<T>(&self, endpoint: &str) -> Result<T, TransportError>
    where
        T: DeserializeOwned,
    {
        let request = self.build_request(Method::GET, endpoint)?;
        self.send_json(request).await
    }

    pub async fn get_json_with_query<Q, T>(
        &self,
        endpoint: &str,
        query: &Q,
    ) -> Result<T, TransportError>
    where
        Q: Serialize + ?Sized,
        T: DeserializeOwned,
    {
        let request = self.build_get_request(endpoint, query)?;
        self.send_json(request).await
    }

    pub async fn post_form<F>(&self, endpoint: &str, form: &F) -> Result<String, TransportError>
    where
        F: Serialize + ?Sized,
    {
        let request = self.build_post_form_request(endpoint, form)?;
        self.send_text(request).await
    }

    /// Sends an already encoded URL-encoded form body through the shared
    /// cookie-aware client. This is useful for protocol profiles whose
    /// parameter ordering and encoding are part of a request plan.
    pub async fn post_form_encoded(
        &self,
        endpoint: &str,
        body: &str,
    ) -> Result<String, TransportError> {
        let request = self
            .build_request(Method::POST, endpoint)?
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body.to_owned());
        self.send_text(request).await
    }

    pub async fn post_json<B>(&self, endpoint: &str, body: &B) -> Result<String, TransportError>
    where
        B: Serialize + ?Sized,
    {
        let request = self.build_post_json_request(endpoint, body)?;
        self.send_text(request).await
    }

    pub async fn get_jsonp<T>(
        &self,
        endpoint: &str,
        expected_callback: &str,
    ) -> Result<T, TransportError>
    where
        T: DeserializeOwned,
    {
        let body = self.get_text(endpoint).await?;
        parse_jsonp(&body, expected_callback)
    }

    pub async fn get_jsonp_with_query<Q, T>(
        &self,
        endpoint: &str,
        query: &Q,
        expected_callback: &str,
    ) -> Result<T, TransportError>
    where
        Q: Serialize + ?Sized,
        T: DeserializeOwned,
    {
        let body = self.get_text_with_query(endpoint, query).await?;
        parse_jsonp(&body, expected_callback)
    }

    fn build_request(
        &self,
        method: Method,
        endpoint: &str,
    ) -> Result<RequestBuilder, TransportError> {
        let url = parse_url(endpoint)?;
        Ok(self.client.request(method, url))
    }

    fn build_get_request<Q>(
        &self,
        endpoint: &str,
        query: &Q,
    ) -> Result<RequestBuilder, TransportError>
    where
        Q: Serialize + ?Sized,
    {
        Ok(self.build_request(Method::GET, endpoint)?.query(query))
    }

    fn build_post_form_request<F>(
        &self,
        endpoint: &str,
        form: &F,
    ) -> Result<RequestBuilder, TransportError>
    where
        F: Serialize + ?Sized,
    {
        Ok(self.build_request(Method::POST, endpoint)?.form(form))
    }

    fn build_post_json_request<B>(
        &self,
        endpoint: &str,
        body: &B,
    ) -> Result<RequestBuilder, TransportError>
    where
        B: Serialize + ?Sized,
    {
        Ok(self.build_request(Method::POST, endpoint)?.json(body))
    }

    async fn send_text(&self, request: RequestBuilder) -> Result<String, TransportError> {
        let response = self.send_text_response(request).await?;
        if response.status.is_success() {
            Ok(response.body)
        } else {
            Err(TransportError::HttpStatus {
                status: response.status,
                body: response.body,
            })
        }
    }

    async fn send_text_response(
        &self,
        request: RequestBuilder,
    ) -> Result<CampusTextResponse, TransportError> {
        let response = self.send(request).await.map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let redirect_location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        Ok(CampusTextResponse {
            status,
            final_url,
            content_type,
            redirect_location,
            body,
        })
    }

    async fn send_json<T>(&self, request: RequestBuilder) -> Result<T, TransportError>
    where
        T: DeserializeOwned,
    {
        let body = self.send_text(request).await?;
        crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
            serde_json::from_str(&body).map_err(|error| TransportError::DecodeBody {
                message: error.to_string(),
            })
        })
    }
}

fn parse_url(endpoint: &str) -> Result<Url, TransportError> {
    Url::parse(endpoint).map_err(|error| TransportError::InvalidUrl(error.to_string()))
}

fn redirect_is_safe(previous: &[Url], next: &Url) -> bool {
    previous.len() <= MAX_REDIRECT_HOPS
        && previous.last().is_some_and(|previous| {
            matches!(
                redirect_mapping_relation(previous, next),
                "same_origin_non_webvpn" | "same_webvpn_mapping" | "default_port_normalized"
            )
        })
}

fn redirect_is_safe_for_method(previous: &[Url], next: &Url, initial_method: &Method) -> bool {
    if redirect_is_safe(previous, next) {
        return true;
    }
    if initial_method != Method::GET && initial_method != Method::HEAD {
        return false;
    }
    previous.len() <= MAX_REDIRECT_HOPS
        && (previous.last().is_some_and(|previous| {
            is_assessment_https_to_http_mapping_redirect(previous, next)
                || is_reserves_webvpn_shell_redirect(previous, next)
        }))
}

/// The reference course-reserve reader makes GETs through the fixed reserves
/// mapping. When WebVPN sends that request to its own login shell, following
/// the shell lets the adapter classify the response and start its existing
/// Identity recovery. Keep this exception tied to the two fixed read routes,
/// the reserves mapping, and a query-free same-origin shell URL.
fn is_reserves_webvpn_shell_redirect(previous: &Url, next: &Url) -> bool {
    if redirect_mapping_relation(previous, next) != "left_webvpn_mapping"
        || !matches!(next.path(), "/" | "/login" | "/login/")
        || next.query().is_some()
        || next.fragment().is_some()
        || !next.username().is_empty()
        || next.password().is_some()
    {
        return false;
    }

    let Some((protocol, mapping)) = webvpn_mapping_scope(previous) else {
        return false;
    };
    if mapping != crate::reserves_read::RESERVES_MAPPING_TOKEN
        || !matches!(protocol, "http" | "http-80")
    {
        return false;
    }

    let prefix = format!("/{protocol}/{mapping}");
    let Some(route) = previous.path().strip_prefix(&prefix) else {
        return false;
    };
    matches!(
        route,
        crate::reserves_read::RESERVES_SEARCH_PATH | crate::reserves_read::RESERVES_DETAIL_PATH
    )
}

/// A closed, non-sensitive route class for redirect diagnostics. Paths,
/// queries, host names, tickets, and other response data are never recorded.
fn redirect_target_class(source: &Url, target: &Url) -> &'static str {
    if !redirect_is_same_origin(source, target) {
        return "foreign_origin";
    }
    if !target.username().is_empty() || target.password().is_some() {
        return "unsafe_url_components";
    }
    if webvpn_mapping_scope(target).is_some() {
        return "webvpn_other_mapping";
    }
    let Some(path) = crate::webvpn_url::decoded_webvpn_navigation_path(target.path()) else {
        return "webvpn_invalid_encoding";
    };
    if path == "/" {
        return "webvpn_home";
    }
    if matches!(path.as_str(), "/login" | "/login/") {
        return "webvpn_login";
    }
    if path.starts_with("/wengine-vpn/") {
        return "webvpn_control_route";
    }

    let mut has_auth = false;
    let mut has_login = false;
    let mut has_sso = false;
    let mut has_redirect = false;
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        let segment = segment.to_ascii_lowercase();
        has_auth |= segment == "auth";
        has_login |= segment == "login";
        has_sso |= segment == "sso";
        has_redirect |= segment.starts_with("redirect") || segment == "callback";
    }
    if has_auth {
        "webvpn_auth_route"
    } else if has_login {
        "webvpn_login_route"
    } else if has_sso {
        "webvpn_sso_route"
    } else if has_redirect {
        "webvpn_redirect_route"
    } else if path.starts_with("/do/") {
        "webvpn_do_route"
    } else if path.starts_with("/ic-web/") {
        "webvpn_ic_web_route"
    } else if path.starts_with("/http/") || path.starts_with("/https/") {
        "webvpn_wrapper_route"
    } else if path.starts_with("/oauth/") {
        "webvpn_oauth_route"
    } else {
        "webvpn_other_route"
    }
}

fn is_assessment_https_to_http_mapping_redirect(previous: &Url, next: &Url) -> bool {
    if redirect_mapping_relation(previous, next) != "webvpn_https_to_http" {
        return false;
    }
    let (Some((protocol, mapping)), Some((next_protocol, next_mapping))) =
        (webvpn_mapping_scope(previous), webvpn_mapping_scope(next))
    else {
        return false;
    };
    // The assessment app is the only observed target that normalizes this
    // path segment from HTTPS to HTTP after its INFO handoff. Keep the token
    // exact and validate both paths after decoding WebVPN's nested escapes.
    mapping == crate::assessment_read::ASSESSMENT_MAPPING_TOKEN
        && next_mapping == mapping
        && matches!(protocol, "https" | "https-443")
        && matches!(next_protocol, "http" | "http-80")
        && crate::webvpn_url::redirect_path_stays_in_mapping(previous, protocol, mapping)
        && crate::webvpn_url::redirect_path_stays_in_mapping(next, next_protocol, next_mapping)
}

fn redirect_mapping_relation(previous: &Url, next: &Url) -> &'static str {
    if !redirect_is_same_origin(previous, next) {
        return "origin_changed";
    }
    match (webvpn_mapping_scope(previous), webvpn_mapping_scope(next)) {
        (None, None) => "same_origin_non_webvpn",
        (None, Some(_)) => "entered_webvpn_mapping",
        (Some(_), None) => "left_webvpn_mapping",
        (Some((protocol, mapping)), Some((next_protocol, next_mapping))) => {
            if next_mapping != mapping {
                "webvpn_mapping_changed"
            } else if !equivalent_default_port_mapping(protocol, next_protocol) {
                match (
                    webvpn_protocol_scheme(protocol),
                    webvpn_protocol_scheme(next_protocol),
                ) {
                    ("http", "https") => "webvpn_http_to_https",
                    ("https", "http") => "webvpn_https_to_http",
                    (left, right) if left != right => "webvpn_scheme_changed",
                    _ => "webvpn_nondefault_port_changed",
                }
            } else if !crate::webvpn_url::redirect_path_stays_in_mapping(
                next,
                next_protocol,
                next_mapping,
            ) {
                "webvpn_path_changed"
            } else if protocol == next_protocol {
                "same_webvpn_mapping"
            } else {
                "default_port_normalized"
            }
        }
    }
}

fn webvpn_protocol_scheme(protocol: &str) -> &str {
    protocol
        .split_once('-')
        .map_or(protocol, |(scheme, _)| scheme)
}

fn equivalent_default_port_mapping(left: &str, right: &str) -> bool {
    left == right
        || matches!((left, right), ("http", "http-80") | ("http-80", "http"))
        || matches!(
            (left, right),
            ("https", "https-443") | ("https-443", "https")
        )
}

/// WebVPN maps different origin services onto one HTTPS host. Host equality
/// is not authority to forward a business POST or its credentials to another
/// mapped service. Identity's explicitly validated SSO navigation uses its
/// own execute_once boundary and is not granted by this automatic redirect.
pub(crate) fn webvpn_mapping_scope(url: &Url) -> Option<(&str, &str)> {
    let (protocol, tail) = url.path().strip_prefix('/')?.split_once('/')?;
    let (scheme, port) = protocol.split_once('-').unwrap_or((protocol, ""));
    if !matches!(scheme, "http" | "https")
        || (!port.is_empty() && !port.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    const PREFIX: &str = "77726476706e69737468656265737421";
    if !tail.starts_with(PREFIX) {
        return None;
    }
    let end = tail
        .find(|ch: char| !ch.is_ascii_hexdigit())
        .unwrap_or(tail.len());
    // Also identify the mapping before an encoded slash, which the WebVPN
    // broker sometimes uses between the cipher host and service path.
    Some((protocol, &tail[..end]))
}

fn redirect_is_same_origin(previous: &Url, next: &Url) -> bool {
    let is_registrar_downgrade = previous.scheme() == "https"
        && next.scheme() == "http"
        && next
            .host_str()
            .is_some_and(|host| ALLOWED_HTTPS_TO_HTTP_REDIRECT_HOSTS.contains(&host));
    let same_host = previous.host_str() == next.host_str()
        && next.username().is_empty()
        && next.password().is_none()
        && next.fragment().is_none();
    let same_port = previous.port_or_known_default() == next.port_or_known_default()
        || (is_registrar_downgrade
            && previous.port_or_known_default() == Some(443)
            && next.port_or_known_default() == Some(80));
    if !same_host || !same_port {
        return false;
    }

    previous.scheme() == next.scheme() || is_registrar_downgrade
}

pub fn parse_jsonp<T>(body: &str, expected_callback: &str) -> Result<T, TransportError>
where
    T: DeserializeOwned,
{
    if !valid_callback_name(expected_callback) {
        return Err(JsonpError::InvalidExpectedCallback {
            expected: expected_callback.to_owned(),
        }
        .into());
    }

    let response = body.trim();
    let response = response
        .strip_prefix('\u{feff}')
        .unwrap_or(response)
        .trim_start();
    let Some(opening_parenthesis) = response.find('(') else {
        return Err(JsonpError::MalformedEnvelope {
            message: "missing opening parenthesis",
        }
        .into());
    };

    let actual_callback = response[..opening_parenthesis].trim();
    if !valid_callback_name(actual_callback) {
        return Err(JsonpError::InvalidCallback {
            actual: actual_callback.to_owned(),
        }
        .into());
    }
    if actual_callback != expected_callback {
        return Err(JsonpError::CallbackMismatch {
            expected: expected_callback.to_owned(),
            actual: actual_callback.to_owned(),
        }
        .into());
    }

    let Some(closing_parenthesis) = response.rfind(')') else {
        return Err(JsonpError::MalformedEnvelope {
            message: "missing closing parenthesis",
        }
        .into());
    };

    // One statement terminator is valid JSONP. No comments, additional
    // statements, or executable JavaScript are accepted or evaluated.
    if !matches!(response[closing_parenthesis + 1..].trim(), "" | ";") {
        return Err(JsonpError::TrailingContent.into());
    }

    if closing_parenthesis <= opening_parenthesis {
        return Err(JsonpError::MalformedEnvelope {
            message: "closing parenthesis precedes the payload",
        }
        .into());
    }

    let payload = response[opening_parenthesis + 1..closing_parenthesis].trim();
    if payload.is_empty() {
        return Err(JsonpError::EmptyPayload {
            callback: expected_callback.to_owned(),
        }
        .into());
    }

    serde_json::from_str(payload).map_err(|error| {
        JsonpError::PayloadDecode {
            message: error.to_string(),
        }
        .into()
    })
}

fn valid_callback_name(callback: &str) -> bool {
    if callback.is_empty() {
        return false;
    }

    callback.split('.').all(|segment| {
        let mut characters = segment.chars();
        let Some(first) = characters.next() else {
            return false;
        };
        if !(first == '_' || first == '$' || first.is_ascii_alphabetic()) {
            return false;
        }
        characters.all(|character| {
            character == '_' || character == '$' || character.is_ascii_alphanumeric()
        })
    })
}


/// Builds a cross-platform `rustls::ClientConfig` backed by `ring` and embedded
/// Mozilla root certificates (`webpki-roots`).
///
/// This eliminates native C/C++ `aws-lc-sys` build dependencies on Windows and
/// Android NDK, and avoids `rustls-platform-verifier-android`'s JNI startup
/// requirement on Android.
#[allow(deprecated)]
pub(crate) fn build_ring_webpki_tls_config() -> rustls::ClientConfig {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let _ = rustls::crypto::ring::default_provider().install_default();
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring provider supports safe default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_response_without_set_cookie_skips_disk_persistence() {
        let root = std::env::temp_dir().join(format!(
            "thukit-transport-skip-persist-{}",
            uuid::Uuid::new_v4()
        ));
        let lease = crate::session_persistence::begin_explicit_authority_with_opt_in(
            &root,
            "2020000001",
            true,
        )
        .expect("begin authority");
        let transport = CampusHttpTransport::new("thukit-test").expect("transport");
        transport
            .enable_cookie_snapshot_persistence_with_lease(
                &root,
                "2020000001",
                "0123456789abcdef0123456789abcdef",
                true,
                lease,
            )
            .expect("enable persistence");

        // No Set-Cookie and unchanged CookieJar => must skip locking and disk write.
        transport.persist_cookie_snapshot_after_response(false);
        assert!(
            crate::session_persistence::load_at_root(&root)
                .expect("load snapshot")
                .is_none(),
            "unchanged read-only response without Set-Cookie should not write snapshot"
        );

        // With Set-Cookie header => persists snapshot to disk.
        transport.persist_cookie_snapshot_after_response(true);
        assert!(
            crate::session_persistence::load_at_root(&root)
                .expect("load snapshot")
                .is_some(),
            "response with Set-Cookie should persist snapshot"
        );

        // Mutating the cookie jar without Set-Cookie header => snapshot bytes changed => persists.
        let before = crate::session_persistence::load_at_root(&root)
            .expect("load before")
            .expect("snapshot exists");
        let url = Url::parse("https://info.tsinghua.edu.cn/").expect("url");
        let header = HeaderValue::from_static("JSESSIONID=abc123; Path=/; Secure");
        transport
            .cookie_jar()
            .set_cookies(&mut std::iter::once(&header), &url);
        transport.persist_cookie_snapshot_after_response(false);
        let after = crate::session_persistence::load_at_root(&root)
            .expect("load after")
            .expect("snapshot exists");
        assert_ne!(
            before.cookie_store().expect("before bytes"),
            after.cookie_store().expect("after bytes"),
            "changed cookie jar should persist even when has_set_cookie is false"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
