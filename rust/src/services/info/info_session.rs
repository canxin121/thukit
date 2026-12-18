//! Cookie-aware INFO/WebVPN handoff and read-only news execution.
//
// This adapter is separate from the INFO route profiles and pure news
// parsers. It owns the orchestration needed to use them with the identity
// session's shared Cookie jar. It never exposes a cookie, CSRF value, ticket,
// HTML document, or server-provided URL in a result or diagnostic string.
//
// The WebVPN target prefix and yyfwid payload are configuration inputs. Older
// public clients contain encoded host mappings for one deployment, but those
// mappings are deployment details and must not be copied as constants into a
// new client.

use std::collections::BTreeMap;
use std::fmt;

use reqwest::{
    Method, StatusCode, Url,
    header::{CONTENT_DISPOSITION, CONTENT_TYPE, LOCATION},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    info::{InfoError, InfoParameterEncoding, InfoPortalProfile},
    info_client::{InfoClient, InfoClientConfig, InfoClientError, InfoHtmlClassification},
    info_news::{
        NewsDetail, NewsFeedKind, NewsItem, NewsPage, NewsParseError,
        NewsProfile, NewsRequestPlan, NewsSearchInput, NewsSourceOption, NewsSubscriptionRule,
        NewsWriteOutcome, parse_news_detail, parse_news_favorite_page,
        parse_news_page, parse_news_pdf, parse_news_sources, parse_news_subscription_page,
        parse_news_subscriptions, parse_news_system_pdf,
    },
    protocol::{CsrfToken, ServiceId, ServiceSessionState, UserIdentity},
    session::{SessionCoordinator, SessionError, SessionSnapshot},
    transport::{CampusHttpTransport, TransportError},
};

const DEFAULT_COOKIE_PATH: &str = "/wengine-vpn/cookie";
const DEFAULT_COOKIE_HOST: &str = "info.tsinghua.edu.cn";
const DEFAULT_COOKIE_SCHEME: &str = "https";
const DEFAULT_COOKIE_TARGET_PATH: &str = "/f/info/gxfw_fg/common/index";
const DEFAULT_IDENTITY_ORIGIN: &str = "https://id.tsinghua.edu.cn/";
// THUInfo core.verifyAndReLogin probes this account endpoint; F315... is
// Coremail's roaming selector, not an INFO session-establishment target.
const PORTAL_ACCOUNT_PATH: &str = "/b/info/gxfw_fg/common/grjbxx";
const DEFAULT_PORTAL_REDIRECT_PATH: &str =
    "/b/yyfw/vyyfwxx/info/portal_fg/common/onlineAppRedirect";
const DEFAULT_PDF_STREAM_PATH: &str = "/b/info/wj/downloadPdfStream";
const DEFAULT_SYSTEM_PDF_PATH: &str = "/tsinghua.war/yct.www.api/publish";
const NEWS_SOURCES_PATH: &str = "/b/info/gxfw_fg/common/querySubscribeInformationUnitList";
const NEWS_SUBSCRIPTIONS_PATH: &str = "/b/info/gxfw_fg/common/querySubscribeConditionNameList/XXFB";
const NEWS_FAVORITES_PATH: &str = "/b/info/gxfw_fg/common/queryFavoriteXxfbPageList";
const NEWS_SUBSCRIPTION_FEED_PATH: &str = "/b/info/gxfw_fg/common/querySubscribeInfomationPageList";

enum PersonalNewsRequest<'a> {
    Rules,
    Favorites(u32),
    Subscription { page: u32, rule_id: &'a str },
}
// Pinned to THUInfo's SYSC_PDF_NEWS_PREFIX; not an inferred host mapping.
const SYSTEM_PUBLICATION_MAPPING_ID: &str =
    "77726476706e69737468656265737421e3f5468534367f1e6d119aafd641303ceb8f9190006d6afc78336870";
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoWebVpnConfig {
    pub webvpn_base_url: Url,
    identity_origin: Url,
    pub target_prefix: String,
    pub cookie_path: String,
    pub cookie_host: String,
    pub cookie_scheme: String,
    pub cookie_target_path: String,
    pub portal: InfoClientConfig,
    pub news: NewsProfile,
    portal_encoding: InfoParameterEncoding,
}

impl InfoWebVpnConfig {
    pub fn new(
        webvpn_base_url: impl Into<String>,
        target_prefix: impl Into<String>,
    ) -> Result<Self, InfoSessionError> {
        let base_text = webvpn_base_url.into();
        let webvpn_base_url = Url::parse(&base_text)
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        validate_origin(&webvpn_base_url)?;

        let target_prefix = normalize_target_prefix(&target_prefix.into())?;
        let portal_path = append_target_path(&target_prefix, DEFAULT_PORTAL_REDIRECT_PATH)?;
        let portal_profile =
            InfoPortalProfile::new(portal_path).map_err(InfoSessionError::Profile)?;
        let portal = InfoClientConfig::new(webvpn_base_url.to_string(), portal_profile)?;

        let config = Self {
            webvpn_base_url,
            identity_origin: Url::parse(DEFAULT_IDENTITY_ORIGIN)
                .expect("default identity origin is a valid URL"),
            target_prefix,
            cookie_path: DEFAULT_COOKIE_PATH.to_owned(),
            cookie_host: DEFAULT_COOKIE_HOST.to_owned(),
            cookie_scheme: DEFAULT_COOKIE_SCHEME.to_owned(),
            cookie_target_path: DEFAULT_COOKIE_TARGET_PATH.to_owned(),
            portal,
            news: NewsProfile::standard(),
            portal_encoding: InfoParameterEncoding::Query,
        };
        config.validate()?;
        Ok(config)
    }

    /// Restrict server-issued login continuations to an explicitly supplied
    /// Identity origin. Production callers keep the deployed Identity origin
    /// above; loopback fixtures may provide their own distinct origin without
    /// weakening the origin or login-path checks.
    pub fn with_identity_origin(
        mut self,
        identity_origin: impl Into<String>,
    ) -> Result<Self, InfoSessionError> {
        let identity_origin = Url::parse(&identity_origin.into())
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        validate_origin(&identity_origin)?;
        self.identity_origin = identity_origin;
        self.validate()?;
        Ok(self)
    }

    pub fn with_cookie_target(
        mut self,
        host: impl Into<String>,
        scheme: impl Into<String>,
        path: impl Into<String>,
    ) -> Result<Self, InfoSessionError> {
        self.cookie_host = host.into();
        self.cookie_scheme = scheme.into();
        self.cookie_target_path = path.into();
        self.validate()?;
        Ok(self)
    }

    pub fn with_portal_encoding(
        mut self,
        encoding: InfoParameterEncoding,
    ) -> Result<Self, InfoSessionError> {
        self.portal_encoding = encoding;
        Ok(self)
    }

    pub fn portal_encoding(&self) -> InfoParameterEncoding {
        self.portal_encoding
    }

    pub fn target_url(&self, path: &str) -> Result<Url, InfoSessionError> {
        let path = append_target_path(&self.target_prefix, path)?;
        let endpoint = self
            .webvpn_base_url
            .join(&path)
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        if !same_origin(&self.webvpn_base_url, &endpoint) {
            return Err(InfoSessionError::InvalidConfig(
                "INFO target endpoint must stay on the WebVPN origin".to_owned(),
            ));
        }
        Ok(endpoint)
    }

    fn validate(&self) -> Result<(), InfoSessionError> {
        validate_origin(&self.webvpn_base_url)?;
        validate_origin(&self.identity_origin)?;
        // These fields are public deployment inputs. Revalidate the prefix
        // here so a caller cannot mutate a valid config into an unsafe route
        // before constructing the adapter.
        normalize_target_prefix(&self.target_prefix)?;
        validate_relative_path("cookie_path", &self.cookie_path)?;
        validate_relative_path("cookie_target_path", &self.cookie_target_path)?;
        validate_wire_value("cookie_host", &self.cookie_host, true)?;
        validate_wire_value("cookie_scheme", &self.cookie_scheme, true)?;
        self.news
            .validate()
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        Ok(())
    }

    fn is_identity_login_target(&self, url: &Url) -> bool {
        same_origin(&self.identity_origin, url) && is_identity_login_target(url)
    }
}

impl Default for InfoWebVpnConfig {
    fn default() -> Self {
        Self::new("https://webvpn.invalid/", "/https/")
            .expect("the metadata-only INFO profile must be valid")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalResourceAuthStage {
    HttpRejected,
    WebVpnLogin,
    IdentityLogin,
    DocumentLogin,
}

impl PortalResourceAuthStage {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::HttpRejected => "portal_resource_http_rejected",
            Self::WebVpnLogin => "portal_resource_webvpn_login",
            Self::IdentityLogin => "portal_resource_identity_login",
            Self::DocumentLogin => "portal_resource_document_login",
        }
    }
}

#[derive(Debug, Error)]
pub enum InfoSessionError {
    #[error("invalid INFO/WebVPN configuration: {0}")]
    InvalidConfig(String),

    #[error(transparent)]
    Client(#[from] InfoClientError),

    #[error(transparent)]
    Profile(#[from] InfoError),

    // A reqwest transport error may include the full request URL. News
    // requests carry `_csrf` in their query string, so keep that source
    // private at the INFO service boundary.
    #[error("INFO transport request failed")]
    Transport(#[from] TransportError),

    #[error(transparent)]
    Session(#[from] SessionError),

    #[error("unified identity session is not authenticated")]
    IdentityNotAuthenticated,

    #[error("unified identity session has no bound user")]
    IdentityUserMissing,

    #[error("INFO handoff user does not match the authenticated identity")]
    IdentityUserMismatch,

    #[error("INFO portal account request returned HTTP {status}")]
    PortalAccountStatus { status: StatusCode },

    #[error("INFO portal account response route is invalid")]
    PortalAccountPath,

    #[error("INFO mapped resource explicitly requires authentication")]
    PortalResourceLoginRequired,

    // Fixed phase only; do not carry status text, URL, document, or fields.
    #[error("INFO mapped resource authentication is unavailable")]
    PortalResourceAuthRequired(PortalResourceAuthStage),

    // An ephemeral server-issued navigation target, not authentication.
    // OpaqueUrl's Debug is redacted; Display deliberately omits its value.
    #[error("INFO portal resource requires an identity continuation")]
    PortalResourceContinuation(crate::info::OpaqueUrl),

    #[error("INFO mapped resource returned HTTP {status}")]
    PortalResourceStatus { status: StatusCode },

    #[error("INFO mapped resource did not return the expected portal document")]
    PortalResourceUnexpected,

    #[error("INFO portal account response is invalid")]
    PortalAccountResponse,

    #[error("INFO portal account does not match the restored identity")]
    PortalAccountMismatch,

    #[error("INFO cookie bootstrap returned HTTP {status}")]
    CookieBootstrapStatus { status: StatusCode },

    #[error("INFO cookie bootstrap did not provide CSRF evidence")]
    MissingCookieCsrf,

    #[error("INFO cookie bootstrap ended at an unexpected path")]
    CookieBootstrapPath,

    #[error("INFO handoff returned HTTP {status}")]
    HandoffStatus { status: StatusCode },

    #[error("INFO handoff returned a login page")]
    LoginRequired,

    #[error("INFO handoff did not return an authenticated service page")]
    SessionProofMissing,

    #[error("INFO handoff ended outside a safe mapped service path")]
    HandoffUnexpectedPath,

    /// A one-time handoff ticket was submitted and the result does not
    /// establish whether the service consumed it.  The exchange is never
    /// replayed; the caller must start a new handoff.
    #[error("INFO handoff did not report whether a one-time ticket was consumed")]
    HandoffOutcomeUnconfirmed,

    #[error("INFO response came from an unexpected origin")]
    UnexpectedOrigin,

    #[error("INFO news request returned HTTP {status}")]
    NewsHttpStatus { status: StatusCode },

    #[error("INFO news navigation repeated a URL")]
    NewsNavigationCycle,
    #[error("INFO news navigation exceeded its bounded hop limit")]
    NewsNavigationLimit,

    #[error("INFO news response came from an unexpected origin")]
    NewsUnexpectedOrigin,

    #[error("INFO news response ended outside the configured target path")]
    NewsUnexpectedPath,

    #[error("INFO news response could not be parsed: {0}")]
    News(#[from] NewsParseError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoSessionResult {
    pub snapshot: SessionSnapshot,
    /// The server-provided WebVPN handoff is retained only inside the Rust
    /// runtime so follow-up adapters can reuse the same mapped origin. It is
    /// intentionally not an FRB DTO and its Debug representation is redacted.
    pub roaming_url: crate::info::OpaqueUrl,
}

/// Public user profile returned by INFO's `/b/info/gxfw_fg/common/grjbxx`
/// account endpoint, optionally enriched with INFO roaming sources
/// (`icCardPicture`, `AUTHWEB` account settings, Coremail email).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoUserProfile {
    pub user_id: String,
    pub name: Option<String>,
    pub unit_code: Option<String>,
    pub unit_name: Option<String>,
    pub identity_type: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub academic_stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub masked_phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enrollment_ym: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campus: Option<String>,
    pub raw_fields: BTreeMap<String, String>,
}

pub struct InfoSessionAdapter {
    config: InfoWebVpnConfig,
    client: InfoClient,
    transport: CampusHttpTransport,
}

enum NewsLinkResolution {
    ApiArticleId(String),
    CompleteDetail(NewsDetail),
}

struct NewsDocumentResponse {
    // Fragment identifiers belong to browser navigation, not the HTTP target.
    // Preserve the validated hash separately from reqwest's response URL.
    navigation_fragment: Option<String>,
    status: StatusCode,
    final_url: Url,
    content_type: Option<String>,
    redirect_location: Option<String>,
    body: Vec<u8>,
}

impl fmt::Debug for InfoSessionAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InfoSessionAdapter")
            .field("config", &self.config)
            .field("client", &self.client)
            .field("transport", &"cookie-aware")
            .finish()
    }
}

impl InfoSessionAdapter {
    pub fn new(
        config: InfoWebVpnConfig,
        transport: CampusHttpTransport,
    ) -> Result<Self, InfoSessionError> {
        config.validate()?;
        let client = InfoClient::new(config.portal.clone())?;
        Ok(Self {
            config,
            client,
            transport,
        })
    }

    pub fn config(&self) -> &InfoWebVpnConfig {
        &self.config
    }

    pub fn client(&self) -> &InfoClient {
        &self.client
    }

    pub fn transport(&self) -> &CampusHttpTransport {
        &self.transport
    }

    /// Test restored portal cookies against the same account-bound endpoint
    /// as THUInfo, without entering a credential form or creating an SSO
    /// target session. The parsed user information is discarded in Rust.
    pub(crate) async fn probe_portal_account(
        &self,
        user: &UserIdentity,
    ) -> Result<CsrfToken, InfoSessionError> {
        self.probe_portal_account_with_resource(user, false).await
    }

    pub(crate) async fn probe_portal_account_with_resource(
        &self,
        user: &UserIdentity,
        initialize_resource: bool,
    ) -> Result<CsrfToken, InfoSessionError> {
        self.probe_portal_account_with_handoff(user, initialize_resource)
            .await
            .map_err(|error| match error {
                // Preserve the existing non-navigation API contract.
                InfoSessionError::PortalResourceContinuation(_)
                | InfoSessionError::PortalResourceAuthRequired(_) => {
                    InfoSessionError::PortalResourceLoginRequired
                }
                other => other,
            })
    }

    pub(crate) async fn probe_portal_account_with_handoff(
        &self,
        user: &UserIdentity,
        initialize_resource: bool,
    ) -> Result<CsrfToken, InfoSessionError> {
        self.probe_portal_account_with_handoff_profile(user, initialize_resource, None)
            .await
            .map(|(csrf, _)| csrf)
    }

    pub(crate) async fn probe_portal_account_with_handoff_profile(
        &self,
        user: &UserIdentity,
        initialize_resource: bool,
        bound_student_id: Option<&str>,
    ) -> Result<(CsrfToken, Option<InfoUserProfile>), InfoSessionError> {
        if user.username.trim().is_empty() {
            return Err(InfoSessionError::IdentityUserMissing);
        }
        let csrf = match self.bootstrap_cookie().await {
            Err(InfoSessionError::MissingCookieCsrf) if initialize_resource => {
                // The Wengine cookie API is a read of the target jar, not an
                // initializer. Visit the already-authenticated mapped portal
                // once before concluding that its cookie-only session failed.
                self.initialize_portal_resource().await?;
                self.bootstrap_cookie().await?
            }
            result => result?,
        };
        let endpoint = self.config.target_url(PORTAL_ACCOUNT_PATH)?;
        let query = [("_csrf".to_owned(), csrf.as_str().to_owned())];
        let response = self
            .transport
            .send(self.transport.client().get(endpoint.clone()).query(&query))
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        if is_authentication_status(status) || self.config.is_identity_login_target(&final_url) {
            return Err(InfoSessionError::LoginRequired);
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url)
            || final_url.path() != endpoint.path()
            || !query_matches(&query, &final_url)
            || response.headers().contains_key(LOCATION)
        {
            return Err(InfoSessionError::PortalAccountPath);
        }
        if !status.is_success() {
            return Err(InfoSessionError::PortalAccountStatus { status });
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        if is_login_page(&final_url, content_type.as_deref(), &body) {
            return Err(InfoSessionError::LoginRequired);
        }
        validate_portal_account_with_binding(&body, &user.username, bound_student_id)?;
        let profile = parse_portal_user_profile(&body).ok();
        Ok((csrf, profile))
    }

    async fn initialize_portal_resource(&self) -> Result<(), InfoSessionError> {
        let endpoint = self.config.target_url(DEFAULT_COOKIE_TARGET_PATH)?;
        let mut response = self
            .transport
            .send(self.transport.client().get(endpoint.clone()))
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let target = response
            .headers()
            .get(LOCATION)
            .map(|value| {
                let value = value
                    .to_str()
                    .map_err(|_| InfoSessionError::PortalResourceUnexpected)?;
                final_url
                    .join(value)
                    .map_err(|_| InfoSessionError::PortalResourceUnexpected)
            })
            .transpose()?;
        if let Some(target) = target.as_ref().filter(|_| status.is_redirection()) {
            tracing::debug!(
                target: "thukit::auth",
                event = "portal_route_decision",
                service = "webvpn",
                route_class = portal_resource_redirect_route_class(&self.config, target),
                route_decision = "http_location",
                hop = 0_u64,
            );
        }
        let login_target = |url: &Url| self.config.is_identity_login_target(url);
        // A mapped WebVPN resource can redirect to the gateway root before
        // the target application's login/SSO page is exposed.  The shared
        // transport deliberately stops at this cross-mapping transition so
        // it does not silently forward a business request into another
        // WebVPN mapping.  Treat only the public gateway entry routes as an
        // authentication boundary; arbitrary WebVPN paths remain ordinary
        // route/HTTP failures and must not trigger a credential replay.
        let webvpn_login = |url: &Url| {
            same_origin(&self.config.webvpn_base_url, url)
                && url.fragment().is_none()
                && (matches!(url.path(), "/" | "/login" | "/f/login")
                    || crate::portal_resume::mapped_identity_login_path(url))
        };
        if status.is_redirection() {
            if let Some(url) = target.as_ref().filter(|url| {
                self.config.is_identity_login_target(url)
                    && url.fragment().is_none()
                    && (url.path().starts_with("/do/off/ui/auth/login/form/")
                        || url.path() == "/do/off/ui/auth/login/redirect2Jsp")
            }) {
                // Preserve the server-selected app/context in Rust. Do not
                // start an unrelated hard-coded/new WebVPN login instead.
                let handoff = crate::info::OpaqueUrl::new(url.to_string())
                    .map_err(|_| InfoSessionError::PortalResourceUnexpected)?;
                return Err(InfoSessionError::PortalResourceContinuation(handoff));
            }
        }
        if is_authentication_status(status) {
            return Err(InfoSessionError::PortalResourceAuthRequired(
                PortalResourceAuthStage::HttpRejected,
            ));
        }
        if webvpn_login(&final_url) || target.as_ref().is_some_and(webvpn_login) {
            return Err(InfoSessionError::PortalResourceAuthRequired(
                PortalResourceAuthStage::WebVpnLogin,
            ));
        }
        if login_target(&final_url) || target.as_ref().is_some_and(login_target) {
            let stage = PortalResourceAuthStage::IdentityLogin;
            return Err(InfoSessionError::PortalResourceAuthRequired(stage));
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url)
            || target
                .as_ref()
                .is_some_and(|url| !same_origin(&self.config.webvpn_base_url, url))
        {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if !status.is_success() {
            return Err(InfoSessionError::PortalResourceStatus { status });
        }
        if final_url.path() != endpoint.path() || target.is_some() {
            return Err(InfoSessionError::PortalResourceUnexpected);
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(TransportError::Decode)? {
            if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err(InfoSessionError::PortalResourceUnexpected);
            }
            bytes.extend_from_slice(&chunk);
        }
        let body =
            std::str::from_utf8(&bytes).map_err(|_| InfoSessionError::PortalResourceUnexpected)?;
        if crate::identity_client::service_resource_document_requires_login(body) {
            return Err(InfoSessionError::PortalResourceAuthRequired(
                PortalResourceAuthStage::DocumentLogin,
            ));
        }
        if !looks_like_html_document(content_type.as_deref(), body) {
            return Err(InfoSessionError::PortalResourceUnexpected);
        }
        // This only initializes the target jar. CSRF + bound account proof
        // must still follow before the caller grants an authenticated service.
        Ok(())
    }

    /// INFO already is the information portal. Unlike mail/library targets,
    /// it must not call onlineAppRedirect with an unrelated application's id.
    /// Root proof may supply a freshly obtained CSRF to avoid another read.
    pub(crate) async fn establish_portal(
        &self,
        coordinator: &mut SessionCoordinator,
        user: UserIdentity,
        fresh_csrf: Option<CsrfToken>,
    ) -> Result<InfoSessionResult, InfoSessionError> {
        let identity = coordinator.registry().snapshot_for(ServiceId::Identity);
        if identity.state != ServiceSessionState::Authenticated {
            return Err(InfoSessionError::IdentityNotAuthenticated);
        }
        if identity.user.as_ref().map(|u| &u.username) != Some(&user.username) {
            return Err(InfoSessionError::IdentityUserMismatch);
        }
        coordinator.begin_authentication(ServiceId::Info)?;
        let result = async {
            let csrf = match fresh_csrf {
                Some(csrf) => csrf,
                None => self.bootstrap_cookie().await?,
            };
            let csrf = self.probe_news_with_csrf(csrf).await?;
            let home = self.config.target_url(DEFAULT_COOKIE_TARGET_PATH)?;
            let roaming_url =
                crate::info::OpaqueUrl::new(home.to_string()).map_err(InfoSessionError::Profile)?;
            let bound = coordinator.registry().bind_csrf(ServiceId::Info, csrf);
            let snapshot =
                coordinator.mark_authenticated(ServiceId::Info, user, None, Some(bound), None)?;
            Ok(InfoSessionResult {
                snapshot,
                roaming_url,
            })
        }
        .await;
        if result.is_err() {
            let _ = coordinator.cancel_authentication(ServiceId::Info);
        }
        result
    }

    pub async fn establish(
        &self,
        coordinator: &mut SessionCoordinator,
        user: UserIdentity,
        yyfwid: &str,
    ) -> Result<InfoSessionResult, InfoSessionError> {
        if coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .state
            != ServiceSessionState::Authenticated
        {
            return Err(InfoSessionError::IdentityNotAuthenticated);
        }
        if yyfwid.trim().is_empty() || yyfwid.chars().any(char::is_control) {
            return Err(InfoSessionError::InvalidConfig(
                "INFO yyfwid must be non-empty and contain no control characters".to_owned(),
            ));
        }

        let identity_user = coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .ok_or(InfoSessionError::IdentityUserMissing)?;
        if identity_user.username != user.username {
            return Err(InfoSessionError::IdentityUserMismatch);
        }

        coordinator.begin_authentication(ServiceId::Info)?;
        let result = self.establish_inner(coordinator, user, yyfwid).await;
        if result.is_err() {
            let _ = coordinator.cancel_authentication(ServiceId::Info);
        }
        result
    }

    /// Resolves a single INFO portal `onlineAppRedirect` roaming URL for any
    /// valid `yyfwid` without consuming the returned one-time ticket.
    ///
    /// Used by `CampusRuntime::prepare_webview_session` so embedded WebViews
    /// receive a fresh ticketed roaming URL mapped through WebVPN rather than
    /// hitting the unauthenticated `roamingToApp` redirector (which bounces to
    /// `id.tsinghua.edu.cn` and triggers 2FA).
    pub async fn resolve_roaming_url(
        &self,
        yyfwid: &str,
    ) -> Result<crate::info::OpaqueUrl, InfoSessionError> {
        if yyfwid.trim().is_empty()
            || yyfwid.chars().any(char::is_control)
            || yyfwid.contains(['/', '?', '#', ':'])
        {
            return Err(InfoSessionError::InvalidConfig(
                "INFO yyfwid must be non-empty and contain no control characters".to_owned(),
            ));
        }
        let csrf = self.bootstrap_cookie().await?;
        let roaming = self
            .client
            .online_app_redirect_with_encoding(
                &self.transport,
                yyfwid,
                csrf.as_str(),
                self.config.portal_encoding,
            )
            .await
            .map_err(map_info_handoff_error)?;
        Ok(roaming.roaming_url().clone())
    }

    /// Obtains and proves another INFO/WebVPN application handoff using the
    /// already authenticated identity Cookie jar.  This is used for services
    /// such as the library whose `yyfwid` differs from the main INFO portal.
    /// It deliberately does not mutate the INFO session registry again.
    pub async fn additional_roaming(
        &self,
        yyfwid: &str,
    ) -> Result<crate::info::OpaqueUrl, InfoSessionError> {
        if yyfwid.trim().is_empty()
            || yyfwid.chars().any(char::is_control)
            || yyfwid.contains(['/', '?', '#', ':'])
        {
            return Err(InfoSessionError::InvalidConfig(
                "INFO yyfwid must be non-empty and contain no control characters".to_owned(),
            ));
        }
        let csrf = self.bootstrap_cookie().await?;
        let roaming = self
            .client
            .online_app_redirect_with_encoding(
                &self.transport,
                yyfwid,
                csrf.as_str(),
                self.config.portal_encoding,
            )
            .await
            .map_err(map_info_handoff_error)?;
        // The portal response is only the handoff entry point.  The WebVPN
        // client may follow one or more same-origin redirects before the
        // application page is reached.  Return the URL that was actually
        // proved, rather than the stale entry point from `roamingurl`; the
        // caller will append service routes to this opaque mapping.
        let mapped = self.map_additional_roaming(yyfwid, roaming.roaming_url())?;
        let final_url = if yyfwid == crate::thos::ROAM_ID {
            crate::thos::follow_handoff(
                &self.transport,
                &self.config.webvpn_base_url,
                mapped.as_str(),
            )
            .await
            .map_err(|error| match error {
                crate::thos::ThosError::Session => InfoSessionError::LoginRequired,
                _ => InfoSessionError::HandoffUnexpectedPath,
            })?
        } else if yyfwid == crate::invoice_read::INVOICE_WEBVPN_TARGET {
            // The e-invoice application issues a one-time ticket on its roam
            // page and only then creates the application session.  The exchange
            // stays inside the invoice module, and an ambiguous exchange is
            // reported as unconfirmed rather than replayed.
            crate::invoice_read::follow_invoice_handoff(
                &self.transport,
                &self.config.webvpn_base_url,
                mapped.as_str(),
            )
            .await
            .map_err(|error| match error {
                crate::invoice_read::InvoiceHandoffError::Session => {
                    InfoSessionError::LoginRequired
                }
                crate::invoice_read::InvoiceHandoffError::Unconfirmed => {
                    InfoSessionError::HandoffOutcomeUnconfirmed
                }
                _ => InfoSessionError::HandoffUnexpectedPath,
            })?
        } else {
            self.probe_additional_roaming_page(mapped.as_str()).await?
        };
        crate::info::OpaqueUrl::new(final_url.to_string()).map_err(InfoSessionError::Profile)
    }

    /// THUInfo default roam applies parseUrl to the direct campus target.
    /// The selector determines the allowed mapping; no untrusted host table
    /// or arbitrary cross-origin request is learned from the response.
    pub(crate) fn map_additional_roaming(
        &self,
        selector: &str,
        target: &crate::info::OpaqueUrl,
    ) -> Result<crate::info::OpaqueUrl, InfoSessionError> {
        let url = Url::parse(target.as_str()).map_err(|_| InfoSessionError::UnexpectedOrigin)?;
        let known = match selector {
            // The registrar reports, including the physical-education test
            // result, all live behind the same campus target.
            "40470BB47E0849E9EF717983490BC964"
            | "287C0C6D90ABB364CD5FDF1495199962"
            | "BEABB32641DC4EC3510B048BAF42471A"
            | "B7EF0ADF9406335AD7905B30CD7B49B1"
            | "E35232808C08C8C5F199F13BF6B7F5D0"
            | crate::physical_exam_read::PHYSICAL_EXAM_WEBVPN_TARGET => (
                "zhjw.cic.tsinghua.edu.cn",
                "http",
                "77726476706e69737468656265737421eaff4b8b69336153301c9aa596522b20bc86e6e559a9b290",
            ),
            "3E401364BDD7AEA7EBF1EDE3F15ED4B7" => (
                "learn.tsinghua.edu.cn",
                "https",
                "77726476706e69737468656265737421fcf2408e297e7c4377068ea48d546d30ca8cc97bcc",
            ),
            // The reference maps both assessment aliases to this WebVPN
            // mapping and preserves the target's HTTP or HTTPS scheme. Keep the
            // host and scheme checks exact below; the alias does not permit an
            // arbitrary cross-origin target.
            crate::assessment_read::ASSESSMENT_WEBVPN_TARGET => {
                let mapping = crate::assessment_read::ASSESSMENT_MAPPING_TOKEN;
                if same_origin(&self.config.webvpn_base_url, &url) {
                    return accept_pre_mapped_roaming_target(
                        &self.config.webvpn_base_url,
                        target,
                        &url,
                        mapping,
                    );
                }
                let Some(host) = url.host_str() else {
                    return Err(InfoSessionError::UnexpectedOrigin);
                };
                if !matches!(
                    host,
                    "jxgl.cic.tsinghua.edu.cn" | "zhjwxk.cic.tsinghua.edu.cn"
                ) || !matches!(url.scheme(), "http" | "https")
                {
                    return Err(InfoSessionError::UnexpectedOrigin);
                }
                (host, url.scheme(), mapping)
            }
            crate::thos::ROAM_ID => ("thos.tsinghua.edu.cn", "https", crate::thos::MAPPING),
            // The sports-venue booking application is its own campus host
            // behind its own mapping. THUInfo reaches it with the `default`
            // roam policy and derives the scheme from the returned target URL.
            // Keep the host exact and accept only HTTP(S); the shared checks
            // below still pin the mapping, port, userinfo and path encoding.
            crate::sports_read::SPORTS_WEBVPN_TARGET => {
                if same_origin(&self.config.webvpn_base_url, &url) {
                    return accept_pre_mapped_roaming_target(
                        &self.config.webvpn_base_url,
                        target,
                        &url,
                        crate::sports_read::SPORTS_MAPPING_TOKEN,
                    );
                }
                if url.host_str() != Some("50.tsinghua.edu.cn")
                    || !matches!(url.scheme(), "http" | "https")
                {
                    return Err(InfoSessionError::UnexpectedOrigin);
                }
                (
                    "50.tsinghua.edu.cn",
                    url.scheme(),
                    crate::sports_read::SPORTS_MAPPING_TOKEN,
                )
            }
            // The e-invoice application's original URL is `dzpj.tsinghua.edu.cn`
            // — the reference derives that hostname from its own host table by
            // taking the name before `.tsinghua.edu.cn`, and its roaming branch
            // only fires when parsing that name produced this mapping.  The arm
            // grants nothing on its own: the shared checks below still pin the
            // scheme, port, userinfo and percent-encoding, and an input that
            // arrives already mapped must sit inside this module's own mapping
            // constant.
            crate::invoice_read::INVOICE_WEBVPN_TARGET => (
                "dzpj.tsinghua.edu.cn",
                "https",
                crate::invoice_read::INVOICE_MAPPING_TOKEN,
            ),
            // The bank payroll and the education-foundation payroll are two
            // path families on **one** host and one mapping: the reference
            // client's two search URLs differ only in `/yhdfcx` versus
            // `/yhdfcx_jjh`.  Both selectors are therefore registered against
            // the same pinning, and the read plan is what separates them.
            //
            // The hostname below is inferred, not evidenced: the reference
            // derives it from the roam response through its own host table and
            // no response body has been observed here.  The arm grants nothing
            // on its own — the shared checks still pin the scheme, port,
            // userinfo and percent-encoding, and an input that arrives already
            // mapped must sit inside this module's own mapping constant.
            crate::bank_read::BANK_WEBVPN_TARGET
            | crate::bank_read::FOUNDATION_BANK_WEBVPN_TARGET => (
                "yhdf.tsinghua.edu.cn",
                "http",
                crate::bank_read::BANK_MAPPING_TOKEN,
            ),
            // The graduate-income host is likewise inferred from the
            // reference's host table rather than from an observed response.
            crate::bank_read::GRADUATE_INCOME_WEBVPN_TARGET => (
                "zzjl.graduate.tsinghua.edu.cn",
                "http",
                crate::bank_read::GRADUATE_INCOME_MAPPING_TOKEN,
            ),
            // The course-reserve catalogue lives on its own campus host, reached
            // through one fixed WebVPN mapping.  Unlike the arms above, this
            // hostname is **evidenced** rather than inferred: a WebVPN mapping
            // token is the fixed ASCII prefix followed by AES-128-CFB of the
            // hostname under the same fixed key and IV, and decoding this
            // module's mapping token yields exactly this host.  The arm grants
            // nothing on its own — the shared checks below still pin the
            // scheme, port, userinfo and percent-encoding, and an input that
            // arrives already mapped must sit inside this module's own mapping
            // constant.
            //
            // The reference recovers this application with a separate
            // Identity login (`RESERVES_WEBVPN_TARGET`), not INFO roaming. The
            // Runtime owns that target-specific recovery after an expired read;
            // this selector is deliberately not dispatched here, so no arm is
            // registered for it.
            // The CAB study-room application is a third campus host, reached
            // through its own mapping.  As with the reserve catalogue above,
            // the hostname is **evidenced** rather than inferred: decoding this
            // module's mapping token with the fixed WebVPN key and IV yields
            // exactly this host, and the reference's own constants carry
            // `finalAddress=https:%2F%2Fcab.lib.tsinghua.edu.cn` verbatim.
            //
            // The reference recovers this application with its own
            // (`LIBRARY_ROOM_WEBVPN_TARGET`) Identity login and derives the
            // login-form app id from `…/auth/address`. The Runtime validates
            // that route and account binding directly; it is not an INFO roam,
            // so no selector arm is registered for this policy name here.
            _ => {
                if same_origin(&self.config.webvpn_base_url, &url) {
                    return Ok(target.clone());
                }
                return Err(InfoSessionError::UnexpectedOrigin);
            }
        };
        let (host, scheme, mapping) = known;
        if same_origin(&self.config.webvpn_base_url, &url) {
            return accept_pre_mapped_roaming_target(
                &self.config.webvpn_base_url,
                target,
                &url,
                mapping,
            );
        }
        if url.host_str() != Some(host)
            || url.scheme() != scheme
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || invalid_percent_encoding(url.path())
            || invalid_percent_encoding(url.query().unwrap_or_default())
            || path_contains_encoded_escape(url.path())
        {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        let mut mapped = self.config.webvpn_base_url.clone();
        let protocol = reference_protocol_segment(target.as_str(), &url)?;
        mapped.set_path(&format!("/{protocol}/{mapping}{}", url.path()));
        mapped.set_query(url.query());
        crate::info::OpaqueUrl::new(mapped.as_str()).map_err(InfoSessionError::Profile)
    }

    async fn establish_inner(
        &self,
        coordinator: &mut SessionCoordinator,
        user: UserIdentity,
        yyfwid: &str,
    ) -> Result<InfoSessionResult, InfoSessionError> {
        let csrf = self.bootstrap_cookie().await?;
        let roaming = self
            .client
            .online_app_redirect_with_encoding(
                &self.transport,
                yyfwid,
                csrf.as_str(),
                self.config.portal_encoding,
            )
            .await
            .map_err(map_info_handoff_error)?;

        let final_url = self
            .probe_roaming_page(roaming.roaming_url().as_str())
            .await?;
        // A non-login HTML handoff is only a navigation result. Prove the
        // actual INFO application session with the real news endpoint before
        // promoting the coordinator state. A valid empty dataList is still
        // accepted because its wrapper and endpoint have been verified.
        let csrf = self.probe_news_session().await?;
        let proved_roaming_url = crate::info::OpaqueUrl::new(final_url.to_string())
            .map_err(InfoSessionError::Profile)?;

        let bound_csrf = coordinator.registry().bind_csrf(ServiceId::Info, csrf);
        let snapshot =
            coordinator.mark_authenticated(ServiceId::Info, user, None, Some(bound_csrf), None)?;
        Ok(InfoSessionResult {
            snapshot,
            roaming_url: proved_roaming_url,
        })
    }

    async fn probe_news_session(&self) -> Result<CsrfToken, InfoSessionError> {
        // A fresh handoff may rotate target cookies before the news proof.
        let csrf = self.bootstrap_cookie().await?;
        self.probe_news_with_csrf(csrf).await
    }

    async fn probe_news_with_csrf(&self, csrf: CsrfToken) -> Result<CsrfToken, InfoSessionError> {
        let plan = self
            .config
            .news
            .list_request(1, 1, None, None)
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        let endpoint = self.config.target_url(plan.path())?;
        let expected_path = endpoint.path().to_owned();
        let mut query = plan.query_parameters().to_vec();
        query.push((
            plan.csrf_requirement().field.clone(),
            csrf.as_str().to_owned(),
        ));
        let request = self
            .transport
            .client()
            .get(endpoint)
            .query(&query)
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("INFO news probe: {error}"))
            })?;
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        let redirect_target = redirect_location
            .as_deref()
            .map(|location| resolve_location(&final_url, location))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        if redirect_target
            .as_ref()
            .is_some_and(|target| !same_origin(&self.config.webvpn_base_url, target))
            || !same_origin(&self.config.webvpn_base_url, &final_url)
        {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if self.config.is_identity_login_target(&final_url)
            || redirect_target
                .as_ref()
                .is_some_and(|target| self.config.is_identity_login_target(target))
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if is_authentication_status(status) {
            return Err(InfoSessionError::LoginRequired);
        }
        if redirect_target
            .as_ref()
            .is_some_and(|target| target.path() != expected_path)
        {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        if !status.is_success() {
            return Err(InfoSessionError::NewsHttpStatus { status });
        }
        if is_login_page(&final_url, content_type.as_deref(), &body) {
            return Err(InfoSessionError::LoginRequired);
        }
        if final_url.path() != expected_path || !query_matches(&query, &final_url) {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        if !path_has_prefix(final_url.path(), &self.config.target_prefix) {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        parse_news_page(&body, NewsFeedKind::List)
            .map(|_| csrf)
            .map_err(|error| match error {
                NewsParseError::HtmlLoginPage | NewsParseError::LoginRequired => {
                    InfoSessionError::LoginRequired
                }
                error => InfoSessionError::News(error),
            })
    }

    fn is_retryable_cookie_transport_error(err: &reqwest::Error) -> bool {
        err.is_connect() || err.is_timeout() || err.is_request()
    }

    async fn bootstrap_cookie(&self) -> Result<CsrfToken, InfoSessionError> {
        let endpoint = self
            .config
            .webvpn_base_url
            .join(&self.config.cookie_path)
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        const BACKOFF_MS: [u64; 2] = [150, 400];
        let mut attempt = 0usize;
        let response = loop {
            let result = self
                .transport
                .send(
                    self.transport
                        .client()
                        .request(Method::GET, endpoint.clone())
                        .query(&[
                            ("method", "get"),
                            ("host", self.config.cookie_host.as_str()),
                            ("scheme", self.config.cookie_scheme.as_str()),
                            ("path", self.config.cookie_target_path.as_str()),
                        ]),
                )
                .await;
            match result {
                Ok(resp) => break resp,
                Err(err)
                    if attempt < BACKOFF_MS.len()
                        && Self::is_retryable_cookie_transport_error(&err) =>
                {
                    tokio::time::sleep(std::time::Duration::from_millis(BACKOFF_MS[attempt])).await;
                    attempt += 1;
                }
                Err(err) => return Err(TransportError::Request(err).into()),
            }
        };
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::UnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        let redirect_target = redirect_location
            .as_deref()
            .map(|location| resolve_location(&final_url, location))
            .transpose()
            .map_err(|_| InfoSessionError::UnexpectedOrigin)?;
        if redirect_target
            .as_ref()
            .is_some_and(|target| !same_origin(&self.config.webvpn_base_url, target))
        {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if self.config.is_identity_login_target(&final_url)
            || redirect_target
                .as_ref()
                .is_some_and(|target| self.config.is_identity_login_target(target))
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if is_authentication_status(status) {
            return Err(InfoSessionError::LoginRequired);
        }
        if !status.is_success() {
            return Err(InfoSessionError::CookieBootstrapStatus { status });
        }
        let lower_body = body.to_ascii_lowercase();
        if is_login_page(&final_url, content_type.as_deref(), &lower_body) {
            return Err(InfoSessionError::LoginRequired);
        }
        let expected_query = [
            ("method".to_owned(), "get".to_owned()),
            ("host".to_owned(), self.config.cookie_host.clone()),
            ("scheme".to_owned(), self.config.cookie_scheme.clone()),
            ("path".to_owned(), self.config.cookie_target_path.clone()),
        ];
        if final_url.path() != self.config.cookie_path
            || !query_matches(&expected_query, &final_url)
        {
            return Err(InfoSessionError::CookieBootstrapPath);
        }
        // Wengine's response BODY describes cookies for the requested target
        // host/path. Its own Set-Cookie or a stale WebVPN-root cookie is not
        // evidence of the proxied INFO application's CSRF.
        let token = extract_cookie_token(&body, "XSRF-TOKEN")
            .and_then(CsrfToken::new)
            .ok_or(InfoSessionError::MissingCookieCsrf)?;
        // This is a proxied target cookie, not a Set-Cookie for WebVPN.
        // Pass the token only to the target API query; never overwrite the
        // wrapper's cookie jar or persist a fabricated root-domain CSRF.
        Ok(token)
    }

    async fn probe_roaming_page(&self, roaming_url: &str) -> Result<Url, InfoSessionError> {
        let url = Url::parse(roaming_url).map_err(|_| InfoSessionError::UnexpectedOrigin)?;
        if !same_origin(&self.config.webvpn_base_url, &url) {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if !path_has_prefix(url.path(), &self.config.target_prefix) {
            return Err(InfoSessionError::HandoffUnexpectedPath);
        }
        let response = self
            .transport
            .send(self.transport.client().request(Method::GET, url))
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::UnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok());
        let content_type = content_type.map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        let redirect_target = redirect_location
            .as_deref()
            .map(|location| resolve_location(&final_url, location))
            .transpose()
            .map_err(|_| InfoSessionError::UnexpectedOrigin)?;
        if redirect_target
            .as_ref()
            .is_some_and(|target| !same_origin(&self.config.webvpn_base_url, target))
        {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if self.config.is_identity_login_target(&final_url)
            || redirect_target
                .as_ref()
                .is_some_and(|target| self.config.is_identity_login_target(target))
        {
            return Err(InfoSessionError::LoginRequired);
        }
        // The HTTP authentication status is authoritative for this request.
        // Check it before interpreting a same-origin Location path; an
        // expired session may point at an arbitrary error or login route and
        // must not be reported as a route mismatch.
        if is_authentication_status(status) {
            return Err(InfoSessionError::LoginRequired);
        }
        if let Some(location) = redirect_location.as_deref() {
            let location = resolve_location(&final_url, location)?;
            if is_identity_login_path(&location.path().to_ascii_lowercase()) {
                return Err(InfoSessionError::LoginRequired);
            }
            if !path_has_prefix(location.path(), &self.config.target_prefix) {
                return Err(InfoSessionError::HandoffUnexpectedPath);
            }
        }
        if !status.is_success() {
            return Err(InfoSessionError::HandoffStatus { status });
        }
        let lower = body.to_ascii_lowercase();
        if is_login_page(&final_url, content_type.as_deref(), &lower) {
            return Err(InfoSessionError::LoginRequired);
        }
        if !path_has_prefix(final_url.path(), &self.config.target_prefix) {
            return Err(InfoSessionError::SessionProofMissing);
        }
        if body.trim().is_empty() || !looks_like_html_document(content_type.as_deref(), &lower) {
            return Err(InfoSessionError::SessionProofMissing);
        }
        Ok(final_url)
    }

    async fn probe_additional_roaming_page(
        &self,
        roaming_url: &str,
    ) -> Result<Url, InfoSessionError> {
        let url = Url::parse(roaming_url).map_err(|_| InfoSessionError::UnexpectedOrigin)?;
        let mapping_prefix =
            mapped_path_prefix(url.path()).ok_or(InfoSessionError::HandoffUnexpectedPath)?;
        validate_additional_roaming_url(&self.config.webvpn_base_url, &url, &mapping_prefix)?;

        let response = self
            .transport
            .send(self.transport.client().request(Method::GET, url))
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::UnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;

        if let Some(location) = redirect_location.as_deref() {
            let location = resolve_location(&final_url, location)?;
            if is_identity_login_path(&location.path().to_ascii_lowercase()) {
                return Err(InfoSessionError::LoginRequired);
            }
            validate_additional_roaming_url(
                &self.config.webvpn_base_url,
                &location,
                &mapping_prefix,
            )?;
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if is_authentication_status(status) {
            return Err(InfoSessionError::LoginRequired);
        }
        if !matches!(status.as_u16(), 200 | 201) {
            return Err(InfoSessionError::HandoffStatus { status });
        }
        let lower = body.to_ascii_lowercase();
        if is_login_page(&final_url, content_type.as_deref(), &lower) {
            return Err(InfoSessionError::LoginRequired);
        }
        validate_additional_roaming_url(&self.config.webvpn_base_url, &final_url, &mapping_prefix)?;
        // This is navigation, not a business read. THUInfo accepts an empty
        // 200/201 response here; callers must still read and parse the real
        // course home or classroom directory before promoting a service.
        Ok(final_url)
    }

    pub async fn fetch_news_list(
        &self,
        coordinator: &SessionCoordinator,
        page: u32,
        page_size: u32,
        source_id: Option<&str>,
        channel_id: Option<&str>,
    ) -> Result<NewsPage, InfoSessionError> {
        let plan = self
            .config
            .news
            .list_request(page, page_size, source_id, channel_id)
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        self.execute_news(coordinator, plan, NewsFeedKind::List)
            .await
    }

    pub async fn search_news(
        &self,
        coordinator: &SessionCoordinator,
        input: &NewsSearchInput,
    ) -> Result<NewsPage, InfoSessionError> {
        let plan = self
            .config
            .news
            .search_request(input)
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        self.execute_news(coordinator, plan, NewsFeedKind::Search)
            .await
    }

    pub async fn fetch_news_sources(
        &self,
        coordinator: &SessionCoordinator,
    ) -> Result<Vec<NewsSourceOption>, InfoSessionError> {
        let body = self
            .read_news_catalog(coordinator, NEWS_SOURCES_PATH, true)
            .await?;
        parse_news_sources(&body).map_err(map_news_detail_error)
    }

    /// One fixed INFO subscription list. The server's rule IDs remain in
    /// Rust; neither Flutter nor a log receives the underlying request URL.
    pub async fn fetch_news_subscriptions(
        &self,
        coordinator: &SessionCoordinator,
    ) -> Result<Vec<NewsSubscriptionRule>, InfoSessionError> {
        let body = self
            .read_personal_news(coordinator, PersonalNewsRequest::Rules)
            .await?;
        parse_news_subscriptions(&body).map_err(map_news_detail_error)
    }

    /// One read-only page for a rule ID previously read from this session's
    /// subscription list. Runtime owns the opaque selector/ID binding.
    pub async fn fetch_news_by_subscription(
        &self,
        coordinator: &SessionCoordinator,
        page: u32,
        rule_id: &str,
    ) -> Result<NewsPage, InfoSessionError> {
        let body = self
            .read_personal_news(
                coordinator,
                PersonalNewsRequest::Subscription { page, rule_id },
            )
            .await?;
        parse_news_subscription_page(&body).map_err(map_news_detail_error)
    }

    /// Reads every favorite page under one proven INFO session. A changing
    /// page count, duplicate ID, missing page, or upper bound is an error;
    /// none of those conditions can become a successful partial list.
    pub async fn fetch_all_favorite_news(
        &self,
        coordinator: &SessionCoordinator,
    ) -> Result<Vec<NewsItem>, InfoSessionError> {
        let first = self
            .read_personal_news(coordinator, PersonalNewsRequest::Favorites(1))
            .await?;
        let first = parse_news_favorite_page(&first).map_err(map_news_detail_error)?;
        let total_pages = first.total_pages;
        let mut items = first.items;
        let mut ids = items
            .iter()
            .map(|item| item.id.clone())
            .collect::<std::collections::HashSet<_>>();
        if ids.len() != items.len() || items.len() > 5_000 {
            return Err(InfoSessionError::News(
                NewsParseError::CatalogMalformedPayload { kind: "favorites" },
            ));
        }
        for page in 2..=total_pages {
            let body = self
                .read_personal_news(coordinator, PersonalNewsRequest::Favorites(page))
                .await?;
            let next = parse_news_favorite_page(&body).map_err(map_news_detail_error)?;
            if next.total_pages != total_pages || next.items.is_empty() {
                return Err(InfoSessionError::News(
                    NewsParseError::CatalogMalformedPayload { kind: "favorites" },
                ));
            }
            for item in next.items {
                if !ids.insert(item.id.clone()) || items.len() >= 5_000 {
                    return Err(InfoSessionError::News(
                        NewsParseError::CatalogMalformedPayload { kind: "favorites" },
                    ));
                }
                items.push(item);
            }
        }
        Ok(items)
    }

    /// Only three pinned reference routes are admitted. All share the normal
    /// INFO CSRF bootstrap, cookie jar and CampusHttpTransport gate.
    async fn read_personal_news(
        &self,
        coordinator: &SessionCoordinator,
        operation: PersonalNewsRequest<'_>,
    ) -> Result<String, InfoSessionError> {
        let (path, stage, form) = match operation {
            PersonalNewsRequest::Rules => (NEWS_SUBSCRIPTIONS_PATH, "info_subscriptions", None),
            PersonalNewsRequest::Favorites(page)
                if (1..=crate::info_news::MAX_FAVORITE_PAGES).contains(&page) =>
            {
                (
                    NEWS_FAVORITES_PATH,
                    "info_favorites",
                    Some(vec![("currentPage", page.to_string())]),
                )
            }
            PersonalNewsRequest::Subscription { page, rule_id }
                if (1..=100).contains(&page)
                    && !rule_id.is_empty()
                    && rule_id.len() <= 128
                    && !rule_id.chars().any(|character| {
                        character.is_control()
                            || character.is_whitespace()
                            || matches!(character, '/' | '\\' | '?' | '#' | '&' | '=')
                    }) =>
            {
                (
                    NEWS_SUBSCRIPTION_FEED_PATH,
                    "info_subscription_feed",
                    Some(vec![
                        ("currentPage", page.to_string()),
                        ("dyid", rule_id.to_owned()),
                    ]),
                )
            }
            _ => {
                return Err(InfoSessionError::InvalidConfig(
                    "INFO personal news selector is invalid".to_owned(),
                ));
            }
        };
        let csrf = self.news_csrf(coordinator).await?;
        let endpoint = self.config.target_url(path)?;
        let expected_path = endpoint.path().to_owned();
        let query = [("_csrf".to_owned(), csrf.as_str().to_owned())];
        let request = match form {
            Some(form) => self
                .transport
                .client()
                .post(endpoint)
                .query(&query)
                .form(&form)
                .build()
                .map_err(TransportError::Request)?,
            None => self
                .transport
                .client()
                .get(endpoint)
                .query(&query)
                .build()
                .map_err(TransportError::Request)?,
        };
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        tracing::info!(target: "thukit::validation", event = "info_personal_response",
            business_stage = stage, http_status = status.as_u16(), redirect_present = location.is_some());
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if self.config.is_identity_login_target(&final_url)
            || location.as_deref().is_some_and(|value| {
                resolve_location(&final_url, value)
                    .is_ok_and(|target| self.config.is_identity_login_target(&target))
            })
            || is_authentication_status(status)
            || is_login_page(&final_url, content_type.as_deref(), &body)
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if location.is_some()
            || !status.is_success()
            || final_url.path() != expected_path
            || !path_has_prefix(final_url.path(), &self.config.target_prefix)
            || !query_matches(&query, &final_url)
        {
            return Err(if !status.is_success() && location.is_none() {
                InfoSessionError::NewsHttpStatus { status }
            } else {
                InfoSessionError::NewsUnexpectedPath
            });
        }
        Ok(body)
    }

    async fn read_news_catalog(
        &self,
        coordinator: &SessionCoordinator,
        path: &'static str,
        include_empty_channel: bool,
    ) -> Result<String, InfoSessionError> {
        let csrf = self.news_csrf(coordinator).await?;
        let endpoint = self.config.target_url(path)?;
        let expected_path = endpoint.path().to_owned();
        let mut query = Vec::with_capacity(2);
        if include_empty_channel {
            query.push(("lmid".to_owned(), String::new()));
        }
        query.push(("_csrf".to_owned(), csrf.as_str().to_owned()));
        let request = self
            .transport
            .client()
            .get(endpoint)
            .query(&query)
            .build()
            .map_err(TransportError::Request)?;
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        let business_stage = "info_catalog_sources";
        tracing::info!(target: "thukit::validation", event = "info_catalog_response",
            business_stage, http_status = status.as_u16(), redirect_present = location.is_some());
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if self.config.is_identity_login_target(&final_url)
            || location.as_deref().is_some_and(|value| {
                resolve_location(&final_url, value)
                    .is_ok_and(|target| self.config.is_identity_login_target(&target))
            })
            || is_authentication_status(status)
            || is_login_page(&final_url, content_type.as_deref(), &body)
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if location.is_some()
            || !status.is_success()
            || final_url.path() != expected_path
            || !path_has_prefix(final_url.path(), &self.config.target_prefix)
            || !query_matches(&query, &final_url)
        {
            return Err(if !status.is_success() && location.is_none() {
                InfoSessionError::NewsHttpStatus { status }
            } else {
                InfoSessionError::NewsUnexpectedPath
            });
        }
        Ok(body)
    }

    /// Dispatches one news write and classifies what the service said.
    ///
    /// The plan is built by [`crate::info_news::NewsProfile`], so the relative
    /// path, the wire fields and the CSRF placement are decided there.  This
    /// method only adds the cookie-derived CSRF value, runs the request through
    /// the shared transport gate, and applies the same same-origin,
    /// exact-path and no-redirect rules the reads use.
    ///
    /// It is dispatched exactly once.  A transport failure after the request
    /// was built, an unexpected origin or path, and an unfamiliar body all come
    /// back as [`NewsWriteOutcome::Unrecognized`]; a service-side refusal comes
    /// back as [`NewsWriteOutcome::Refused`].  None of them is retried here: a
    /// second dispatch of a write whose effect is unknown is a replay of it.
    pub async fn execute_news_write(
        &self,
        coordinator: &SessionCoordinator,
        plan: NewsRequestPlan,
    ) -> Result<NewsWriteOutcome, InfoSessionError> {
        if !plan.operation().is_write() {
            return Err(InfoSessionError::InvalidConfig(
                "INFO news write plan is not a write".to_owned(),
            ));
        }
        let csrf = self.news_csrf(coordinator).await?;
        let endpoint = self.config.target_url(plan.path())?;
        let expected_path = endpoint.path().to_owned();
        let mut query = plan.query_parameters().to_vec();
        let mut form = plan.form_parameters().to_vec();
        match plan.csrf_requirement().placement {
            crate::info_news::NewsParameterPlacement::Query => query.push((
                plan.csrf_requirement().field.clone(),
                csrf.as_str().to_owned(),
            )),
            crate::info_news::NewsParameterPlacement::Form => form.push((
                plan.csrf_requirement().field.clone(),
                csrf.as_str().to_owned(),
            )),
        }
        let method = match plan.method() {
            crate::info_news::NewsHttpMethod::Get => Method::GET,
            crate::info_news::NewsHttpMethod::Post => Method::POST,
        };
        let builder = self.transport.client().request(method.clone(), endpoint);
        let builder = if method == Method::GET {
            builder.query(&query)
        } else {
            builder.query(&query).form(&form)
        };
        let request = builder.build().map_err(|error| {
            InfoSessionError::InvalidConfig(format!("INFO news write request: {error}"))
        })?;
        // Two of the four news writes are GETs that carry `_csrf` in the query,
        // so the transport cannot recognise them as writes from the request
        // alone. Take the whole gate explicitly and stop after the first
        // response: a write must never share the bounded read slots, and a
        // redirect hop would be a second dispatch of a write whose effect is
        // already unknown.
        let response = match self
            .transport
            .execute_once_exclusive(self.transport.client(), request)
            .await
        {
            Ok(response) => response,
            Err(error) => {
                // The request was built and handed to the transport, so a
                // failure here cannot be told apart from a dispatch whose
                // answer was lost.  Nothing may be sent again, and the caller
                // is told the outcome is unknown rather than failed.  The
                // error text is deliberately dropped: a reqwest failure may
                // name the request URL, and this URL carries the CSRF value.
                let _ = error;
                tracing::warn!(target: "thukit::validation",
                    event = "info_news_write_dispatch_failed",
                    business_stage = "info_news_write");
                return Ok(NewsWriteOutcome::Unrecognized);
            }
        };
        let status = response.status();
        let final_url = response.url().clone();
        let location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        tracing::info!(target: "thukit::validation", event = "info_news_write_response",
            business_stage = "info_news_write", http_status = status.as_u16(),
            redirect_present = location.is_some());
        let bytes = crate::telemetry::timing::read_bounded_bytes(
            response,
            crate::info_news::MAX_NEWS_WRITE_RESPONSE_BYTES,
        )
        .await
        .map_err(|error| {
            // The request has already left, so a truncated or oversized answer
            // leaves the outcome unknown rather than failed.  The message is
            // fixed text: a transport error may name the request URL, and this
            // URL carries the CSRF value.
            let _ = error;
            InfoSessionError::Transport(TransportError::DecodeBody {
                message: "INFO news write response could not be read".to_owned(),
            })
        })?;
        let body = String::from_utf8_lossy(&bytes).into_owned();
        if !same_origin(&self.config.webvpn_base_url, &final_url)
            || self.config.is_identity_login_target(&final_url)
            || is_authentication_status(status)
            || is_login_page(&final_url, content_type.as_deref(), &body)
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if location.is_some()
            || !status.is_success()
            || final_url.path() != expected_path
            || !path_has_prefix(final_url.path(), &self.config.target_prefix)
            || !query_matches(&query, &final_url)
        {
            // A refused hop, a page we did not ask for, or a body we do not
            // recognise: the request has already left, so the effect is
            // unknown rather than failed. Never redispatched.
            return Ok(NewsWriteOutcome::Unrecognized);
        }
        Ok(crate::info_news::classify_news_write(&body))
    }

    /// Fetches and parses one INFO article through the same authenticated
    /// WebVPN session used by list and search.
    pub async fn fetch_news_detail(
        &self,
        coordinator: &SessionCoordinator,
        article_id: &str,
    ) -> Result<NewsDetail, InfoSessionError> {
        let article_id = article_id.trim();
        if article_id.is_empty() {
            return Err(InfoSessionError::InvalidConfig(
                "INFO article identifier or link must not be empty".to_owned(),
            ));
        }

        // The current INFO API accepts xxid directly, while the reference
        // client receives a list link and first opens it to recover the
        // page's real xxid. Keep both forms at this boundary because the
        // existing runtime action exposes one String and cannot change its
        // bridge signature here. Legacy HTML and PDF links complete inside
        // resolve_news_link and therefore do not fall through to a fake JSON
        // success.
        let resolved = if looks_like_news_link(article_id) {
            self.resolve_news_link(coordinator, article_id).await?
        } else {
            NewsLinkResolution::ApiArticleId(article_id.to_owned())
        };
        match resolved {
            NewsLinkResolution::CompleteDetail(detail) => Ok(detail),
            NewsLinkResolution::ApiArticleId(resolved_id) => {
                let plan = self
                    .config
                    .news
                    .detail_request(&resolved_id)
                    .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
                let mut detail = self.execute_news_detail(coordinator, plan).await?;
                if detail.id.is_empty() {
                    detail.id = resolved_id;
                } else if detail.id != resolved_id {
                    // A valid article envelope is not evidence that the
                    // requested article was returned. Missing IDs may be
                    // filled from the request, but conflicting IDs must not
                    // silently substitute another article or poison caches.
                    return Err(InfoSessionError::News(
                        NewsParseError::DetailMalformedPayload {
                            field: "object.xxDto.xxid".to_owned(),
                            reason: "article identifier does not match the request".to_owned(),
                        },
                    ));
                }
                Ok(detail)
            }
        }
    }

    async fn resolve_news_link(
        &self,
        coordinator: &SessionCoordinator,
        link: &str,
    ) -> Result<NewsLinkResolution, InfoSessionError> {
        // Refresh and prove the same INFO session before opening the article
        // page. The article navigation itself intentionally carries no CSRF
        // query parameter; the subsequent JSON detail request does.
        self.news_csrf(coordinator).await?;
        let (endpoint, _initial_mapping, _) = self.news_link_target(link)?;
        let response = self.get_news_document(endpoint).await?;
        let mapping_prefix = self.approved_news_mapping(&response.final_url)?;
        let publication_id = safe_publication_fragment(response.navigation_fragment.as_deref())?;
        self.validate_news_document_response(&response, &mapping_prefix, None)?;

        if is_pdf_response(&response.final_url, response.content_type.as_deref()) {
            return parse_news_pdf(&response.body)
                .map(NewsLinkResolution::CompleteDetail)
                .map_err(map_news_detail_error);
        }

        let body = document_text(&response)?;
        if let Some(publication_id) = publication_id {
            return self
                .fetch_system_pdf(coordinator, &mapping_prefix, &publication_id)
                .await
                .map(NewsLinkResolution::CompleteDetail);
        }
        if let Some(xxid) = extract_news_xxid(&body) {
            return Ok(NewsLinkResolution::ApiArticleId(xxid));
        }

        if contains_play_file_marker(&body) {
            return self
                .resolve_play_file(coordinator, response.final_url.clone(), &body)
                .await;
        }

        crate::info_news::parse_news_legacy_detail_for_url(&body, response.final_url.as_str())
            .map(NewsLinkResolution::CompleteDetail)
            .map_err(map_news_detail_error)
    }

    fn news_link_url(&self, link: &str) -> Result<Url, InfoSessionError> {
        self.news_link_target(link).map(|(url, _, _)| url)
    }

    fn news_link_target(
        &self,
        link: &str,
    ) -> Result<(Url, String, Option<String>), InfoSessionError> {
        if link.chars().any(char::is_control) {
            return Err(InfoSessionError::InvalidConfig(
                "INFO article link contains a control character".to_owned(),
            ));
        }

        let parsed = Url::parse(link).ok();
        let (path, query, mapping_prefix, publication_id) = if let Some(url) = parsed {
            if !same_origin(&self.config.webvpn_base_url, &url) {
                return Err(InfoSessionError::NewsUnexpectedOrigin);
            }
            let publication_id = safe_publication_fragment(url.fragment())?;
            let path = url.path().to_owned();
            let mapping_prefix = self.mapping_prefix_for_absolute_path(&path)?;
            (
                path,
                url.query().map(str::to_owned),
                mapping_prefix,
                publication_id,
            )
        } else {
            if !link.starts_with('/') || link.starts_with("//") {
                return Err(InfoSessionError::InvalidConfig(
                    "INFO article link must be an absolute same-origin URL or a relative path"
                        .to_owned(),
                ));
            }
            let (without_fragment, fragment) = split_safe_publication_fragment(link)?;
            let (path, query) = without_fragment
                .split_once('?')
                .unwrap_or((without_fragment.as_str(), ""));
            if path.is_empty()
                || path.starts_with("//")
                || path.contains('#')
                || path.contains("..")
                || path.contains("://")
                || invalid_percent_encoding(path)
                || path_contains_encoded_escape(path)
                || invalid_percent_encoding(query)
            {
                return Err(InfoSessionError::InvalidConfig(
                    "INFO article link path is invalid".to_owned(),
                ));
            }
            let (mapping_prefix, target_path) = if path_has_prefix(path, &self.config.target_prefix)
            {
                (self.config.target_prefix.clone(), path.to_owned())
            } else if is_webvpn_mapped_path(path) {
                let Some(mapping_prefix) = mapped_path_prefix(path) else {
                    return Err(InfoSessionError::NewsUnexpectedPath);
                };
                if path == mapping_prefix {
                    return Err(InfoSessionError::NewsUnexpectedPath);
                }
                (mapping_prefix, path.to_owned())
            } else {
                (
                    self.config.target_prefix.clone(),
                    format!("{}{path}", self.config.target_prefix),
                )
            };
            (
                target_path,
                (!query.is_empty()).then(|| query.to_owned()),
                mapping_prefix,
                fragment,
            )
        };

        if path.is_empty()
            || path == mapping_prefix
            || path.contains(['\\', '?', '#'])
            || path.contains("..")
            || invalid_percent_encoding(&path)
            || path_contains_encoded_escape(&path)
            || !path_has_prefix(&path, &mapping_prefix)
        {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        let mut endpoint = self.config.webvpn_base_url.clone();
        endpoint.set_path(&path);
        endpoint.set_query(query.as_deref());
        let fragment = publication_id.as_ref().map(|id| format!("/publish/{id}"));
        endpoint.set_fragment(fragment.as_deref());
        if !same_origin(&self.config.webvpn_base_url, &endpoint)
            || !path_has_prefix(endpoint.path(), &mapping_prefix)
        {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        Ok((endpoint, mapping_prefix, publication_id))
    }

    fn mapping_prefix_for_absolute_path(&self, path: &str) -> Result<String, InfoSessionError> {
        if path_has_prefix(path, &self.config.target_prefix) {
            return Ok(self.config.target_prefix.clone());
        }
        if is_webvpn_mapped_path(path) {
            return mapped_path_prefix(path).ok_or(InfoSessionError::NewsUnexpectedPath);
        }
        Err(InfoSessionError::NewsUnexpectedPath)
    }

    async fn resolve_play_file(
        &self,
        coordinator: &SessionCoordinator,
        final_endpoint: Url,
        initial_body: &str,
    ) -> Result<NewsLinkResolution, InfoSessionError> {
        if let Some(file_id) =
            extract_file_id_from_url(&final_endpoint).or_else(|| extract_play_file_id(initial_body))
        {
            return self
                .fetch_pdf_stream(coordinator, &file_id)
                .await
                .map(NewsLinkResolution::CompleteDetail);
        }
        // Some reference deployments reveal fileId only on a second GET.
        // Never revisit an original ticket-bearing entry URL; retain the
        // transport's existing consuming-navigation guard for this boundary.
        let request = self
            .transport
            .client()
            .get(final_endpoint.clone())
            .build()
            .map_err(TransportError::Request)?;
        if CampusHttpTransport::dispatch_requires_exclusivity(&request) {
            return Err(InfoSessionError::News(
                NewsParseError::DetailLinkMissingFileId,
            ));
        }
        let navigation = self.get_news_document(final_endpoint).await?;
        let mapping = self.approved_news_mapping(&navigation.final_url)?;
        self.validate_news_document_response(&navigation, &mapping, None)?;
        if is_pdf_response(&navigation.final_url, navigation.content_type.as_deref()) {
            return parse_news_pdf(&navigation.body)
                .map(NewsLinkResolution::CompleteDetail)
                .map_err(map_news_detail_error);
        }
        let body = document_text(&navigation)?;
        let file_id = extract_file_id_from_url(&navigation.final_url)
            .or_else(|| extract_play_file_id(body))
            .ok_or(InfoSessionError::News(
                NewsParseError::DetailLinkMissingFileId,
            ))?;
        self.fetch_pdf_stream(coordinator, &file_id)
            .await
            .map(NewsLinkResolution::CompleteDetail)
    }

    async fn fetch_pdf_stream(
        &self,
        coordinator: &SessionCoordinator,
        file_id: &str,
    ) -> Result<NewsDetail, InfoSessionError> {
        let mapping_prefix = &self.config.target_prefix;
        validate_detail_component(file_id, "file_id")?;
        let path = format!("{DEFAULT_PDF_STREAM_PATH}/{file_id}");
        let endpoint = self.mapped_target_url(mapping_prefix, &path)?;
        let csrf = self.news_csrf(coordinator).await?;
        let request = self
            .transport
            .client()
            .get(endpoint.clone())
            .query(&[("_csrf", csrf.as_str())])
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("INFO PDF request: {error}"))
            })?;
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(TransportError::Request)?;
        let response = self.read_news_response(response, true).await?;
        self.validate_news_document_response(&response, mapping_prefix, Some(endpoint.path()))?;
        parse_news_pdf(&response.body).map_err(map_news_detail_error)
    }

    async fn fetch_system_pdf(
        &self,
        coordinator: &SessionCoordinator,
        mapping_prefix: &str,
        publication_id: &str,
    ) -> Result<NewsDetail, InfoSessionError> {
        self.ensure_info_snapshot(coordinator)?;
        if !news_navigation::is_system_publication_mapping(mapping_prefix) {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        validate_detail_component(publication_id, "publication_id")?;
        let path = format!("{DEFAULT_SYSTEM_PDF_PATH}/{publication_id}");
        let endpoint = self.mapped_target_url(mapping_prefix, &path)?;
        let request = self
            .transport
            .client()
            .get(endpoint.clone())
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("INFO system PDF request: {error}"))
            })?;
        let response = self
            .transport
            .execute_once(self.transport.client(), request)
            .await
            .map_err(TransportError::Request)?;
        let response = self.read_news_response(response, false).await?;
        self.validate_news_document_response(&response, mapping_prefix, Some(endpoint.path()))?;
        let body = document_text(&response)?;
        let mut detail = parse_news_system_pdf(&body).map_err(map_news_detail_error)?;
        if detail.id.is_empty() {
            detail.id = publication_id.to_owned();
        }
        Ok(detail)
    }

    fn mapped_target_url(&self, mapping_prefix: &str, path: &str) -> Result<Url, InfoSessionError> {
        validate_mapping_prefix(mapping_prefix)?;
        validate_relative_path("news_detail_path", path)?;
        let full_path = format!("{}{}", mapping_prefix.trim_end_matches('/'), path);
        let endpoint = self
            .config
            .webvpn_base_url
            .join(&full_path)
            .map_err(|error| InfoSessionError::InvalidConfig(error.to_string()))?;
        if !same_origin(&self.config.webvpn_base_url, &endpoint)
            || !path_has_prefix(endpoint.path(), mapping_prefix)
        {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        Ok(endpoint)
    }

    async fn get_news_document(
        &self,
        endpoint: Url,
    ) -> Result<NewsDocumentResponse, InfoSessionError> {
        self.get_reference_news_document(endpoint).await
    }

    async fn read_news_response(
        &self,
        response: reqwest::Response,
        binary_hint: bool,
    ) -> Result<NewsDocumentResponse, InfoSessionError> {
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let binary_hint = binary_hint || is_pdf_response(&final_url, content_type.as_deref());
        let body = if binary_hint {
            crate::telemetry::timing::read_bytes(response)
                .await
                .map_err(TransportError::Decode)?
                .to_vec()
        } else {
            crate::telemetry::timing::read_text(response)
                .await
                .map_err(TransportError::Decode)?
                .into_bytes()
        };
        Ok(NewsDocumentResponse {
            navigation_fragment: None,
            status,
            final_url,
            content_type,
            redirect_location,
            body,
        })
    }

    fn validate_news_document_response(
        &self,
        response: &NewsDocumentResponse,
        mapping_prefix: &str,
        expected_path: Option<&str>,
    ) -> Result<(), InfoSessionError> {
        let redirect_target = response
            .redirect_location
            .as_deref()
            .filter(|_| matches!(response.status.as_u16(), 301 | 302 | 303 | 307 | 308))
            .map(|location| resolve_location(&response.final_url, location))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        if !same_origin(&self.config.webvpn_base_url, &response.final_url) {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if self.news_login_target(&response.final_url)
            || redirect_target
                .as_ref()
                .is_some_and(|target| self.news_login_target(target))
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if redirect_target
            .as_ref()
            .is_some_and(|target| !same_origin(&self.config.webvpn_base_url, target))
        {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if is_authentication_status(response.status) {
            return Err(InfoSessionError::LoginRequired);
        }
        if !response.status.is_success() {
            return Err(InfoSessionError::NewsHttpStatus {
                status: response.status,
            });
        }
        if !safe_news_mapping_path(response.final_url.path(), mapping_prefix)
            || expected_path.is_some_and(|path| response.final_url.path() != path)
        {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        if redirect_target
            .as_ref()
            .is_some_and(|target| !safe_news_mapping_path(target.path(), mapping_prefix))
        {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        if let Ok(body) = std::str::from_utf8(&response.body) {
            if is_login_page(&response.final_url, response.content_type.as_deref(), body) {
                return Err(InfoSessionError::LoginRequired);
            }
        }
        Ok(())
    }

    async fn execute_news(
        &self,
        coordinator: &SessionCoordinator,
        plan: NewsRequestPlan,
        feed: NewsFeedKind,
    ) -> Result<NewsPage, InfoSessionError> {
        let csrf = self.news_csrf(coordinator).await?;
        let endpoint = self.config.target_url(plan.path())?;
        let expected_path = endpoint.path().to_owned();
        let mut query = plan.query_parameters().to_vec();
        let mut form = plan.form_parameters().to_vec();
        match plan.csrf_requirement().placement {
            crate::info_news::NewsParameterPlacement::Query => {
                query.push((
                    plan.csrf_requirement().field.clone(),
                    csrf.as_str().to_owned(),
                ));
            }
            crate::info_news::NewsParameterPlacement::Form => {
                form.push((
                    plan.csrf_requirement().field.clone(),
                    csrf.as_str().to_owned(),
                ));
            }
        }
        let method = match plan.method() {
            crate::info_news::NewsHttpMethod::Get => Method::GET,
            crate::info_news::NewsHttpMethod::Post => Method::POST,
        };
        let builder = self.transport.client().request(method.clone(), endpoint);
        let builder = if method == Method::GET {
            builder.query(&query)
        } else {
            builder.query(&query).form(&form)
        };
        let request = builder.build().map_err(|error| {
            InfoSessionError::InvalidConfig(format!("INFO news request: {error}"))
        })?;
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        let redirect_target = redirect_location
            .as_deref()
            .map(|location| resolve_location(&final_url, location))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        if redirect_target
            .as_ref()
            .is_some_and(|target| !same_origin(&self.config.webvpn_base_url, target))
        {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if self.config.is_identity_login_target(&final_url)
            || redirect_target
                .as_ref()
                .is_some_and(|target| self.config.is_identity_login_target(target))
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if is_authentication_status(status) {
            return Err(InfoSessionError::LoginRequired);
        }
        if redirect_target
            .as_ref()
            .is_some_and(|target| target.path() != expected_path)
        {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        if !status.is_success() {
            return Err(InfoSessionError::NewsHttpStatus { status });
        }
        if is_login_page(&final_url, content_type.as_deref(), &body) {
            return Err(InfoSessionError::LoginRequired);
        }
        if final_url.path() != expected_path || !query_matches(&query, &final_url) {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        if !path_has_prefix(final_url.path(), &self.config.target_prefix) {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        parse_news_page(&body, feed)
            .map(|outcome| outcome.into_page())
            .map_err(|error| match error {
                NewsParseError::HtmlLoginPage | NewsParseError::LoginRequired => {
                    InfoSessionError::LoginRequired
                }
                error => InfoSessionError::News(error),
            })
    }

    async fn execute_news_detail(
        &self,
        coordinator: &SessionCoordinator,
        plan: NewsRequestPlan,
    ) -> Result<NewsDetail, InfoSessionError> {
        let csrf = self.news_csrf(coordinator).await?;
        let endpoint = self.config.target_url(plan.path())?;
        let expected_path = endpoint.path().to_owned();
        let mut query = plan.query_parameters().to_vec();
        let mut form = plan.form_parameters().to_vec();
        match plan.csrf_requirement().placement {
            crate::info_news::NewsParameterPlacement::Query => query.push((
                plan.csrf_requirement().field.clone(),
                csrf.as_str().to_owned(),
            )),
            crate::info_news::NewsParameterPlacement::Form => form.push((
                plan.csrf_requirement().field.clone(),
                csrf.as_str().to_owned(),
            )),
        }
        let method = match plan.method() {
            crate::info_news::NewsHttpMethod::Get => Method::GET,
            crate::info_news::NewsHttpMethod::Post => Method::POST,
        };
        let builder = self.transport.client().request(method.clone(), endpoint);
        let builder = if method == Method::GET {
            builder.query(&query)
        } else {
            builder.query(&query).form(&form)
        };
        let request = builder.build().map_err(|error| {
            InfoSessionError::InvalidConfig(format!("INFO news detail request: {error}"))
        })?;
        let response = self
            .transport
            .execute(request)
            .await
            .map_err(TransportError::Request)?;
        let status = response.status();
        let final_url = response.url().clone();
        let redirect_location = response
            .headers()
            .get(LOCATION)
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(TransportError::Decode)?;
        let redirect_target = redirect_location
            .as_deref()
            .map(|location| resolve_location(&final_url, location))
            .transpose()
            .map_err(|_| InfoSessionError::NewsUnexpectedOrigin)?;
        if redirect_target
            .as_ref()
            .is_some_and(|target| !same_origin(&self.config.webvpn_base_url, target))
        {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::NewsUnexpectedOrigin);
        }
        if self.config.is_identity_login_target(&final_url)
            || redirect_target
                .as_ref()
                .is_some_and(|target| self.config.is_identity_login_target(target))
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if is_authentication_status(status) {
            return Err(InfoSessionError::LoginRequired);
        }
        if redirect_target
            .as_ref()
            .is_some_and(|target| target.path() != expected_path)
        {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        if !status.is_success() {
            return Err(InfoSessionError::NewsHttpStatus { status });
        }
        if is_login_page(&final_url, content_type.as_deref(), &body) {
            return Err(InfoSessionError::LoginRequired);
        }
        if final_url.path() != expected_path || !query_matches(&query, &final_url) {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        if !path_has_prefix(final_url.path(), &self.config.target_prefix) {
            return Err(InfoSessionError::NewsUnexpectedPath);
        }
        parse_news_detail(&body).map_err(|error| match error {
            NewsParseError::HtmlLoginPage | NewsParseError::LoginRequired => {
                InfoSessionError::LoginRequired
            }
            error => InfoSessionError::News(error),
        })
    }

    fn ensure_info_snapshot(
        &self,
        coordinator: &SessionCoordinator,
    ) -> Result<(), InfoSessionError> {
        let info = coordinator.registry().snapshot_for(ServiceId::Info);
        let identity = coordinator.registry().snapshot_for(ServiceId::Identity);
        if info.state != ServiceSessionState::Authenticated
            || identity.state != ServiceSessionState::Authenticated
        {
            return Err(InfoSessionError::IdentityNotAuthenticated);
        }
        let owner = identity
            .user
            .as_ref()
            .ok_or(InfoSessionError::IdentityUserMissing)?;
        if info.user.as_ref().map(|user| &user.username) != Some(&owner.username) {
            return Err(InfoSessionError::IdentityUserMismatch);
        }
        if coordinator.bound_csrf(ServiceId::Info).is_none() {
            return Err(InfoSessionError::SessionProofMissing);
        }
        Ok(())
    }

    async fn news_csrf(
        &self,
        coordinator: &SessionCoordinator,
    ) -> Result<CsrfToken, InfoSessionError> {
        self.ensure_info_snapshot(coordinator)?;

        // The reference client performs the WebVPN cookie exchange before
        // each INFO operation.  Repeating it here keeps the request's `_csrf`
        // value aligned with the current XSRF-TOKEN in the same Cookie jar,
        // including after another application handoff has refreshed it.
        self.bootstrap_cookie().await
    }

    /// Dispatches a read-only POST form request against an INFO portal endpoint,
    /// automatically attaching the current `_csrf` query token and routing
    /// through the shared [`CampusHttpTransport`].
    pub async fn post_portal_form(
        &self,
        coordinator: &SessionCoordinator,
        path: &str,
        form: &[(&str, &str)],
        query: &[(&str, &str)],
    ) -> Result<String, InfoSessionError> {
        let csrf = self.news_csrf(coordinator).await?;
        let endpoint = self.config.target_url(path)?;
        let mut all_query: Vec<(&str, &str)> = Vec::with_capacity(query.len() + 1);
        all_query.extend_from_slice(query);
        all_query.push(("_csrf", csrf.as_str()));
        let request = self
            .transport
            .client()
            .post(endpoint)
            .query(&all_query)
            .form(form)
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("INFO portal form request: {error}"))
            })?;
        let response = self
            .transport
            .execute_once(self.transport.client(), request)
            .await
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "INFO portal form request failed".to_owned(),
                })
            })?;
        self.read_portal_response(response, 8 * 1024 * 1024).await
    }

    /// Dispatches a read-only POST JSON request against an INFO portal endpoint,
    /// automatically attaching `_csrf` in the query string and setting
    /// `Content-Type: application/json`.
    pub async fn post_portal_json(
        &self,
        coordinator: &SessionCoordinator,
        path: &str,
        json_body: &str,
    ) -> Result<String, InfoSessionError> {
        let csrf = self.news_csrf(coordinator).await?;
        let endpoint = self.config.target_url(path)?;
        let request = self
            .transport
            .client()
            .post(endpoint)
            .query(&[("_csrf", csrf.as_str())])
            .header(CONTENT_TYPE, "application/json")
            .body(json_body.to_owned())
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("INFO portal JSON request: {error}"))
            })?;
        let response = self
            .transport
            .execute_once(self.transport.client(), request)
            .await
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "INFO portal JSON request failed".to_owned(),
                })
            })?;
        self.read_portal_response(response, 8 * 1024 * 1024).await
    }

    /// Dispatches a read-only GET request against an INFO portal HTML or JSON
    /// endpoint via [`CampusHttpTransport`].
    pub async fn get_portal_page(
        &self,
        coordinator: &SessionCoordinator,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<String, InfoSessionError> {
        let csrf_opt = if path.starts_with("/b/") {
            Some(self.news_csrf(coordinator).await?)
        } else {
            self.ensure_info_snapshot(coordinator)?;
            None
        };
        let endpoint = self.config.target_url(path)?;
        let mut all_query: Vec<(&str, &str)> = Vec::with_capacity(query.len() + 1);
        all_query.extend_from_slice(query);
        if let Some(ref csrf) = csrf_opt {
            all_query.push(("_csrf", csrf.as_str()));
        }
        let request = self
            .transport
            .client()
            .get(endpoint)
            .query(&all_query)
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("INFO portal GET request: {error}"))
            })?;
        let response = self
            .transport
            .execute_once(self.transport.client(), request)
            .await
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "INFO portal GET request failed".to_owned(),
                })
            })?;
        self.read_portal_response(response, 8 * 1024 * 1024).await
    }

    /// Dispatches a single-shot state-changing POST request against an INFO
    /// portal endpoint using [`CampusHttpTransport::execute_once_exclusive`]
    /// with no retries.
    pub async fn post_portal_write(
        &self,
        coordinator: &SessionCoordinator,
        path: &str,
        form: &[(&str, &str)],
        query: &[(&str, &str)],
    ) -> Result<String, InfoSessionError> {
        let csrf = self.news_csrf(coordinator).await?;
        let endpoint = self.config.target_url(path)?;
        let mut all_query: Vec<(&str, &str)> = Vec::with_capacity(query.len() + 1);
        all_query.extend_from_slice(query);
        all_query.push(("_csrf", csrf.as_str()));
        let request = self
            .transport
            .client()
            .post(endpoint)
            .query(&all_query)
            .form(form)
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("INFO portal write request: {error}"))
            })?;
        let response = self
            .transport
            .execute_once_exclusive(self.transport.client(), request)
            .await
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "INFO portal write request failed".to_owned(),
                })
            })?;
        self.read_portal_response(response, 256 * 1024).await
    }

    /// Fetches and parses the authenticated user's INFO portal profile from
    /// `/b/info/gxfw_fg/common/grjbxx`.
    pub async fn fetch_user_profile(
        &self,
        coordinator: &SessionCoordinator,
    ) -> Result<InfoUserProfile, InfoSessionError> {
        let csrf = self.news_csrf(coordinator).await?;
        let body = self
            .get_portal_page(coordinator, PORTAL_ACCOUNT_PATH, &[("_csrf", csrf.as_str())])
            .await?;
        parse_portal_user_profile(&body)
    }

    /// Fetches the authenticated user's campus card portrait image via INFO's
    /// `/f/info/gxfw_fg/common/cardRoaming/icCardPicture` roaming endpoint.
    pub async fn fetch_ic_card_picture(
        &self,
        coordinator: &SessionCoordinator,
    ) -> Result<crate::info_profile_enrichment::IcCardAvatar, InfoSessionError> {
        let downloaded = self
            .get_portal_bytes(
                coordinator,
                crate::info_profile_enrichment::IC_CARD_PICTURE_PATH,
                &[],
                crate::info_profile_enrichment::MAX_IC_CARD_AVATAR_BYTES,
            )
            .await?;
        crate::info_profile_enrichment::IcCardAvatar::from_bytes(
            downloaded.bytes,
            downloaded.content_type.as_deref(),
        )
    }

    /// Fetches account settings (`证件号`, `姓名`, `用户名`, `单位`, `手机号`) from
    /// `id.tsinghua.edu.cn/f/account/settings`, establishing an `AUTHWEB` roaming
    /// session via INFO first when the Identity portal session is not yet active.
    pub async fn fetch_authweb_account_settings(
        &self,
        coordinator: &SessionCoordinator,
    ) -> Result<crate::info_profile_enrichment::AuthWebAccountProfile, InfoSessionError> {
        self.ensure_info_snapshot(coordinator)?;
        let settings_url = self
            .config
            .identity_origin
            .join(crate::info_profile_enrichment::AUTHWEB_ACCOUNT_SETTINGS_PATH)
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("AUTHWEB settings URL: {error}"))
            })?;

        if let Ok(profile) = self.get_authweb_settings_page(&settings_url).await {
            return Ok(profile);
        }

        // Establish an id.tsinghua.edu.cn session via INFO's AUTHWEB roaming
        // endpoint (same flow as headeractive.js `#spwd`), then re-fetch settings.
        let identity_origin_str = self.config.identity_origin.as_str().trim_end_matches('/');
        let target_new_url = format!("{identity_origin_str}/thauth-roaming-entry");
        let roaming_endpoint = self
            .config
            .target_url(crate::info_profile_enrichment::AUTHWEB_ROAMING_PATH)?;
        let roaming_req = self
            .transport
            .client()
            .get(roaming_endpoint)
            .query(&[
                ("appid", "AUTHWEB"),
                ("targetNewUrl", target_new_url.as_str()),
                ("target", crate::info_profile_enrichment::AUTHWEB_ACCOUNT_SETTINGS_PATH),
                ("ticket", ""),
            ])
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("AUTHWEB roaming request: {error}"))
            })?;
        let roaming_resp = self
            .transport
            .execute_once(self.transport.client(), roaming_req)
            .await
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "INFO AUTHWEB roaming request failed".to_owned(),
                })
            })?;
        let roaming_final = roaming_resp.url().clone();
        let roaming_status = roaming_resp.status();
        let roaming_body = crate::telemetry::timing::read_bounded_bytes(roaming_resp, 512 * 1024)
            .await
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        if roaming_status.is_success()
            && same_origin(&self.config.identity_origin, &roaming_final)
            && roaming_final
                .path()
                .contains(crate::info_profile_enrichment::AUTHWEB_ACCOUNT_SETTINGS_PATH)
            && let Ok(profile) =
                crate::info_profile_enrichment::parse_authweb_account_settings_html(&roaming_body)
        {
            return Ok(profile);
        }

        self.get_authweb_settings_page(&settings_url).await
    }

    async fn get_authweb_settings_page(
        &self,
        settings_url: &Url,
    ) -> Result<crate::info_profile_enrichment::AuthWebAccountProfile, InfoSessionError> {
        let request = self
            .transport
            .client()
            .get(settings_url.clone())
            .build()
            .map_err(|error| {
                InfoSessionError::InvalidConfig(format!("AUTHWEB settings GET: {error}"))
            })?;
        let response = self
            .transport
            .execute_once(self.transport.client(), request)
            .await
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "AUTHWEB settings GET failed".to_owned(),
                })
            })?;
        let status = response.status();
        let final_url = response.url().clone();
        if !same_origin(&self.config.identity_origin, &final_url) {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if is_authentication_status(status) {
            return Err(InfoSessionError::LoginRequired);
        }
        if !status.is_success() {
            return Err(InfoSessionError::NewsHttpStatus { status });
        }
        let body = crate::telemetry::timing::read_bounded_bytes(response, 512 * 1024)
            .await
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "AUTHWEB settings body could not be read".to_owned(),
                })
            })?;
        crate::info_profile_enrichment::parse_authweb_account_settings_html(&body)
    }

    /// Resolves a portal app `yyfwid` or `roamingToApp?yyfwid=...` link into a
    /// fresh WebVPN-mapped target URL via `onlineAppRedirect` without consuming
    /// the one-time ticket, suitable for handing off to an embedded WebView.
    pub async fn resolve_app_redirect_url(
        &self,
        yyfw_id_or_roaming_url: &str,
    ) -> Result<String, InfoSessionError> {
        let yyfw_id = extract_app_redirect_yyfw_id(yyfw_id_or_roaming_url)?;
        let opaque = self.resolve_roaming_url(&yyfw_id).await?;
        let roaming_url = crate::webview_session::validate_tsinghua_roaming_url(opaque.as_str())
            .map_err(|err| {
                InfoSessionError::InvalidConfig(format!("invalid roaming target URL: {err}"))
            })?;
        let normalized = crate::webview_session::normalize_campus_webview_url(&roaming_url);
        let mut webvpn_origin = self.config.webvpn_base_url.clone();
        webvpn_origin.set_path("/");
        webvpn_origin.set_query(None);
        webvpn_origin.set_fragment(None);
        let mapped =
            crate::webview_session::map_tsinghua_url_to_webvpn(&normalized, &webvpn_origin)
                .map_err(|err| {
                    InfoSessionError::InvalidConfig(format!(
                        "failed to map roaming URL to WebVPN: {err}"
                    ))
                })?;
        Ok(mapped.to_string())
    }

    /// Dispatches a read-only GET request against an INFO portal binary
    /// download endpoint (e.g. `/f/wj/openNewWindow?fileId={wjid}`) and returns
    /// the raw bytes alongside parsed filename and content-type metadata.
    pub async fn get_portal_bytes(
        &self,
        coordinator: &SessionCoordinator,
        path: &str,
        query: &[(&str, &str)],
        max_bytes: usize,
    ) -> Result<crate::info_extras_read::InfoDownloadedFile, InfoSessionError> {
        self.ensure_info_snapshot(coordinator)?;
        let mut current_url = self.config.target_url(path)?;
        let csrf_token = if path.starts_with("/b/") && !query.iter().any(|(k, _)| *k == "_csrf") {
            Some(self.news_csrf(coordinator).await?)
        } else {
            None
        };
        let mut response = None;
        for hop in 0..5 {
            let mut req_builder = self.transport.client().get(current_url.clone());
            if hop == 0 {
                if !query.is_empty() {
                    req_builder = req_builder.query(query);
                }
                if let Some(ref csrf) = csrf_token {
                    req_builder = req_builder.query(&[("_csrf", csrf.as_str())]);
                }
            }
            let request = req_builder.build().map_err(|error| {
                InfoSessionError::InvalidConfig(format!("INFO portal binary GET request: {error}"))
            })?;
            let resp = self
                .transport
                .execute_once(self.transport.client(), request)
                .await
                .map_err(|_| {
                    InfoSessionError::Transport(TransportError::DecodeBody {
                        message: "INFO portal binary GET request failed".to_owned(),
                    })
                })?;
            let st = resp.status();
            if st.is_redirection() {
                if let Some(loc) = resp.headers().get(LOCATION).and_then(|v| v.to_str().ok()) {
                    let lower = loc.to_ascii_lowercase();
                    if lower.contains("id.tsinghua.edu.cn") || lower.contains("/login") || lower.contains("auth/login") {
                        response = Some(resp);
                        break;
                    }
                    if let Ok(next_url) = resp.url().join(loc) {
                        let allowed_host = next_url
                            .host_str()
                            .is_some_and(|h| h == "tsinghua.edu.cn" || h.ends_with(".tsinghua.edu.cn"));
                        if allowed_host {
                            current_url = next_url;
                            continue;
                        }
                    }
                }
            }
            response = Some(resp);
            break;
        }
        let response = response.ok_or_else(|| {
            InfoSessionError::Transport(TransportError::DecodeBody {
                message: "INFO portal binary GET exceeded redirect limit".to_owned(),
            })
        })?;

        let status = response.status();
        let final_url = response.url().clone();
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let filename = response
            .headers()
            .get(CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok())
            .and_then(crate::info_extras_read::parse_content_disposition_filename);

        if status == StatusCode::UNAUTHORIZED || self.config.is_identity_login_target(&final_url) {
            return Err(InfoSessionError::LoginRequired);
        }
        if let Some(loc) = location.as_deref()
            && let Ok(resolved) = final_url.join(loc)
            && (self.config.is_identity_login_target(&resolved)
                || (same_origin(&self.config.webvpn_base_url, &resolved)
                    && matches!(resolved.path(), "/" | "/login" | "/f/login")))
        {
            return Err(InfoSessionError::LoginRequired);
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if !status.is_success() {
            return Err(InfoSessionError::NewsHttpStatus { status });
        }

        let bytes = crate::telemetry::timing::read_bounded_bytes(response, max_bytes)
            .await
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "INFO portal binary response could not be read".to_owned(),
                })
            })?;

        // Reject HTML login pages returned with HTTP 200.
        if content_type
            .as_deref()
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"))
        {
            let body_preview = String::from_utf8_lossy(&bytes);
            if is_login_page(&final_url, content_type.as_deref(), &body_preview) {
                return Err(InfoSessionError::LoginRequired);
            }
        }

        Ok(crate::info_extras_read::InfoDownloadedFile {
            filename,
            content_type,
            bytes,
        })
    }

    async fn read_portal_response(
        &self,
        response: reqwest::Response,
        max_bytes: usize,
    ) -> Result<String, InfoSessionError> {
        let status = response.status();
        let final_url = response.url().clone();
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);

        if is_authentication_status(status) || self.config.is_identity_login_target(&final_url) {
            return Err(InfoSessionError::LoginRequired);
        }
        if let Some(loc) = location.as_deref() {
            if let Ok(resolved) = final_url.join(loc) {
                if self.config.is_identity_login_target(&resolved)
                    || (same_origin(&self.config.webvpn_base_url, &resolved)
                        && matches!(resolved.path(), "/" | "/login" | "/f/login"))
                {
                    return Err(InfoSessionError::LoginRequired);
                }
            }
        }
        if !same_origin(&self.config.webvpn_base_url, &final_url) {
            return Err(InfoSessionError::UnexpectedOrigin);
        }
        if !status.is_success() {
            return Err(InfoSessionError::NewsHttpStatus { status });
        }
        let bytes = crate::telemetry::timing::read_bounded_bytes(response, max_bytes)
            .await
            .map_err(|_| {
                InfoSessionError::Transport(TransportError::DecodeBody {
                    message: "INFO portal response could not be read".to_owned(),
                })
            })?;
        let body = String::from_utf8_lossy(&bytes).into_owned();
        if is_login_page(&final_url, content_type.as_deref(), &body) {
            return Err(InfoSessionError::LoginRequired);
        }
        Ok(body)
    }
}

fn validate_origin(url: &Url) -> Result<(), InfoSessionError> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(InfoSessionError::InvalidConfig(
            "WebVPN base URL must be an origin without userinfo, query, or fragment".to_owned(),
        ));
    }
    Ok(())
}

fn is_authentication_status(status: StatusCode) -> bool {
    matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
}

fn map_info_handoff_error(error: InfoClientError) -> InfoSessionError {
    match error {
        InfoClientError::HtmlPage {
            classification: InfoHtmlClassification::LoginRequired,
            ..
        }
        | InfoClientError::Profile(InfoError::LoginRequired)
        | InfoClientError::HttpStatus {
            status: StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN,
            ..
        } => InfoSessionError::LoginRequired,
        error => InfoSessionError::Client(error),
    }
}

fn normalize_target_prefix(prefix: &str) -> Result<String, InfoSessionError> {
    if prefix.trim().is_empty()
        || !prefix.starts_with('/')
        || prefix.starts_with("//")
        || prefix.contains(['?', '#'])
        || prefix.contains("..")
        || invalid_percent_encoding(prefix)
        || path_contains_encoded_escape(prefix)
        || prefix.chars().any(char::is_control)
    {
        return Err(InfoSessionError::InvalidConfig(
            "INFO target prefix must be a safe relative path".to_owned(),
        ));
    }
    let normalized = prefix.trim_end_matches('/');
    if normalized.is_empty() {
        return Err(InfoSessionError::InvalidConfig(
            "INFO target prefix must not be the WebVPN root".to_owned(),
        ));
    }
    Ok(normalized.to_owned())
}

fn append_target_path(prefix: &str, path: &str) -> Result<String, InfoSessionError> {
    validate_relative_path("target_path", path)?;
    Ok(format!("{}{}", prefix.trim_end_matches('/'), path))
}

fn validate_relative_path(field: &str, path: &str) -> Result<(), InfoSessionError> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['?', '#'])
        || path.contains("..")
        || path.contains("://")
        || invalid_percent_encoding(path)
        || path_contains_encoded_escape(path)
        || path.chars().any(char::is_control)
    {
        return Err(InfoSessionError::InvalidConfig(format!(
            "{field} must be a safe relative path"
        )));
    }
    Ok(())
}

fn validate_wire_value(field: &str, value: &str, required: bool) -> Result<(), InfoSessionError> {
    if (required && value.trim().is_empty()) || value.chars().any(char::is_control) {
        return Err(InfoSessionError::InvalidConfig(format!(
            "{field} must be a valid wire value"
        )));
    }
    Ok(())
}

fn same_origin(base: &Url, candidate: &Url) -> bool {
    base.scheme() == candidate.scheme()
        && base.host_str() == candidate.host_str()
        && base.port_or_known_default() == candidate.port_or_known_default()
        && candidate.username().is_empty()
        && candidate.password().is_none()
}

fn redirect_leaves_origin(base: &Url, response_url: &Url, location: &str) -> bool {
    let Ok(candidate) = resolve_location(response_url, location) else {
        return true;
    };
    !same_origin(base, &candidate)
}

fn resolve_location(response_url: &Url, location: &str) -> Result<Url, InfoSessionError> {
    if invalid_percent_encoding(location) {
        return Err(InfoSessionError::UnexpectedOrigin);
    }
    Url::parse(location)
        .or_else(|_| response_url.join(location))
        .map_err(|_| InfoSessionError::UnexpectedOrigin)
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

/// The reference preserves an application URL's protocol and explicit port
/// in the WebVPN path (`http-80`, for example). Keep that syntax while still
/// binding a navigation target to the selector's exact mapping token.
fn accept_pre_mapped_roaming_target(
    base: &Url,
    target: &crate::info::OpaqueUrl,
    url: &Url,
    mapping: &str,
) -> Result<crate::info::OpaqueUrl, InfoSessionError> {
    if !same_origin(base, url)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
        || invalid_percent_encoding(url.path())
        || invalid_percent_encoding(url.query().unwrap_or_default())
    {
        return Err(InfoSessionError::UnexpectedOrigin);
    }
    let mut segments = url.path().split('/').filter(|segment| !segment.is_empty());
    let protocol = segments
        .next()
        .ok_or(InfoSessionError::HandoffUnexpectedPath)?;
    let token = segments
        .next()
        .ok_or(InfoSessionError::HandoffUnexpectedPath)?;
    if !valid_reference_protocol_segment(protocol) || token != mapping {
        return Err(InfoSessionError::HandoffUnexpectedPath);
    }
    let prefix = format!("/{protocol}/{mapping}/");
    if !url.path().starts_with(&prefix)
        || !crate::webvpn_url::redirect_path_stays_in_mapping(url, protocol, mapping)
    {
        return Err(InfoSessionError::HandoffUnexpectedPath);
    }
    Ok(target.clone())
}

fn valid_reference_protocol_segment(value: &str) -> bool {
    if matches!(value, "http" | "https") {
        return true;
    }
    let Some((scheme, raw_port)) = value.split_once('-') else {
        return false;
    };
    matches!(scheme, "http" | "https") && raw_port.parse::<u16>().is_ok_and(|port| port != 0)
}

fn reference_protocol_segment(raw_target: &str, url: &Url) -> Result<String, InfoSessionError> {
    // `url::Url` normalizes a default port away, while THUInfo's parseUrl
    // records an explicitly written port in the WebVPN path. The raw opaque
    // response is retained specifically so the distinction can be preserved.
    let raw_port = raw_target
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .and_then(|authority| authority.rsplit_once(':'))
        .and_then(|(_, port)| port.parse::<u16>().ok());
    let port = raw_port.or_else(|| url.port());
    if port == Some(0) {
        return Err(InfoSessionError::UnexpectedOrigin);
    }
    Ok(match port {
        Some(port) => format!("{}-{port}", url.scheme()),
        None => url.scheme().to_owned(),
    })
}

fn mapped_path_prefix(path: &str) -> Option<String> {
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let first = segments.next()?;
    let required_segments = if valid_reference_protocol_segment(first) {
        // WebVPN uses both HTTPS and HTTP target mappings. In either form the
        // opaque deployment token is the second path segment; treating
        // `/http` as the whole mapping would allow a handoff to escape into a
        // different HTTP mapping on the same WebVPN origin.
        2
    } else {
        1
    };
    let mut prefix = vec![first];
    while prefix.len() < required_segments {
        prefix.push(segments.next()?);
    }
    (prefix.len() == required_segments).then(|| format!("/{}", prefix.join("/")))
}

fn validate_additional_roaming_url(
    base: &Url,
    candidate: &Url,
    mapping_prefix: &str,
) -> Result<(), InfoSessionError> {
    if !same_origin(base, candidate) {
        return Err(InfoSessionError::UnexpectedOrigin);
    }
    if candidate.fragment().is_some()
        || candidate.path().is_empty()
        || candidate.path() == "/"
        || candidate.path().chars().any(char::is_control)
        || candidate.path().contains(['\\', '?', '#'])
        || candidate.path().contains("..")
        || invalid_percent_encoding(candidate.path())
        || path_contains_encoded_escape(candidate.path())
        || !same_additional_roaming_mapping(candidate, mapping_prefix)
    {
        return Err(InfoSessionError::HandoffUnexpectedPath);
    }

    let lower_path = candidate.path().to_ascii_lowercase();
    if lower_path == "/wengine-vpn" || lower_path.starts_with("/wengine-vpn/") {
        return Err(InfoSessionError::HandoffUnexpectedPath);
    }
    if is_identity_login_path(&lower_path) {
        return Err(InfoSessionError::LoginRequired);
    }
    Ok(())
}

fn same_additional_roaming_mapping(candidate: &Url, expected_prefix: &str) -> bool {
    let path = candidate.path();
    let expected = expected_prefix
        .strip_prefix('/')
        .unwrap_or(expected_prefix)
        .split('/')
        .collect::<Vec<_>>();
    if expected.len() == 2 && valid_reference_protocol_segment(expected[0]) {
        let mut actual = path.split('/').filter(|segment| !segment.is_empty());
        let Some(protocol) = actual.next() else {
            return false;
        };
        let Some(mapping) = actual.next() else {
            return false;
        };
        let prefix = format!("/{protocol}/{mapping}/");
        // Mirror the transport's single assessment-only protocol transition;
        // other additional-roaming services must preserve their scheme.
        let assessment_https_to_http = expected[1]
            == crate::assessment_read::ASSESSMENT_MAPPING_TOKEN
            && matches!(expected[0], "https" | "https-443")
            && matches!(protocol, "http" | "http-80");
        return mapping == expected[1]
            && (equivalent_default_port_protocol(expected[0], protocol)
                || assessment_https_to_http)
            && path.starts_with(&prefix)
            && crate::webvpn_url::redirect_path_stays_in_mapping(candidate, protocol, mapping);
    }
    path != expected_prefix && path_has_prefix(path, expected_prefix)
}

fn equivalent_default_port_protocol(left: &str, right: &str) -> bool {
    left == right
        || matches!((left, right), ("http", "http-80") | ("http-80", "http"))
        || matches!(
            (left, right),
            ("https", "https-443") | ("https-443", "https")
        )
}

fn is_identity_login_path(path: &str) -> bool {
    path == "/login"
        || path.ends_with("/login")
        || path.contains("/do/off/ui/auth/login")
        || path.contains("/auth/login")
        || path.contains("/sso/login")
}

fn is_identity_login_target(url: &Url) -> bool {
    is_identity_login_path(&url.path().to_ascii_lowercase())
}

fn portal_resource_redirect_route_class(config: &InfoWebVpnConfig, url: &Url) -> &'static str {
    if same_origin(&config.webvpn_base_url, url) {
        let path = url.path();
        if path == "/" {
            "webvpn_home"
        } else if matches!(path, "/login" | "/f/login") {
            "webvpn_login"
        } else if crate::portal_resume::mapped_identity_login_path(url) {
            "webvpn_identity_route"
        } else if path == config.target_prefix.trim_end_matches('/') {
            "webvpn_info_root"
        } else if path.starts_with(&config.target_prefix) {
            "webvpn_info_resource"
        } else if path.starts_with("/https/") {
            "webvpn_other_mapping"
        } else if path.starts_with("/http/") || path.starts_with("/http-") {
            "webvpn_other_protocol"
        } else {
            "webvpn_other_route"
        }
    } else if same_origin(&config.identity_origin, url) {
        let path = url.path();
        if path.starts_with("/do/off/ui/auth/login/form/") {
            "identity_form"
        } else if path == "/do/off/ui/auth/login/redirect2Jsp" {
            "identity_callback"
        } else {
            "identity_other_route"
        }
    } else if url.host_str() == Some("info.tsinghua.edu.cn") {
        "info_direct"
    } else {
        "foreign_origin"
    }
}

pub(crate) fn is_numeric_student_id(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
fn validate_portal_account(body: &str, expected: &str) -> Result<(), InfoSessionError> {
    validate_portal_account_with_binding(body, expected, None)
}

fn validate_portal_account_with_binding(
    body: &str,
    expected: &str,
    bound_student_id: Option<&str>,
) -> Result<(), InfoSessionError> {
    let expected = expected.trim();
    if body.len() > 1024 * 1024 || expected.is_empty() {
        return Err(InfoSessionError::PortalAccountResponse);
    }
    let value: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}'))
        .map_err(|_| InfoSessionError::PortalAccountResponse)?;
    let envelope = value
        .as_object()
        .ok_or(InfoSessionError::PortalAccountResponse)?;
    // The account probe returns JSON session notices as well as login HTML.
    // These are explicit authentication failures, not a malformed account.
    // Reuse INFO's closed classifier; arbitrary business errors and missing
    // fields must not authorize a credential fallback.
    if ["message", "msg", "error"]
        .iter()
        .filter_map(|field| envelope.get(*field).and_then(serde_json::Value::as_str))
        .any(crate::info::is_login_failure_message)
    {
        return Err(InfoSessionError::LoginRequired);
    }
    if envelope
        .get("success")
        .is_some_and(|v| v != &serde_json::Value::Bool(true))
        || envelope
            .get("result")
            .is_some_and(|v| v.as_str() != Some("success"))
    {
        let reason = if envelope
            .get("object")
            .and_then(|v| v.get("ryh"))
            .and_then(serde_json::Value::as_str)
            == Some(expected)
        {
            "portal_account_negative_envelope_with_matching_user"
        } else {
            "portal_account_negative_envelope"
        };
        tracing::warn!(target: "thukit::auth", event = "portal_account_proof_failed", reason);
        return Err(InfoSessionError::PortalAccountResponse);
    }
    let obj = envelope
        .get("object")
        .and_then(serde_json::Value::as_object);
    let actual = obj
        .and_then(|v| v.get("ryh"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            tracing::warn!(target: "thukit::auth", event = "portal_account_proof_failed", reason = "portal_account_user_field_missing");
            InfoSessionError::PortalAccountResponse
        })?;
    if is_numeric_student_id(expected) {
        if actual != expected {
            return Err(InfoSessionError::PortalAccountMismatch);
        }
    } else if let Some(bound) = bound_student_id.map(str::trim).filter(|v| !v.is_empty()) {
        if actual != bound {
            return Err(InfoSessionError::PortalAccountMismatch);
        }
    } else if actual != expected {
        if !is_numeric_student_id(actual) {
            return Err(InfoSessionError::PortalAccountMismatch);
        }
        // When logged in via an English username alias (e.g. `zhang-xd26`),
        // `grjbxx.object.ryh` carries the numeric student/staff ID. If an
        // explicit username field is also present, verify it matches.
        if let Some(obj) = obj {
            let explicit_username = ["yhm", "username", "userName", "loginName"]
                .iter()
                .find_map(|key| {
                    obj.get(*key)
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                });
            if let Some(actual_user) = explicit_username {
                if !actual_user.eq_ignore_ascii_case(expected) {
                    return Err(InfoSessionError::PortalAccountMismatch);
                }
            }
        }
    }
    Ok(())
}

/// Parses the JSON payload from INFO's `/b/info/gxfw_fg/common/grjbxx`
/// endpoint into a structured [`InfoUserProfile`].
pub fn parse_portal_user_profile(body: &str) -> Result<InfoUserProfile, InfoSessionError> {
    if body.len() > 1024 * 1024 || body.trim().is_empty() {
        return Err(InfoSessionError::PortalAccountResponse);
    }
    let value: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}'))
        .map_err(|_| InfoSessionError::PortalAccountResponse)?;
    let envelope = value
        .as_object()
        .ok_or(InfoSessionError::PortalAccountResponse)?;
    if ["message", "msg", "error"]
        .iter()
        .filter_map(|field| envelope.get(*field).and_then(serde_json::Value::as_str))
        .any(crate::info::is_login_failure_message)
    {
        return Err(InfoSessionError::LoginRequired);
    }
    if envelope
        .get("success")
        .is_some_and(|v| v != &serde_json::Value::Bool(true))
        || envelope
            .get("result")
            .is_some_and(|v| v.as_str() != Some("success"))
    {
        return Err(InfoSessionError::PortalAccountResponse);
    }
    let obj = envelope
        .get("object")
        .and_then(serde_json::Value::as_object)
        .ok_or(InfoSessionError::PortalAccountResponse)?;

    let user_id = obj
        .get("ryh")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or(InfoSessionError::PortalAccountResponse)?
        .to_owned();

    let pick = |keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|key| {
            obj.get(*key).and_then(|val| match val {
                serde_json::Value::String(s) => {
                    let t = s.trim();
                    (!t.is_empty()).then(|| t.to_owned())
                }
                serde_json::Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
        })
    };

    let mut raw_fields = BTreeMap::new();
    for (k, v) in obj {
        if crate::info_profile_enrichment::is_sensitive_raw_profile_key(k) {
            continue;
        }
        let rendered = match v {
            serde_json::Value::String(s) => {
                let t = s.trim();
                if t.is_empty() {
                    continue;
                }
                t.to_owned()
            }
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            _ => continue,
        };
        raw_fields.insert(k.clone(), rendered);
    }

    let identity_type = pick(&["zwrylx", "rylxmc", "rylx", "sfbz", "sf", "yhlx", "yhlxmc"]);
    let phone = pick(&["sjh", "yddh", "yddh2", "lxdh", "lxdh2", "dh", "phone", "mobile"]);
    let masked_phone = phone
        .as_deref()
        .map(crate::info_profile_enrichment::mask_phone_number);
    let academic_stage = crate::info_profile_enrichment::infer_academic_stage_label(
        &user_id,
        identity_type.as_deref(),
    );

    Ok(InfoUserProfile {
        user_id,
        name: pick(&["xm", "name", "userName"]),
        unit_code: pick(&["dwh", "szdwh", "yxsh", "bmbh"]),
        unit_name: pick(&["dwmc", "dwjc", "szdw", "yxmc", "dw", "bmmc"]),
        identity_type,
        email: pick(&["dzyx", "dzxx", "dzxx2", "email", "yx"]),
        phone,
        username: None,
        avatar_base64: None,
        avatar_content_type: None,
        academic_stage,
        masked_phone,
        en_name: None,
        major: None,
        enrollment_ym: None,
        campus: None,
        raw_fields,
    })
}

/// Extracts and validates an INFO portal `yyfwid` from either a bare
/// application ID or a `roamingToApp?yyfwid=...` URL (relative or absolute).
pub fn extract_app_redirect_yyfw_id(input: &str) -> Result<String, InfoSessionError> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(InfoSessionError::InvalidConfig(
            "INFO yyfwid or roaming URL must be non-empty".to_owned(),
        ));
    }

    let candidate = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let parsed = Url::parse(trimmed).map_err(|_| {
            InfoSessionError::InvalidConfig("invalid roamingToApp URL".to_owned())
        })?;
        crate::webview_session::extract_info_roaming_yyfwid(&parsed).ok_or_else(|| {
            InfoSessionError::InvalidConfig(
                "roaming URL does not contain a valid `yyfwid` query parameter".to_owned(),
            )
        })?
    } else if trimmed.starts_with('/') || trimmed.contains("roamingToApp") {
        let joined = Url::parse("https://info.tsinghua.edu.cn/")
            .expect("static info origin")
            .join(trimmed)
            .map_err(|_| {
                InfoSessionError::InvalidConfig("invalid relative roamingToApp URL".to_owned())
            })?;
        crate::webview_session::extract_info_roaming_yyfwid(&joined).ok_or_else(|| {
            InfoSessionError::InvalidConfig(
                "relative roaming path does not contain a valid `yyfwid` query parameter"
                    .to_owned(),
            )
        })?
    } else {
        trimmed.to_owned()
    };

    if candidate.is_empty()
        || candidate.len() > 128
        || candidate.chars().any(char::is_control)
        || candidate.contains(['/', '\\', '?', '#', ':', '&', ' '])
    {
        return Err(InfoSessionError::InvalidConfig(
            "INFO yyfwid must be non-empty and contain no URL delimiters".to_owned(),
        ));
    }
    Ok(candidate)
}

fn extract_cookie_token<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    body.split([';', ',']).find_map(|segment| {
        let (key, value) = segment.trim().split_once('=')?;
        if key.trim() != name {
            return None;
        }
        let value = value.trim();
        (!value.is_empty()
            && !value.chars().any(|character| {
                character.is_control() || character.is_whitespace() || character == '"'
            }))
        .then_some(value)
    })
}

fn path_has_prefix(path: &str, prefix: &str) -> bool {
    let prefix = prefix.trim_end_matches('/');
    path == prefix || path.starts_with(&format!("{prefix}/"))
}

fn query_matches(expected: &[(String, String)], candidate: &Url) -> bool {
    let mut expected = expected.to_vec();
    let mut actual = candidate
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    expected.sort_unstable();
    actual.sort_unstable();
    expected == actual
}

fn looks_like_news_link(value: &str) -> bool {
    value.starts_with('/') || value.contains("://")
}

fn extract_news_xxid(body: &str) -> Option<String> {
    // The observed article page exposes `var xxid = "...";`. Search only
    // executable script blocks and skip JavaScript comments/strings before
    // looking for that exact statement. A phrase in ordinary article text,
    // an HTML comment, or a script string is not a service proof.
    let lowercase = body.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(relative_start) = lowercase[search_from..].find("<script") {
        let script_start = search_from + relative_start;
        let tag_end = script_start + "<script".len();
        if lowercase
            .as_bytes()
            .get(tag_end)
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        {
            search_from = tag_end;
            continue;
        }
        let content_start = lowercase[tag_end..].find('>')? + tag_end + 1;
        let content_end = lowercase[content_start..].find("</script>")? + content_start;
        if let Some(xxid) = extract_xxid_statement(&body[content_start..content_end]) {
            return Some(xxid);
        }
        search_from = content_end + "</script>".len();
    }
    None
}

fn extract_xxid_statement(script: &str) -> Option<String> {
    const MARKER: &[u8] = b"var xxid";
    let bytes = script.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            index += 2;
            while index < bytes.len() && !matches!(bytes[index], b'\r' | b'\n') {
                index += 1;
            }
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
            let Some(relative_end) = bytes[index + 2..]
                .windows(2)
                .position(|window| window == b"*/")
            else {
                return None;
            };
            index += 2 + relative_end + 2;
            continue;
        }
        if matches!(bytes[index], b'\'' | b'"') {
            index = skip_javascript_string(bytes, index)?;
            continue;
        }

        let previous_is_identifier =
            index > 0 && (bytes[index - 1].is_ascii_alphanumeric() || bytes[index - 1] == b'_');
        if !previous_is_identifier && bytes[index..].starts_with(MARKER) {
            let mut cursor = index + MARKER.len();
            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor += 1;
            }
            if bytes.get(cursor) != Some(&b'=') {
                index += 1;
                continue;
            }
            cursor += 1;
            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor += 1;
            }
            let quote = *bytes.get(cursor)?;
            if !matches!(quote, b'\'' | b'"') {
                index += 1;
                continue;
            }
            cursor += 1;
            let value_start = cursor;
            while let Some(byte) = bytes.get(cursor) {
                if *byte == b'\\' {
                    // IDs are emitted as a literal value by the page. Escape
                    // sequences are rejected instead of being partially
                    // interpreted by this small boundary parser.
                    return None;
                }
                if *byte == quote {
                    break;
                }
                cursor += 1;
            }
            let value_end = cursor;
            if bytes.get(cursor) != Some(&quote) {
                return None;
            }
            let value = script.get(value_start..value_end)?;
            if value.is_empty()
                || value.chars().any(|character| {
                    character.is_control()
                        || character.is_whitespace()
                        || matches!(character, '\'' | '"' | '\\')
                })
            {
                return None;
            }
            cursor += 1;
            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor += 1;
            }
            if bytes.get(cursor) == Some(&b';') {
                return Some(value.to_owned());
            }
        }
        index += 1;
    }
    None
}

fn skip_javascript_string(bytes: &[u8], start: usize) -> Option<usize> {
    let quote = *bytes.get(start)?;
    let mut index = start + 1;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if bytes[index] == quote {
            return Some(index + 1);
        }
        index += 1;
    }
    None
}

fn looks_like_html_document(content_type: Option<&str>, body: &str) -> bool {
    let body = body.strip_prefix('\u{feff}').unwrap_or(body).trim_start();
    if matches!(body.as_bytes().first(), Some(b'{' | b'[' | b'"')) {
        return false;
    }
    let content_type_is_html = content_type.is_some_and(|value| {
        let value = value.to_ascii_lowercase();
        value.starts_with("text/html") || value.starts_with("application/xhtml+xml")
    });
    content_type_is_html
        || body.starts_with("<!doctype html")
        || body.starts_with("<html")
        || body.starts_with("<head")
        || body.starts_with("<body")
        || body.contains("<html")
}

/// Classifies one INFO/WebVPN response as the identity login boundary.
///
/// Every signal is a property of the *document*, not of the surrounding URL or
/// of the HTTP headers:
///
/// * the request ended on an identity login route that the shared transport
///   deliberately refuses to follow; or
/// * the document itself is login evidence — a visible identity credential
///   pair, a visible form posting to a login route, a whole visible page that
///   is only a session notice, or the identity application's own title.
///
/// A bare `text/html` content type, a `<form>`/`<input>` in the markup, and a
/// login notice that appears only inside an inline script are deliberately
/// **not** evidence: the mapped campus applications inline their own templates
/// and help links, so each of those would classify an ordinary business page as
/// a login page and turn a successful read into a session failure.
///
/// `body` may be given already lowercased: every signal below is matched
/// case-insensitively, and the URL and header checks do not read the body.
fn is_login_page(url: &Url, content_type: Option<&str>, body: &str) -> bool {
    if is_identity_login_target(url) {
        return true;
    }
    if !looks_like_html_document(content_type, body) {
        return false;
    }
    crate::identity_client::document_login_evidence(body).requires_login()
}

/// Maps all detail-document parser failures through the INFO session boundary.
/// A response that is itself an identity login page must remain a session
/// failure, while malformed article data stays visible as a parser failure to
/// the caller. In particular, neither case is converted into an empty detail.
fn map_news_detail_error(error: NewsParseError) -> InfoSessionError {
    match error {
        NewsParseError::HtmlLoginPage | NewsParseError::LoginRequired => {
            InfoSessionError::LoginRequired
        }
        error => InfoSessionError::News(error),
    }
}

/// Returns whether a response should be consumed as a PDF document. The
/// content type is authoritative when it explicitly says PDF; the URL suffix
/// is a fallback for WebVPN file routes which omit or generalise the type.
fn is_pdf_response(url: &Url, content_type: Option<&str>) -> bool {
    let media_type = content_type
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        media_type.as_str(),
        "application/pdf" | "application/x-pdf" | "application/acrobat"
    ) || url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .is_some_and(|segment| segment.to_ascii_lowercase().ends_with(".pdf"))
}

/// Converts a non-PDF document response to text without lossy replacement.
/// The document parsers need to see the actual bytes so a binary error page
/// cannot be mistaken for a legacy article.
fn document_text(response: &NewsDocumentResponse) -> Result<&str, InfoSessionError> {
    std::str::from_utf8(&response.body).map_err(|_| {
        InfoSessionError::News(NewsParseError::DetailMalformedPayload {
            field: "document".to_owned(),
            reason: "document is not valid UTF-8".to_owned(),
        })
    })
}

fn contains_play_file_marker(body: &str) -> bool {
    body.to_ascii_lowercase().contains("_playfile")
}

/// Extracts a file id from a URL query without accepting a path or arbitrary
/// parameter as an id. `query_pairs` also performs the single URL-decoding
/// pass used by the browser clients.
fn extract_file_id_from_url(url: &Url) -> Option<String> {
    url.query_pairs()
        .find(|(name, _)| name.eq_ignore_ascii_case("fileId"))
        .and_then(|(_, value)| {
            let value = value.into_owned();
            validate_detail_component(&value, "file_id")
                .ok()
                .map(|_| value)
        })
}

/// Extracts the `fileId=` value from the small redirect script used by older
/// INFO news entries. This parser only accepts a scalar URL parameter and
/// stops at URL/script delimiters; it never executes JavaScript.
fn extract_play_file_id(body: &str) -> Option<String> {
    for marker in ["fileId=", "fileid="] {
        let mut search_from = 0;
        while let Some(relative) = body[search_from..].find(marker) {
            let start = search_from + relative + marker.len();
            let end = body[start..]
                .char_indices()
                .find(|(_, character)| {
                    matches!(
                        *character,
                        '&' | '#' | '?' | '"' | '\'' | '<' | '>' | '\r' | '\n' | '\t' | ' '
                    )
                })
                .map(|(index, _)| start + index)
                .unwrap_or(body.len());
            let value = body[start..end].trim();
            if validate_detail_component(value, "file_id").is_ok() {
                return Some(value.to_owned());
            }
            search_from = start.saturating_add(1);
            if search_from >= body.len() {
                break;
            }
        }
    }
    None
}

fn validate_detail_component(value: &str, field: &str) -> Result<(), InfoSessionError> {
    if value.trim().is_empty()
        || value == "."
        || value == ".."
        || value.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || matches!(character, '/' | '\\' | '?' | '#' | '&' | '=')
        })
        || invalid_percent_encoding(value)
        || path_contains_encoded_escape(value)
    {
        return Err(InfoSessionError::InvalidConfig(format!(
            "INFO {field} is not a safe path component"
        )));
    }
    Ok(())
}

/// THUInfo uses #/publish/<id>. Retain the historical <id>/publish spelling
/// as well, but never treat arbitrary hash routes or empty ids as publications.
fn safe_publication_fragment(fragment: Option<&str>) -> Result<Option<String>, InfoSessionError> {
    let Some(fragment) = fragment else {
        return Ok(None);
    };
    if fragment.is_empty()
        || fragment
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(InfoSessionError::NewsUnexpectedPath);
    }
    let marker = fragment.strip_prefix('/').unwrap_or(fragment);
    let id = marker
        .strip_prefix("publish/")
        .or_else(|| marker.strip_suffix("/publish"))
        .ok_or(InfoSessionError::NewsUnexpectedPath)?;
    // Publication IDs are opaque scalar components, not encoded routes.
    if id.len() > 512 || id.contains('%') {
        return Err(InfoSessionError::NewsUnexpectedPath);
    }
    validate_detail_component(id, "publication_id")
        .map_err(|_| InfoSessionError::NewsUnexpectedPath)?;
    Ok(Some(id.to_owned()))
}

fn split_safe_publication_fragment(
    link: &str,
) -> Result<(String, Option<String>), InfoSessionError> {
    let Some((without_fragment, fragment)) = link.split_once('#') else {
        return Ok((link.to_owned(), None));
    };
    if without_fragment.is_empty() {
        return Err(InfoSessionError::NewsUnexpectedPath);
    }
    let publication_id =
        safe_publication_fragment(Some(fragment)).map_err(|error| match error {
            InfoSessionError::NewsUnexpectedPath => InfoSessionError::InvalidConfig(
                "INFO article link fragment is not a supported publication marker".to_owned(),
            ),
            error => error,
        })?;
    Ok((without_fragment.to_owned(), publication_id))
}

fn is_webvpn_mapped_path(path: &str) -> bool {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['\\', '?', '#'])
        || path.chars().any(char::is_control)
        || invalid_percent_encoding(path)
        || path_contains_encoded_escape(path)
    {
        return false;
    }
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let Some(first) = segments.next() else {
        return false;
    };
    matches!(first, "http" | "https" | "http-80" | "https-443") && segments.next().is_some()
}

fn validate_mapping_prefix(prefix: &str) -> Result<(), InfoSessionError> {
    if prefix.trim().is_empty()
        || !prefix.starts_with('/')
        || prefix.starts_with("//")
        || prefix.ends_with('/')
        || prefix.contains(['\\', '?', '#'])
        || prefix.contains("..")
        || prefix.chars().any(char::is_control)
        || invalid_percent_encoding(prefix)
        || path_contains_encoded_escape(prefix)
        || prefix[1..].split('/').any(|segment| segment.is_empty())
    {
        return Err(InfoSessionError::NewsUnexpectedPath);
    }
    Ok(())
}

fn safe_news_mapping_path(path: &str, mapping_prefix: &str) -> bool {
    validate_mapping_prefix(mapping_prefix).is_ok()
        && path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains(['\\', '?', '#'])
        && !path.contains("..")
        && !path.chars().any(char::is_control)
        && !invalid_percent_encoding(path)
        && !path_contains_encoded_escape(path)
        && path_has_prefix(path, mapping_prefix)
        && path != mapping_prefix
}

#[path = "info_news_navigation.rs"]
mod news_navigation;

#[cfg(test)]
mod info_session_extra_tests {
    use super::*;

    #[test]
    fn parse_portal_user_profile_extracts_standard_and_raw_fields() {
        let body = r#"{
            "result": "success",
            "object": {
                "ryh": "2024310001",
                "xm": "张三",
                "dwh": "010",
                "dwmc": "计算机系",
                "rylxmc": "博士研究生",
                "dzyx": "zhangsan@mails.tsinghua.edu.cn",
                "sjh": "13800138000",
                "nj": 2024
            }
        }"#;
        let profile = parse_portal_user_profile(body).expect("user profile");
        assert_eq!(profile.user_id, "2024310001");
        assert_eq!(profile.name.as_deref(), Some("张三"));
        assert_eq!(profile.unit_code.as_deref(), Some("010"));
        assert_eq!(profile.unit_name.as_deref(), Some("计算机系"));
        assert_eq!(profile.identity_type.as_deref(), Some("博士研究生"));
        assert_eq!(
            profile.email.as_deref(),
            Some("zhangsan@mails.tsinghua.edu.cn")
        );
        assert_eq!(profile.phone.as_deref(), Some("13800138000"));
        assert_eq!(profile.masked_phone.as_deref(), Some("138****8000"));
        assert_eq!(profile.academic_stage.as_deref(), Some("graduate"));
        assert_eq!(profile.raw_fields.get("nj").map(String::as_str), Some("2024"));
        assert!(!profile.raw_fields.contains_key("sjh"));
    }

    #[test]
    fn parse_portal_user_profile_maps_dwjc_and_redacts_sensitive_raw_fields() {
        let body = r#"{
            "result": "success",
            "object": {
                "ryh": "2024210002",
                "xm": "李四",
                "dwjc": "软件学院",
                "zwrylx": "硕士研究生",
                "dzxx": "lisi@mails.tsinghua.edu.cn",
                "yddh": "13912345678",
                "zjhm": "110101200001011234",
                "csrq": "2000-01-01"
            }
        }"#;
        let profile = parse_portal_user_profile(body).expect("user profile");
        assert_eq!(profile.user_id, "2024210002");
        assert_eq!(profile.name.as_deref(), Some("李四"));
        assert_eq!(profile.unit_name.as_deref(), Some("软件学院"));
        assert_eq!(profile.identity_type.as_deref(), Some("硕士研究生"));
        assert_eq!(profile.email.as_deref(), Some("lisi@mails.tsinghua.edu.cn"));
        assert_eq!(profile.masked_phone.as_deref(), Some("139****5678"));
        assert_eq!(profile.academic_stage.as_deref(), Some("graduate"));
        assert!(!profile.raw_fields.contains_key("zjhm"));
        assert!(!profile.raw_fields.contains_key("csrq"));
        assert!(!profile.raw_fields.contains_key("yddh"));
    }

    #[test]
    fn authweb_settings_parser_extracts_profile_and_redacts_debug_phone() {
        let html = r#"
            <html><body>
              <div class="info-row"><span>证件号</span><span>2024210002</span></div>
              <div class="info-row"><span>姓名</span><span>李四</span></div>
              <div class="info-row"><span>用户名</span><span>lisi24</span></div>
              <div class="info-row"><span>单位</span><span>软件学院</span></div>
              <div class="info-row"><span>手机号</span><span>13912345678</span></div>
            </body></html>
        "#;
        let parsed = crate::info_profile_enrichment::parse_authweb_account_settings_html(html)
            .expect("authweb settings");
        assert_eq!(parsed.user_id.as_deref(), Some("2024210002"));
        assert_eq!(parsed.name.as_deref(), Some("李四"));
        assert_eq!(parsed.username.as_deref(), Some("lisi24"));
        assert_eq!(parsed.unit_name.as_deref(), Some("软件学院"));
        assert_eq!(parsed.masked_phone.as_deref(), Some("139****5678"));
        assert_eq!(parsed.raw_phone.as_deref(), Some("13912345678"));
        let debug_str = format!("{parsed:?}");
        assert!(!debug_str.contains("13912345678"));
    }

    #[test]
    fn ic_card_avatar_validates_image_magic_and_rejects_oversized() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        let avatar = crate::info_profile_enrichment::IcCardAvatar::from_bytes(
            jpeg.to_vec(),
            Some("image/jpeg; charset=binary"),
        )
        .expect("valid jpeg");
        assert_eq!(avatar.content_type, "image/jpeg");
        assert!(!avatar.base64.is_empty());

        assert!(
            crate::info_profile_enrichment::IcCardAvatar::from_bytes(
                b"<html>login</html>".to_vec(),
                Some("text/html"),
            )
            .is_err()
        );
    }

    #[test]
    fn parse_portal_user_profile_rejects_login_and_missing_ryh() {
        assert!(matches!(
            parse_portal_user_profile(r#"{"result":"error","msg":"请先登录"}"#),
            Err(InfoSessionError::LoginRequired)
        ));
        assert!(matches!(
            parse_portal_user_profile(r#"{"result":"success","object":{"xm":"张三"}}"#),
            Err(InfoSessionError::PortalAccountResponse)
        ));
    }

    #[test]
    fn extract_app_redirect_yyfw_id_handles_bare_relative_and_absolute_urls() {
        assert_eq!(
            extract_app_redirect_yyfw_id("FF64DE15F6E17E49236E60789BD789E2").unwrap(),
            "FF64DE15F6E17E49236E60789BD789E2"
        );
        assert_eq!(
            extract_app_redirect_yyfw_id(
                "/f/info/portal_fg/common/roamingToApp?yyfwid=APP_12345"
            )
            .unwrap(),
            "APP_12345"
        );
        assert_eq!(
            extract_app_redirect_yyfw_id(
                "https://info.tsinghua.edu.cn/f/info/portal_fg/common/roamingToApp?yyfwid=APP_999"
            )
            .unwrap(),
            "APP_999"
        );
        assert!(extract_app_redirect_yyfw_id("   ").is_err());
        assert!(extract_app_redirect_yyfw_id("https://info.tsinghua.edu.cn/other").is_err());
        assert!(extract_app_redirect_yyfw_id("bad/id").is_err());
    }

    #[test]
    fn validate_portal_account_with_binding_supports_english_username_and_guards_mismatch() {
        let body = r#"{"result":"success","object":{"ryh":"2026210001","xm":"张晓东","yhm":"zhang-xd26"}}"#;
        // English alias with no prior bound student ID succeeds when ryh is numeric and yhm matches
        assert!(validate_portal_account_with_binding(body, "zhang-xd26", None).is_ok());
        // English alias with matching bound student ID succeeds
        assert!(
            validate_portal_account_with_binding(body, "zhang-xd26", Some("2026210001")).is_ok()
        );
        // English alias with mismatched bound student ID fails
        assert!(matches!(
            validate_portal_account_with_binding(body, "zhang-xd26", Some("2026219999")),
            Err(InfoSessionError::PortalAccountMismatch)
        ));
        // English alias with explicit yhm mismatch fails
        assert!(matches!(
            validate_portal_account_with_binding(body, "other-user26", None),
            Err(InfoSessionError::PortalAccountMismatch)
        ));
        // Numeric username still requires exact ryh match
        assert!(validate_portal_account_with_binding(body, "2026210001", None).is_ok());
        assert!(matches!(
            validate_portal_account_with_binding(body, "2026219999", None),
            Err(InfoSessionError::PortalAccountMismatch)
        ));
    }

    #[tokio::test]
    async fn bootstrap_cookie_retries_once_after_transient_connection_drop() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::AsyncWriteExt;
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local_addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.expect("accept");
                let n = hits_srv.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    // Drop the first connection immediately to simulate transient WebVPN reset
                    drop(stream);
                } else {
                    let body = "XSRF-TOKEN=retry-csrf-token-value; Path=/";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                }
            }
        });

        let base = Url::parse(&format!("http://{addr}/")).expect("base url");
        let mut config = InfoWebVpnConfig::default();
        config.webvpn_base_url = base;
        config.cookie_path = "/wengine-vpn/cookie".to_owned();
        let transport = CampusHttpTransport::new("thukit-test").expect("transport");
        let adapter = InfoSessionAdapter::new(config, transport).expect("adapter");

        let csrf = adapter
            .bootstrap_cookie()
            .await
            .expect("bootstrap_cookie should succeed after retry");
        assert_eq!(csrf.as_str(), "retry-csrf-token-value");
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        let _ = server.await;
    }
}
