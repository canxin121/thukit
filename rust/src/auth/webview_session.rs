//! Domain-allowlisted WebView cookie handoff for Tsinghua campus web pages.
//!
//! Exports only non-expired, domain-scoped cookies required for an embedded
//! WebView to open an allowlisted `https://*.tsinghua.edu.cn` target page
//! without exposing third-party cookies or plaintext credentials.

use std::fmt;

use cookie_store::{CookieDomain, CookieExpiration};
use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::transport::CampusCookieStore;

const TSINGHUA_ROOT_DOMAIN: &str = "tsinghua.edu.cn";
const TSINGHUA_DOMAIN_SUFFIX: &str = ".tsinghua.edu.cn";
const YUKETANG_ROOT_DOMAIN: &str = "yuketang.cn";
const YUKETANG_DOMAIN_SUFFIX: &str = ".yuketang.cn";
const IDENTITY_ORIGIN: &str = "https://id.tsinghua.edu.cn/";
const OAUTH_ORIGIN: &str = "https://oauth.tsinghua.edu.cn/";
const WEBVPN_ORIGIN: &str = "https://webvpn.tsinghua.edu.cn/";
const WEBVPN_HOST: &str = "webvpn.tsinghua.edu.cn";
const IDENTITY_HOST: &str = "id.tsinghua.edu.cn";
const LEARN_HOST: &str = "learn.tsinghua.edu.cn";
const LEARN_WEBVPN_MAPPING: &str =
    "77726476706e69737468656265737421fcf2408e297e7c4377068ea48d546d30ca8cc97bcc";
const WEBVPN_CIPHER_KEY: &[u8; 16] = b"wrdvpnisthebest!";
const WEBVPN_CIPHER_IV_HEX: &str = "77726476706e69737468656265737421";
const WEBVPN_TICKET_COOKIE_PREFIX: &str = "wengine_vpn_ticket";
const HOSPITAL_CHECKUP_LEGACY_IP: &str = "166.111.5.254";
const HOSPITAL_CHECKUP_LEGACY_PORT: u16 = 8080;
const HOSPITAL_CHECKUP_LEGACY_PATH_PREFIX: &str = "/pdfReport/";

/// One non-expired HTTP cookie handed off to a domain-allowlisted WebView.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebViewCookieDto {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub expires_epoch_ms: Option<i64>,
}

impl fmt::Debug for WebViewCookieDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebViewCookieDto")
            .field("name", &self.name)
            .field("value", &"<redacted>")
            .field("domain", &self.domain)
            .field("path", &self.path)
            .field("secure", &self.secure)
            .field("http_only", &self.http_only)
            .field("expires_epoch_ms", &self.expires_epoch_ms)
            .finish()
    }
}

/// Result of preparing a domain-allowlisted WebView session handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebViewSessionHandoffDto {
    pub target_url: String,
    pub cookies: Vec<WebViewCookieDto>,
    pub authenticated: bool,
    pub note: Option<String>,
}

fn host_is_allowed_tsinghua_domain(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    if lower.is_empty()
        || lower.starts_with('.')
        || lower.ends_with('.')
        || lower.contains("..")
    {
        return false;
    }
    lower == TSINGHUA_ROOT_DOMAIN || lower.ends_with(TSINGHUA_DOMAIN_SUFFIX)
}

fn host_is_allowed_yuketang_domain(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    if lower.is_empty()
        || lower.starts_with('.')
        || lower.ends_with('.')
        || lower.contains("..")
    {
        return false;
    }
    lower == YUKETANG_ROOT_DOMAIN || lower.ends_with(YUKETANG_DOMAIN_SUFFIX)
}

pub(crate) fn is_yuketang_webview_target(url: &Url) -> bool {
    url.host_str()
        .is_some_and(host_is_allowed_yuketang_domain)
}

pub(crate) fn cookies_have_yuketang_session(cookies: &[WebViewCookieDto]) -> bool {
    cookies.iter().any(|c| {
        let name = c.name.as_str();
        !c.value.trim().is_empty()
            && matches!(name, "sessionid" | "csrftoken" | "university_id" | "x_ykt_token")
    })
}

/// Strictly validates that `raw_url` is an `https://` URL targeting
/// `tsinghua.edu.cn` or a subdomain `*.tsinghua.edu.cn`.
///
/// Rejects non-HTTPS schemes (`http:`, `javascript:`, `file:`, `data:`, etc.),
/// IPv4/IPv6 literals, embedded userinfo credentials, and non-Tsinghua hosts.
pub fn validate_webview_target_url(raw_url: &str) -> Result<Url, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(String::from("WebView 目标链接无效"));
    }

    let url = Url::parse(trimmed).map_err(|_| String::from("WebView 目标链接格式无效"))?;

    if url.scheme() != "https" {
        return Err(String::from("WebView 仅允许访问 HTTPS 链接"));
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(String::from("WebView 目标链接不允许包含内嵌凭据"));
    }

    let Some(host) = url.host_str() else {
        return Err(String::from("WebView 目标链接缺少有效域名"));
    };
    let host_unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if host.starts_with('[') || host_unbracketed.parse::<std::net::IpAddr>().is_ok() {
        return Err(String::from("WebView 不允许直接访问 IP 地址"));
    }

    if !host_is_allowed_tsinghua_domain(host) && !host_is_allowed_yuketang_domain(host) {
        return Err(String::from(
            "WebView 仅允许访问 tsinghua.edu.cn 或 yuketang.cn 域内页面",
        ));
    }

    Ok(url)
}

pub(crate) fn is_allowed_legacy_hospital_checkup_url(url: &Url) -> bool {
    url.scheme() == "http"
        && url.host_str() == Some(HOSPITAL_CHECKUP_LEGACY_IP)
        && url.port() == Some(HOSPITAL_CHECKUP_LEGACY_PORT)
        && url.path().starts_with(HOSPITAL_CHECKUP_LEGACY_PATH_PREFIX)
        && url.username().is_empty()
        && url.password().is_none()
}

pub(crate) fn is_allowed_legacy_http_campus_url(url: &Url) -> bool {
    if url.scheme() != "http" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if is_allowed_legacy_hospital_checkup_url(url) {
        return true;
    }
    matches!(
        url.host_str().map(str::to_ascii_lowercase).as_deref(),
        Some("dagdzkf.tsinghua.edu.cn" | "myhome.tsinghua.edu.cn")
    )
}

/// Validates an incoming WebView target URL for `CampusRuntime::prepare_webview_session`.
/// Accepts standard HTTPS `*.tsinghua.edu.cn` URLs plus the two known legacy
/// HTTP campus portals (`dagdzkf.tsinghua.edu.cn` and the hospital checkup
/// server `166.111.5.254:8080/pdfReport/`) which are immediately wrapped into
/// `https://webvpn.tsinghua.edu.cn/...`.
pub(crate) fn validate_webview_entry_url(raw_url: &str) -> Result<Url, String> {
    if let Ok(url) = validate_webview_target_url(raw_url) {
        return Ok(url);
    }
    let trimmed = raw_url.trim();
    if !trimmed.is_empty() && !trimmed.chars().any(char::is_control) {
        if let Ok(url) = Url::parse(trimmed) {
            if is_allowed_legacy_http_campus_url(&url) {
                return Ok(url);
            }
        }
    }
    validate_webview_target_url(raw_url)
}

/// Validates an internal Tsinghua roaming target URL returned by INFO's
/// `onlineAppRedirect` API. Unlike direct WebView URLs, some legacy campus
/// backends (e.g. `xfzsf.tsinghua.edu.cn`, `zhjw.cic.tsinghua.edu.cn`,
/// `myhome.tsinghua.edu.cn`, `mails.tsinghua.edu.cn`) return `http://` URLs
/// that are immediately wrapped into `https://webvpn.tsinghua.edu.cn/http/...`.
pub(crate) fn validate_tsinghua_roaming_url(raw_url: &str) -> Result<Url, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(String::from("漫游目标链接无效"));
    }
    let url = Url::parse(trimmed).map_err(|_| String::from("漫游目标链接格式无效"))?;
    if is_allowed_legacy_hospital_checkup_url(&url) {
        return Ok(url);
    }
    if !matches!(url.scheme(), "http" | "https") {
        return Err(String::from("漫游目标链接仅允许 HTTP(S) 协议"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(String::from("漫游目标链接不允许包含内嵌凭据"));
    }
    let Some(host) = url.host_str() else {
        return Err(String::from("漫游目标链接缺少有效域名"));
    };
    let host_unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if host.starts_with('[') || host_unbracketed.parse::<std::net::IpAddr>().is_ok() {
        return Err(String::from("漫游目标链接不允许直接访问 IP 地址"));
    }
    if !host_is_allowed_tsinghua_domain(host) {
        return Err(String::from("漫游目标链接仅允许访问 tsinghua.edu.cn 域内页面"));
    }
    Ok(url)
}

/// Maps well-known direct campus portal landing URLs (e.g. from
/// `CANONICAL_WEBVIEW_ENTRIES`) to their official INFO `onlineAppRedirect`
/// `yyfwid` when INFO provides a one-time ticketed SSO entry for that exact
/// landing page.
pub(crate) fn canonical_roaming_yyfwid_for_direct_url(url: &Url) -> Option<&'static str> {
    let host = url.host_str()?.to_ascii_lowercase();
    let path = url.path();
    let is_root = path.is_empty() || path == "/";
    match host.as_str() {
        "xfzsf.tsinghua.edu.cn" if is_root => Some("FF64DE15F6E17E49236E60789BD789E2"),
        "50.tsinghua.edu.cn" if is_root => Some("5539ECF8CD815C7D3F5A8EE0A2D72441"),
        "visit.tsinghua.edu.cn" if path == "/visitor/pc/sso" => {
            Some("C52889552AA7F89258B3A38DF9DBAF27")
        }
        "hkglfw.tsinghua.edu.cn" if path == "/web/login" => {
            Some("B91DE4BB14A920179EBF6E4784F63298")
        }
        "career.cic.tsinghua.edu.cn"
            if path == "/xsglxt/f/jyxt/dwtz/studentIndex" || is_root =>
        {
            Some("C8327B5B856A776D11F3CD0414045143")
        }
        "zhjw.cic.tsinghua.edu.cn" if url.query() == Some("m=zyss_index") => {
            Some("1470F1FCE74B3C17B52F9030FE206E0C")
        }
        "93001.tsinghua.edu.cn" if is_root => {
            let frag = url
                .fragment()
                .unwrap_or_default()
                .trim()
                .trim_start_matches('/')
                .to_ascii_lowercase();
            if frag.starts_with("repair") {
                Some("4AC7B911EE3330B25E87E355A83F3EAD")
            } else if frag.starts_with("restaurant") || frag.starts_with("dining") {
                Some("DCD747B37D4A0D9A077278E9AB98EC56")
            } else if frag.starts_with("room") || frag.starts_with("housing") {
                Some("A66975F9F5122E0CCF6AB3BFDA473986")
            } else {
                None
            }
        }
        _ if is_allowed_legacy_hospital_checkup_url(url) => {
            Some("805533365A32CFB9FE596D36CC35271B")
        }
        _ => None,
    }
}

/// Returns whether `url` targets the WebVPN gateway host (either production
/// `webvpn.tsinghua.edu.cn` or the configured `webvpn_origin` in tests).
pub(crate) fn is_webvpn_origin_host(url: &Url, webvpn_origin: &Url) -> bool {
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    if host == WEBVPN_HOST {
        return true;
    }
    webvpn_origin
        .host_str()
        .map(str::to_ascii_lowercase)
        .is_some_and(|origin_host| {
            host == origin_host
                && url.scheme() == webvpn_origin.scheme()
                && url.port_or_known_default() == webvpn_origin.port_or_known_default()
        })
}

/// Returns whether `url` points to a WebVPN gateway error/failure endpoint
/// (such as `https://webvpn.tsinghua.edu.cn/wengine-vpn/failed`) indicating
/// WebVPN refused or failed to proxy the target campus resource.
pub(crate) fn is_webvpn_failure_url(url: &Url, webvpn_origin: &Url) -> bool {
    if !is_webvpn_origin_host(url, webvpn_origin) {
        return false;
    }
    let path = url.path().to_ascii_lowercase();
    path == "/wengine-vpn/failed"
        || path.starts_with("/wengine-vpn/failed/")
        || path == "/wengine-vpn/error"
        || path.starts_with("/wengine-vpn/error/")
        || path == "/wengine-vpn/403"
        || path == "/wengine-vpn/404"
        || path == "/wengine-vpn/502"
        || path == "/wengine-vpn/503"
        || path == "/wengine-vpn/504"
}

/// Returns whether `url` targets a verified public direct-HTTPS Tsinghua site
/// (such as New Tsinghua Xuetang `www.hall.tsinghua.edu.cn`) that works
/// directly over public HTTPS and is rejected by Tsinghua WebVPN
/// (`/wengine-vpn/failed`).
///
/// Only `https://` URLs on explicitly verified public hosts qualify so that
/// legacy `http://` and intranet-only campus hosts keep routing via WebVPN.
pub(crate) fn is_direct_public_campus_webview_host(url: &Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    matches!(
        host.as_str(),
        "www.hall.tsinghua.edu.cn" | "hall.tsinghua.edu.cn"
    )
}

/// Returns whether `url` points to a Tsinghua Identity authentication / 2FA
/// screen or WebVPN login screen rather than an authenticated campus page.
pub(crate) fn is_identity_or_login_url(url: &Url) -> bool {
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    let path = url.path().to_ascii_lowercase();
    if host == IDENTITY_HOST {
        return path.contains("/auth/")
            || path.contains("/login")
            || path.contains("/doubleauth/")
            || path.contains("/checksingle");
    }
    if host == WEBVPN_HOST {
        return path == "/login"
            || path.starts_with("/login/")
            || path.contains("/do/off/ui/auth/")
            || path.contains("/doubleauth/")
            || path.contains("/checksingle");
    }
    false
}

/// Returns whether `url` carries a one-time SSO ticket or token query parameter
/// on a campus application host (excluding identity/login endpoints).
pub(crate) fn url_has_one_time_sso_ticket(url: &Url) -> bool {
    if is_identity_or_login_url(url) {
        return false;
    }
    url.query_pairs().any(|(key, value)| {
        let trimmed = value.trim();
        !trimmed.is_empty()
            && matches!(
                key.to_ascii_lowercase().as_str(),
                "ticket" | "st" | "ssoticket" | "sso_ticket" | "token" | "auth_token" | "code" | "sid"
            )
    })
}

/// Returns whether `url` targets a campus SPA host (such as `93001.tsinghua.edu.cn`)
/// whose one-time SSO ticket is exchanged in browser JavaScript (e.g. into
/// `localStorage`/`sessionStorage`) and must NOT be consumed server-side.
pub(crate) fn is_spa_ticket_handoff_host(url: &Url) -> bool {
    url.host_str()
        .map(|host| matches!(host.to_ascii_lowercase().as_str(), "93001.tsinghua.edu.cn"))
        .unwrap_or(false)
}

/// Preserves an explicit hash fragment (e.g. `#/repair/submit`) from `original`
/// onto `target` when `target` has no fragment of its own.
pub(crate) fn preserve_url_fragment(target: &mut Url, original: &Url) {
    if target.fragment().is_none() {
        if let Some(fragment) = original.fragment().filter(|f| !f.trim().is_empty()) {
            target.set_fragment(Some(fragment));
        }
    }
}

/// Extracts a client-side redirect target from HTML `<meta http-equiv="refresh">`
/// or JavaScript `location.href` / `location.replace(...)` directives.
pub(crate) fn extract_html_redirect_url(base_url: &Url, html: &str) -> Option<Url> {
    let lower = html.to_ascii_lowercase();

    // 1. `<meta http-equiv="refresh" content="0;url=...">`
    if let Some(meta_idx) = lower.find("http-equiv") {
        let slice = &html[meta_idx..];
        let slice_lower = &lower[meta_idx..];
        if let Some(end_tag) = slice.find('>') {
            let tag = &slice[..end_tag];
            let tag_lower = &slice_lower[..end_tag];
            if tag_lower.contains("refresh") {
                if let Some(url_idx) = tag_lower.find("url=") {
                    let raw = tag[url_idx + 4..]
                        .trim()
                        .trim_matches(|c| matches!(c, '\"' | '\'' | ';' | ' '));
                    let raw = raw
                        .split(|c| matches!(c, '\"' | '\'' | ' ' | '>'))
                        .next()
                        .unwrap_or_default()
                        .replace("&amp;", "&");
                    if !raw.is_empty() {
                        if let Ok(resolved) = base_url.join(&raw) {
                            return Some(resolved);
                        }
                    }
                }
            }
        }
    }

    // 2. JavaScript `location.replace("...")` / `location.href = "..."`
    for needle in [
        "location.replace(",
        "location.assign(",
        "location.href=",
        "location.href =",
        "window.location=",
        "window.location =",
        "top.location.href=",
        "top.location.href =",
    ] {
        if let Some(idx) = lower.find(needle) {
            let rest = html[idx + needle.len()..].trim_start();
            let quote = match rest.as_bytes().first().copied() {
                Some(b'"') => '"',
                Some(b'\'') => '\'',
                _ => continue,
            };
            let after_quote = &rest[1..];
            if let Some(end_idx) = after_quote.find(quote) {
                let candidate = after_quote[..end_idx].trim().replace("&amp;", "&");
                if !candidate.is_empty()
                    && !candidate.starts_with("javascript:")
                    && !candidate.starts_with('#')
                {
                    if let Ok(resolved) = base_url.join(&candidate) {
                        return Some(resolved);
                    }
                }
            }
        }
    }

    None
}

fn looks_like_uuid_v4(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// Resolves an opaque Learn homework selector UUID inside a Learn homework
/// WebView URL (`/tijiao`, `/viewZy`, `/viewTj`, `/viewCj`) into the real
/// account-bound `xszyid` (and `zyid` for `viewZy`) without exposing raw Learn
/// IDs in Flutter DTOs.
///
/// If an opaque UUID selector is expired or not found in the active runtime
/// table, safely falls back to the course homework list (`beforePageList`)
/// rather than opening a broken Learn page.
pub(crate) fn resolve_learn_homework_webview_url<F>(
    url: &Url,
    lookup: F,
) -> (Url, Option<String>)
where
    F: Fn(&str) -> Option<(String, String, Option<String>)>,
{
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return (url.clone(), None);
    };
    let learn_prefix = if host == LEARN_HOST {
        Some(String::new())
    } else if host == WEBVPN_HOST {
        let prefix = format!("/https/{LEARN_WEBVPN_MAPPING}");
        if url.path() == prefix || url.path().starts_with(&format!("{prefix}/")) {
            Some(prefix)
        } else {
            None
        }
    } else {
        None
    };
    let Some(prefix) = learn_prefix else {
        return (url.clone(), None);
    };

    let sub_path = url.path().strip_prefix(&prefix).unwrap_or(url.path());
    let is_hw_action = matches!(
        sub_path,
        "/f/wlxt/kczy/zy/student/tijiao"
            | "/f/wlxt/kczy/zy/student/viewZy"
            | "/f/wlxt/kczy/zy/student/viewTj"
            | "/f/wlxt/kczy/zy/student/viewCj"
    );
    if !is_hw_action {
        return (url.clone(), None);
    }

    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let course_id = pairs
        .iter()
        .find(|(k, _)| k == "wlkcid")
        .map(|(_, v)| v.trim().to_owned())
        .unwrap_or_default();
    let candidate = pairs
        .iter()
        .find(|(k, _)| k == "xszyid")
        .or_else(|| pairs.iter().find(|(k, _)| k == "zyid"))
        .map(|(_, v)| v.trim().to_owned())
        .unwrap_or_default();

    if candidate.is_empty() {
        return (url.clone(), None);
    }

    if let Some((sel_course_id, student_id, base_id)) = lookup(&candidate) {
        let effective_course_id = if !sel_course_id.trim().is_empty() {
            sel_course_id.trim().to_owned()
        } else {
            course_id
        };
        let mut resolved = url.clone();
        {
            let mut qp = resolved.query_pairs_mut();
            qp.clear();
            qp.append_pair("wlkcid", &effective_course_id);
            if sub_path == "/f/wlxt/kczy/zy/student/viewZy" {
                qp.append_pair("sfgq", "0");
                if let Some(ref zyid) = base_id {
                    qp.append_pair("zyid", zyid);
                }
                qp.append_pair("xszyid", &student_id);
            } else {
                qp.append_pair("xszyid", &student_id);
            }
        }
        return (resolved, None);
    }

    if (looks_like_uuid_v4(&candidate) || candidate.contains("::")) && !course_id.is_empty() {
        let mut fallback = url.clone();
        fallback.set_path(&format!("{prefix}/f/wlxt/kczy/zy/student/beforePageList"));
        fallback
            .query_pairs_mut()
            .clear()
            .append_pair("wlkcid", &course_id);
        return (
            fallback,
            Some(String::from("作业临时标识已过期，已自动跳转到课程作业列表")),
        );
    }

    (url.clone(), None)
}

/// Resolves a course identifier (`wlkcid`) inside a Learn WebView URL
/// (homework list, course files, homework actions, announcements, discussions)
/// into the verified account-bound real `wlkcid` inside Rust.
///
/// The `resolve` callback returns:
/// - `None`: no verified catalog context is available, so keep `url` untouched.
/// - `Some(Some(real_wlkcid))`: rewrite `wlkcid` to `real_wlkcid`.
/// - `Some(None)`: a verified catalog is available and `wlkcid` does not match
///   any current course, so safely fall back to Learn student home rather than
///   landing on Learn's permission-denied screen.
pub(crate) fn resolve_learn_course_webview_url<F>(
    url: &Url,
    resolve: F,
) -> (Url, Option<String>)
where
    F: Fn(&str) -> Option<Option<String>>,
{
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return (url.clone(), None);
    };
    let learn_prefix = if host == LEARN_HOST {
        Some(String::new())
    } else if host == WEBVPN_HOST {
        let prefix = format!("/https/{LEARN_WEBVPN_MAPPING}");
        if url.path() == prefix || url.path().starts_with(&format!("{prefix}/")) {
            Some(prefix)
        } else {
            None
        }
    } else {
        None
    };
    let Some(prefix) = learn_prefix else {
        return (url.clone(), None);
    };

    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let Some((_, raw_wlkcid)) = pairs.iter().find(|(k, _)| k == "wlkcid") else {
        return (url.clone(), None);
    };
    let requested = raw_wlkcid.trim();
    if requested.is_empty() {
        let mut fallback = url.clone();
        fallback.set_path(&format!("{prefix}/f/wlxt/index/course/student/"));
        fallback.set_query(None);
        fallback.set_fragment(None);
        return (
            fallback,
            Some(String::from("未匹配到当前学期的对应课程，已打开网络学堂首页")),
        );
    }

    match resolve(requested) {
        None => (url.clone(), None),
        Some(Some(real_wlkcid)) => {
            let trimmed_real = real_wlkcid.trim();
            if trimmed_real.is_empty() || trimmed_real == requested {
                return (url.clone(), None);
            }
            let mut rewritten = url.clone();
            {
                let mut qp = rewritten.query_pairs_mut();
                qp.clear();
                for (k, v) in &pairs {
                    if k == "wlkcid" {
                        qp.append_pair(k, trimmed_real);
                    } else {
                        qp.append_pair(k, v);
                    }
                }
            }
            (rewritten, None)
        }
        Some(None) => {
            let mut fallback = url.clone();
            fallback.set_path(&format!("{prefix}/f/wlxt/index/course/student/"));
            fallback.set_query(None);
            fallback.set_fragment(None);
            (
                fallback,
                Some(String::from("未匹配到当前学期的对应课程，已打开网络学堂首页")),
            )
        }
    }
}

/// Extracts `yyfwid` from an Info Portal roaming URL such as
/// `https://info.tsinghua.edu.cn/f/info/portal_fg/common/roamingToApp?yyfwid=...`.
pub(crate) fn extract_info_roaming_yyfwid(url: &Url) -> Option<String> {
    let host = url.host_str()?.to_ascii_lowercase();
    if host != "info.tsinghua.edu.cn" {
        return None;
    }
    if !url.path().ends_with("/roamingToApp") {
        return None;
    }
    url.query_pairs()
        .find(|(k, _)| k == "yyfwid")
        .map(|(_, v)| v.trim().to_owned())
        .filter(|v| {
            !v.is_empty()
                && !v.chars().any(char::is_control)
                && !v.contains(['/', '?', '#', ':'])
        })
}

/// Defensively normalizes known fragile Tsinghua WebView deep links before
/// handoff so legacy/stale callers do not trigger server-side 500/404 errors:
/// - Learn course files (`/f/wlxt/kj/wlkc_kjxxb/student/beforePageList`) MUST
///   carry `sfgk=0`; omitting it causes Learn backend to return HTTP 500.
/// - Learn course homework list moved from `/f/wlxt/kczy/zy/student/index`
///   (HTTP 404) to `/f/wlxt/kczy/zy/student/beforePageList`.
/// - Learn root `/` or `/f/wlxt/index/course/student/index` normalizes to
///   `/f/wlxt/index/course/student/`.
pub fn normalize_campus_webview_url(url: &Url) -> Url {
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return url.clone();
    };

    let learn_prefix = if host == LEARN_HOST {
        Some(String::new())
    } else if host == WEBVPN_HOST {
        let prefix = format!("/https/{LEARN_WEBVPN_MAPPING}");
        if url.path() == prefix || url.path().starts_with(&format!("{prefix}/")) {
            Some(prefix)
        } else {
            None
        }
    } else {
        None
    };

    let Some(prefix) = learn_prefix else {
        return url.clone();
    };

    let sub_path = url.path().strip_prefix(&prefix).unwrap_or(url.path());
    let mut normalized = url.clone();

    if sub_path == "/f/wlxt/kj/wlkc_kjxxb/student/beforePageList" {
        let has_sfgk = normalized.query_pairs().any(|(k, _)| k == "sfgk");
        if !has_sfgk {
            normalized.query_pairs_mut().append_pair("sfgk", "0");
        }
    } else if sub_path == "/f/wlxt/kczy/zy/student/index" {
        normalized.set_path(&format!("{prefix}/f/wlxt/kczy/zy/student/beforePageList"));
    } else if sub_path.is_empty()
        || sub_path == "/"
        || sub_path == "/f/wlxt/index/course/student/index"
    {
        normalized.set_path(&format!("{prefix}/f/wlxt/index/course/student/"));
    }

    normalized
}

/// Encodes a campus hostname using Tsinghua WebVPN's AES-128-CFB-128 scheme
/// (`key = iv = "wrdvpnisthebest!"`, hex-prefixed with the IV).
pub fn encode_webvpn_host(host: &str) -> String {
    let lower = host.trim().to_ascii_lowercase();
    let round_keys = aes128_expand_key(WEBVPN_CIPHER_KEY);
    let mut feedback = *WEBVPN_CIPHER_KEY;
    let mut out = String::with_capacity(WEBVPN_CIPHER_IV_HEX.len() + lower.len() * 2);
    out.push_str(WEBVPN_CIPHER_IV_HEX);

    for chunk in lower.as_bytes().chunks(16) {
        let keystream = aes128_encrypt_block(&round_keys, &feedback);
        let mut next_feedback = [0_u8; 16];
        for (i, &plain_byte) in chunk.iter().enumerate() {
            let cipher_byte = plain_byte ^ keystream[i];
            next_feedback[i] = cipher_byte;
            const HEX: &[u8; 16] = b"0123456789abcdef";
            out.push(HEX[(cipher_byte >> 4) as usize] as char);
            out.push(HEX[(cipher_byte & 0x0f) as usize] as char);
        }
        feedback = next_feedback;
    }
    out
}

/// Maps an allowlisted `http(s)://*.tsinghua.edu.cn/...` URL onto the WebVPN
/// gateway (`https://webvpn.tsinghua.edu.cn/<proto>/<encoded_host><path>?<query>#<fragment>`).
///
/// Leaves `webvpn.tsinghua.edu.cn` and `id.tsinghua.edu.cn` unmapped.
pub fn map_tsinghua_url_to_webvpn(url: &Url, webvpn_origin: &Url) -> Result<Url, String> {
    let Some(host) = url.host_str() else {
        return Err(String::from("目标链接缺少有效域名"));
    };
    let lower_host = host.to_ascii_lowercase();
    let webvpn_host = webvpn_origin
        .host_str()
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| WEBVPN_HOST.to_owned());

    if lower_host == webvpn_host || lower_host == IDENTITY_HOST {
        return Ok(url.clone());
    }
    if !host_is_allowed_tsinghua_domain(&lower_host)
        && !is_allowed_legacy_hospital_checkup_url(url)
    {
        return Err(String::from("WebVPN 映射仅允许 tsinghua.edu.cn 域内页面"));
    }

    let scheme = url.scheme();
    if !matches!(scheme, "http" | "https") {
        return Err(String::from("WebVPN 映射仅支持 HTTP(S) 协议"));
    }

    let proto = match url.port() {
        Some(port) => format!("{scheme}-{port}"),
        None => scheme.to_owned(),
    };
    let encoded_host = encode_webvpn_host(&lower_host);
    let path = if url.path().is_empty() {
        "/"
    } else {
        url.path()
    };

    let mut mapped = webvpn_origin.clone();
    mapped.set_path(&format!("/{proto}/{encoded_host}{path}"));
    mapped.set_query(url.query());
    mapped.set_fragment(url.fragment());
    Ok(mapped)
}

fn is_webvpn_ticket_cookie(name: &str) -> bool {
    name == WEBVPN_TICKET_COOKIE_PREFIX || name.starts_with(WEBVPN_TICKET_COOKIE_PREFIX)
}

/// Returns whether `url` targets Web Learning (`learn.tsinghua.edu.cn`) either
/// directly or via its Tsinghua WebVPN HTTPS mapping prefix.
pub(crate) fn is_learn_webview_target(url: &Url) -> bool {
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    if host == LEARN_HOST {
        return true;
    }
    if host == WEBVPN_HOST {
        let prefix = format!("/https/{LEARN_WEBVPN_MAPPING}");
        return url.path() == prefix || url.path().starts_with(&format!("{prefix}/"));
    }
    false
}

/// Returns whether the cookie jar currently holds an unexpired WebVPN ticket
/// cookie (`wengine_vpn_ticket` or host-suffixed `wengine_vpn_ticket*`) on
/// `webvpn.tsinghua.edu.cn`.
pub(crate) fn jar_has_webvpn_session(jar: &CampusCookieStore) -> bool {
    let webvpn_url = Url::parse(WEBVPN_ORIGIN).expect("static webvpn origin");
    jar.with_cookie_store(|store| {
        store.iter_unexpired().any(|cookie| {
            is_webvpn_ticket_cookie(cookie.name())
                && !cookie.value().trim().is_empty()
                && cookie.domain.matches(&webvpn_url)
        })
    })
    .unwrap_or(false)
}

fn webvpn_mapping_prefix(url: &Url) -> Option<String> {
    let host = url.host_str()?.to_ascii_lowercase();
    if host != WEBVPN_HOST {
        return None;
    }
    let mut segments = url.path().split('/').filter(|s| !s.is_empty());
    let proto = segments.next()?;
    let mapping = segments.next()?;
    if !mapping.starts_with(WEBVPN_CIPHER_IV_HEX) {
        return None;
    }
    Some(format!("/{proto}/{mapping}"))
}

fn aes128_xtime(byte: u8) -> u8 {
    if byte & 0x80 != 0 {
        (byte << 1) ^ 0x1b
    } else {
        byte << 1
    }
}

fn aes128_expand_key(key: &[u8; 16]) -> [u8; 176] {
    let mut expanded = [0_u8; 176];
    expanded[..16].copy_from_slice(key);
    let mut generated = 16;
    let mut rcon = 1_u8;
    while generated < expanded.len() {
        let mut temp = [0_u8; 4];
        temp.copy_from_slice(&expanded[generated - 4..generated]);
        if generated % 16 == 0 {
            temp.rotate_left(1);
            for byte in &mut temp {
                *byte = AES_SBOX[*byte as usize];
            }
            temp[0] ^= rcon;
            rcon = aes128_xtime(rcon);
        }
        for byte in temp {
            expanded[generated] = expanded[generated - 16] ^ byte;
            generated += 1;
        }
    }
    expanded
}

fn aes128_encrypt_block(round_keys: &[u8; 176], block: &[u8; 16]) -> [u8; 16] {
    let mut state = *block;
    for (s, k) in state.iter_mut().zip(&round_keys[..16]) {
        *s ^= *k;
    }
    for round in 1..=10 {
        for byte in &mut state {
            *byte = AES_SBOX[*byte as usize];
        }
        let orig = state;
        for row in 1..4 {
            for col in 0..4 {
                state[4 * col + row] = orig[4 * ((col + row) % 4) + row];
            }
        }
        if round < 10 {
            for col in state.chunks_exact_mut(4) {
                let [a, b, c, d] = [col[0], col[1], col[2], col[3]];
                let xa = aes128_xtime(a);
                let xb = aes128_xtime(b);
                let xc = aes128_xtime(c);
                let xd = aes128_xtime(d);
                col[0] = xa ^ xb ^ b ^ c ^ d;
                col[1] = a ^ xb ^ xc ^ c ^ d;
                col[2] = a ^ b ^ xc ^ xd ^ d;
                col[3] = xa ^ a ^ b ^ c ^ xd;
            }
        }
        for (s, k) in state.iter_mut().zip(&round_keys[round * 16..(round + 1) * 16]) {
            *s ^= *k;
        }
    }
    state
}

const AES_SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

fn cookie_name_looks_like_password(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "password" | "passwd" | "pwd" | "user_password" | "user_pwd"
    ) || lower.contains("password")
        || lower.contains("passwd")
}

/// Extracts non-expired cookies from `jar` scoped strictly to:
/// - `id.tsinghua.edu.cn` (SSO session + trusted device cookies)
/// - `oauth.tsinghua.edu.cn` (OAuth roaming cookies, e.g. Tsinghua Cloud)
/// - `webvpn.tsinghua.edu.cn` (WebVPN gateway ticket + target mapping cookies)
/// - the validated `target_url` host and its parent `.tsinghua.edu.cn` domain
///
/// Never includes expired cookies, third-party cookies, or plaintext password cookies.
pub fn extract_webview_cookies(
    jar: &CampusCookieStore,
    target_url: &Url,
) -> Result<Vec<WebViewCookieDto>, String> {
    let validated_target = validate_webview_target_url(target_url.as_str())?;
    let is_yuketang = is_yuketang_webview_target(&validated_target);
    let identity_url = Url::parse(IDENTITY_ORIGIN).expect("static identity origin");
    let oauth_url = Url::parse(OAUTH_ORIGIN).expect("static oauth origin");
    let webvpn_url = Url::parse(WEBVPN_ORIGIN).expect("static webvpn origin");
    let target_webvpn_prefix = webvpn_mapping_prefix(&validated_target);

    jar.with_cookie_store(|store| {
        let mut cookies = Vec::new();
        for cookie in store.iter_unexpired() {
            if cookie_name_looks_like_password(cookie.name()) {
                continue;
            }

            let Some(raw_domain) = cookie.domain.as_cow() else {
                continue;
            };
            let normalized_domain = raw_domain.trim_start_matches('.');
            if is_yuketang {
                if !host_is_allowed_yuketang_domain(normalized_domain) {
                    continue;
                }
                if !cookie.domain.matches(&validated_target) {
                    continue;
                }
            } else {
                if !host_is_allowed_tsinghua_domain(normalized_domain) {
                    continue;
                }

                let matches_webvpn = cookie.domain.matches(&webvpn_url);
                let matches_scope = cookie.domain.matches(&identity_url)
                    || cookie.domain.matches(&oauth_url)
                    || matches_webvpn
                    || cookie.domain.matches(&validated_target);
                if !matches_scope {
                    continue;
                }
            }

            let cookie_path = cookie.path.as_ref();
            if normalized_domain.eq_ignore_ascii_case(WEBVPN_HOST)
                && cookie_path != "/"
                && !cookie_path.is_empty()
            {
                let matches_mapping = target_webvpn_prefix.as_ref().is_some_and(|target_prefix| {
                    cookie_path == target_prefix
                        || cookie_path.starts_with(&format!("{target_prefix}/"))
                });
                if !matches_mapping {
                    continue;
                }
            }

            let domain = match &cookie.domain {
                CookieDomain::Suffix(suffix) => {
                    if suffix.starts_with('.') {
                        suffix.clone()
                    } else {
                        format!(".{suffix}")
                    }
                }
                CookieDomain::HostOnly(host) => host.clone(),
                _ => normalized_domain.to_owned(),
            };

            let expires_epoch_ms = match cookie.expires {
                CookieExpiration::AtUtc(dt) => {
                    let secs = dt.unix_timestamp();
                    let millis = i64::from(dt.millisecond());
                    secs.checked_mul(1_000).and_then(|s| s.checked_add(millis))
                }
                CookieExpiration::SessionEnd => None,
            };

            cookies.push(WebViewCookieDto {
                name: cookie.name().to_owned(),
                value: cookie.value().to_owned(),
                domain,
                path: cookie_path.to_owned(),
                secure: cookie.secure().unwrap_or(false),
                http_only: cookie.http_only().unwrap_or(false),
                expires_epoch_ms,
            });
        }

        cookies.sort_by(|a, b| {
            (&a.domain, &a.path, &a.name).cmp(&(&b.domain, &b.path, &b.name))
        });
        cookies.dedup_by(|a, b| a.domain == b.domain && a.path == b.path && a.name == b.name);
        cookies
    })
}

/// Validates `raw_target_url` and builds a [`WebViewSessionHandoffDto`] from `jar`.
pub fn build_webview_session_handoff(
    jar: &CampusCookieStore,
    raw_target_url: &str,
    authenticated: bool,
) -> Result<WebViewSessionHandoffDto, String> {
    let target_url = normalize_campus_webview_url(&validate_webview_target_url(raw_target_url)?);
    let cookies = extract_webview_cookies(jar, &target_url)?;
    let note = if !authenticated {
        if is_yuketang_webview_target(&target_url) {
            Some(String::from("荷塘雨课堂会话尚未建立，请先扫码登录或在页面中登录"))
        } else {
            Some(String::from("统一身份认证会话尚未建立，WebView 可能需要重新登录"))
        }
    } else if cookies.is_empty() {
        Some(String::from("当前会话未包含目标域名的有效 Cookie"))
    } else {
        None
    };

    Ok(WebViewSessionHandoffDto {
        target_url: target_url.to_string(),
        cookies,
        authenticated,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_valid_tsinghua_https_urls() {
        let valid_urls = [
            "https://tsinghua.edu.cn/",
            "https://info.tsinghua.edu.cn/index.jsp",
            "https://learn.tsinghua.edu.cn/f/wlxt/index/course/student/",
            "https://thos.tsinghua.edu.cn/fp/",
            "https://zhjw.cic.tsinghua.edu.cn/",
            "https://yjsy.cic.tsinghua.edu.cn/",
            "https://zhjwxk.cic.tsinghua.edu.cn/",
            "https://mails.tsinghua.edu.cn/",
            "https://cloud.tsinghua.edu.cn/",
            "https://50.tsinghua.edu.cn/",
            "https://webvpn.tsinghua.edu.cn/",
            "https://ecard.tsinghua.edu.cn/",
            "https://myhome.tsinghua.edu.cn/",
            "https://cab.lib.tsinghua.edu.cn/",
            "https://seat.lib.tsinghua.edu.cn/",
            "https://hospital.tsinghua.edu.cn/",
            "https://LEARN.TSINGHUA.EDU.CN/f/wlxt/index",
        ];

        for raw in valid_urls {
            let parsed = validate_webview_target_url(raw)
                .unwrap_or_else(|err| panic!("expected valid URL {raw}, got error: {err}"));
            assert_eq!(parsed.scheme(), "https");
        }
    }

    #[test]
    fn allowlist_rejects_disallowed_schemes_hosts_and_literals() {
        let invalid_urls = [
            "",
            "   ",
            "http://learn.tsinghua.edu.cn/",
            "http://info.tsinghua.edu.cn/",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,<script>alert(1)</script>",
            "https://166.111.4.100/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://example.com/",
            "https://google.com/search?q=tsinghua.edu.cn",
            "https://eviltsinghua.edu.cn/",
            "https://tsinghua.edu.cn.evil.com/",
            "https://learn.tsinghua.edu.cn.attacker.org/",
            "https://user:secret@info.tsinghua.edu.cn/",
            "https://info.tsinghua.edu.cn/\nSet-Cookie: a=b",
        ];

        for raw in invalid_urls {
            assert!(
                validate_webview_target_url(raw).is_err(),
                "expected URL to be rejected: {raw}"
            );
        }
    }

    #[test]
    fn cookie_extraction_scopes_strictly_to_sso_webvpn_target_and_parent() {
        let jar = CampusCookieStore::default();

        // 1. SSO cookie on id.tsinghua.edu.cn
        let id_url = Url::parse("https://id.tsinghua.edu.cn/do/off/ui/auth/login/form").unwrap();
        jar.add_cookie_str(
            "SESSION=sso-session-token; Path=/; Secure; HttpOnly",
            &id_url,
        );
        jar.add_cookie_str(
            "trusted_device=dev123; Path=/; Secure; Max-Age=86400",
            &id_url,
        );

        // 2. WebVPN cookie on webvpn.tsinghua.edu.cn
        let webvpn_url = Url::parse("https://webvpn.tsinghua.edu.cn/").unwrap();
        jar.add_cookie_str(
            "wengine_vpn_ticketwebvpn_tsinghua_edu_cn=vpn-ticket; Path=/; Secure; HttpOnly",
            &webvpn_url,
        );

        // 3. Target host cookie on learn.tsinghua.edu.cn
        let learn_url = Url::parse("https://learn.tsinghua.edu.cn/f/wlxt/index").unwrap();
        jar.add_cookie_str(
            "JSESSIONID=learn-jsession; Path=/; Secure; HttpOnly",
            &learn_url,
        );

        // 4. Parent .tsinghua.edu.cn cookie
        jar.add_cookie_str(
            "thu_global=global-val; Domain=.tsinghua.edu.cn; Path=/; Secure",
            &learn_url,
        );

        // 5. Unrelated Tsinghua sibling host (should NOT be exported for learn target)
        let mails_url = Url::parse("https://mails.tsinghua.edu.cn/").unwrap();
        jar.add_cookie_str("MAIL_SID=mail-only; Path=/; Secure; HttpOnly", &mails_url);

        // 6. Third-party host cookie (must NEVER be exported)
        let third_party_url = Url::parse("https://tracker.example.com/").unwrap();
        jar.add_cookie_str("TRACK=evil; Path=/; Secure", &third_party_url);

        // 7. Expired cookie on target host (must NOT be exported)
        jar.add_cookie_str(
            "EXPIRED_TOK=old; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
            &learn_url,
        );

        // 8. Defensive password-named cookie (must NEVER be exported)
        jar.add_cookie_str("password=plaintext-secret; Path=/; Secure", &id_url);

        let handoff = build_webview_session_handoff(
            &jar,
            "https://learn.tsinghua.edu.cn/f/wlxt/index/course/student/",
            true,
        )
        .expect("handoff should succeed");

        assert!(handoff.authenticated);
        assert!(handoff.note.is_none());
        assert_eq!(
            handoff.target_url,
            "https://learn.tsinghua.edu.cn/f/wlxt/index/course/student/"
        );

        let names: Vec<&str> = handoff.cookies.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"SESSION"), "missing SSO SESSION: {names:?}");
        assert!(
            names.contains(&"trusted_device"),
            "missing trusted_device: {names:?}"
        );
        assert!(
            names.contains(&"wengine_vpn_ticketwebvpn_tsinghua_edu_cn"),
            "missing WebVPN ticket: {names:?}"
        );
        assert!(
            names.contains(&"JSESSIONID"),
            "missing target JSESSIONID: {names:?}"
        );
        assert!(
            names.contains(&"thu_global"),
            "missing parent .tsinghua.edu.cn cookie: {names:?}"
        );

        // Must NOT contain sibling, third-party, expired, or password cookies
        assert!(!names.contains(&"MAIL_SID"));
        assert!(!names.contains(&"TRACK"));
        assert!(!names.contains(&"EXPIRED_TOK"));
        assert!(!names.contains(&"password"));

        // Verify metadata and Debug redaction
        let sso = handoff
            .cookies
            .iter()
            .find(|c| c.name == "SESSION")
            .unwrap();
        assert_eq!(sso.domain, "id.tsinghua.edu.cn");
        assert!(sso.secure);
        assert!(sso.http_only);
        assert!(sso.expires_epoch_ms.is_none());
        let debug_str = format!("{sso:?}");
        assert!(!debug_str.contains("sso-session-token"));

        let trusted = handoff
            .cookies
            .iter()
            .find(|c| c.name == "trusted_device")
            .unwrap();
        assert!(trusted.expires_epoch_ms.is_some());

        let global = handoff
            .cookies
            .iter()
            .find(|c| c.name == "thu_global")
            .unwrap();
        assert_eq!(global.domain, ".tsinghua.edu.cn");
    }

    #[test]
    fn encode_webvpn_host_matches_observed_tsinghua_mappings() {
        assert_eq!(
            encode_webvpn_host("learn.tsinghua.edu.cn"),
            "77726476706e69737468656265737421fcf2408e297e7c4377068ea48d546d30ca8cc97bcc"
        );
        assert_eq!(
            encode_webvpn_host("info.tsinghua.edu.cn"),
            "77726476706e69737468656265737421f9f9479369247b59700f81b9991b2631506205de"
        );
        assert_eq!(
            encode_webvpn_host("thos.tsinghua.edu.cn"),
            "77726476706e69737468656265737421e4ff4e8f69247b59700f81b9991b2631ca359dd4"
        );
        assert_eq!(
            encode_webvpn_host("zhjw.cic.tsinghua.edu.cn"),
            "77726476706e69737468656265737421eaff4b8b69336153301c9aa596522b20bc86e6e559a9b290"
        );
        assert_eq!(
            encode_webvpn_host("xfzsf.tsinghua.edu.cn"),
            "77726476706e69737468656265737421e8f15b8f217e7c4377068ea48d546d30157e803fde"
        );
        assert_eq!(
            encode_webvpn_host("card.tsinghua.edu.cn"),
            "77726476706e69737468656265737421f3f6539869247b59700f81b9991b2631a3818bc8"
        );
    }

    #[test]
    fn map_tsinghua_url_to_webvpn_preserves_query_fragment_and_upgrades_http() {
        let webvpn = Url::parse("https://webvpn.tsinghua.edu.cn/").unwrap();

        let pay = Url::parse(
            "http://xfzsf.tsinghua.edu.cn/xsglxt/b/j_spring_security_thauth_roaming_entry?gotoYwxt=gotoYwxt&gotoUrl=/jy/netpay/wszf.jsp&ticket=abc123",
        )
        .unwrap();
        let mapped_pay = map_tsinghua_url_to_webvpn(&pay, &webvpn).unwrap();
        assert_eq!(
            mapped_pay.as_str(),
            "https://webvpn.tsinghua.edu.cn/http/77726476706e69737468656265737421e8f15b8f217e7c4377068ea48d546d30157e803fde/xsglxt/b/j_spring_security_thauth_roaming_entry?gotoYwxt=gotoYwxt&gotoUrl=/jy/netpay/wszf.jsp&ticket=abc123"
        );

        let thos = Url::parse(
            "https://thos.tsinghua.edu.cn/fp/view?m=fp#from=hall&serveID=srv-001",
        )
        .unwrap();
        let mapped_thos = map_tsinghua_url_to_webvpn(&thos, &webvpn).unwrap();
        assert_eq!(
            mapped_thos.as_str(),
            "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421e4ff4e8f69247b59700f81b9991b2631ca359dd4/fp/view?m=fp#from=hall&serveID=srv-001"
        );

        // Already-mapped WebVPN and id.tsinghua.edu.cn remain untouched
        assert_eq!(
            map_tsinghua_url_to_webvpn(&mapped_thos, &webvpn).unwrap(),
            mapped_thos
        );
        let id = Url::parse("https://id.tsinghua.edu.cn/").unwrap();
        assert_eq!(map_tsinghua_url_to_webvpn(&id, &webvpn).unwrap(), id);
    }

    #[test]
    fn normalize_learn_urls_prevents_500_and_404() {
        let files_missing_sfgk = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kj/wlkc_kjxxb/student/beforePageList?wlkcid=2026-2027-1152230221",
        )
        .unwrap();
        assert_eq!(
            normalize_campus_webview_url(&files_missing_sfgk).as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kj/wlkc_kjxxb/student/beforePageList?wlkcid=2026-2027-1152230221&sfgk=0"
        );

        let files_with_sfgk = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kj/wlkc_kjxxb/student/beforePageList?wlkcid=2026-2027-1152230221&sfgk=0",
        )
        .unwrap();
        assert_eq!(
            normalize_campus_webview_url(&files_with_sfgk).as_str(),
            files_with_sfgk.as_str()
        );

        let hw_old = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/index?wlkcid=2026-2027-1152230221",
        )
        .unwrap();
        assert_eq!(
            normalize_campus_webview_url(&hw_old).as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/beforePageList?wlkcid=2026-2027-1152230221"
        );

        let learn_root = Url::parse("https://learn.tsinghua.edu.cn/").unwrap();
        assert_eq!(
            normalize_campus_webview_url(&learn_root).as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/index/course/student/"
        );
    }

    #[test]
    fn extract_info_roaming_yyfwid_parses_only_info_roaming_urls() {
        let pay = Url::parse(
            "https://info.tsinghua.edu.cn/f/info/portal_fg/common/roamingToApp?yyfwid=FF64DE15F6E17E49236E60789BD789E2",
        )
        .unwrap();
        assert_eq!(
            extract_info_roaming_yyfwid(&pay).as_deref(),
            Some("FF64DE15F6E17E49236E60789BD789E2")
        );

        let non_roaming = Url::parse("https://learn.tsinghua.edu.cn/").unwrap();
        assert_eq!(extract_info_roaming_yyfwid(&non_roaming), None);
    }

    #[test]
    fn webvpn_cookie_extraction_filters_unrelated_service_mapping_paths() {
        let jar = CampusCookieStore::default();
        let webvpn_root = Url::parse("https://webvpn.tsinghua.edu.cn/").unwrap();
        jar.add_cookie_str(
            "wengine_vpn_ticketwebvpn_tsinghua_edu_cn=vpn-master; Path=/; Secure; HttpOnly",
            &webvpn_root,
        );

        let learn_base = Url::parse(&format!(
            "https://webvpn.tsinghua.edu.cn/https/{LEARN_WEBVPN_MAPPING}/"
        ))
        .unwrap();
        jar.add_cookie_str(
            &format!(
                "JSESSIONID=learn-sess; Path=/https/{LEARN_WEBVPN_MAPPING}/; Secure; HttpOnly"
            ),
            &learn_base,
        );
        jar.add_cookie_str(
            &format!("XSRF-TOKEN=learn-xsrf; Path=/https/{LEARN_WEBVPN_MAPPING}/; Secure"),
            &learn_base,
        );

        let info_mapping = encode_webvpn_host("info.tsinghua.edu.cn");
        let info_base =
            Url::parse(&format!("https://webvpn.tsinghua.edu.cn/https/{info_mapping}/")).unwrap();
        jar.add_cookie_str(
            &format!("INFO_ONLY=info-sess; Path=/https/{info_mapping}/; Secure"),
            &info_base,
        );

        let target = format!(
            "https://webvpn.tsinghua.edu.cn/https/{LEARN_WEBVPN_MAPPING}/f/wlxt/kj/wlkc_kjxxb/student/beforePageList?wlkcid=123"
        );
        let handoff = build_webview_session_handoff(&jar, &target, true).unwrap();
        assert!(handoff.target_url.ends_with("wlkcid=123&sfgk=0"));

        let names: Vec<&str> = handoff.cookies.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"wengine_vpn_ticketwebvpn_tsinghua_edu_cn"));
        assert!(names.contains(&"JSESSIONID"));
        assert!(names.contains(&"XSRF-TOKEN"));
        assert!(!names.contains(&"INFO_ONLY"));
    }

    #[test]
    fn jar_has_webvpn_session_accepts_live_wengine_vpn_ticket_and_legacy_suffix() {
        use reqwest::cookie::CookieStore as ReqwestCookieStore;
        use reqwest::header::HeaderValue;

        let webvpn_url = Url::parse("https://webvpn.tsinghua.edu.cn/").unwrap();
        let add = |jar: &CampusCookieStore, raw: &str, url: &Url| {
            let header = HeaderValue::from_str(raw).unwrap();
            let mut iter = std::iter::once(&header);
            jar.set_cookies(&mut iter, url);
        };

        let live_jar = CampusCookieStore::default();
        add(
            &live_jar,
            "wengine_vpn_ticket=wrdvpn1-live123; Path=/; HttpOnly",
            &webvpn_url,
        );
        assert!(jar_has_webvpn_session(&live_jar));

        let legacy_jar = CampusCookieStore::default();
        add(
            &legacy_jar,
            "wengine_vpn_ticketwebvpn_tsinghua_edu_cn=legacy456; Path=/; Secure; HttpOnly",
            &webvpn_url,
        );
        assert!(jar_has_webvpn_session(&legacy_jar));

        let empty_val_jar = CampusCookieStore::default();
        add(
            &empty_val_jar,
            "wengine_vpn_ticket=; Path=/; HttpOnly",
            &webvpn_url,
        );
        assert!(!jar_has_webvpn_session(&empty_val_jar));

        let other_host_jar = CampusCookieStore::default();
        let learn_url = Url::parse("https://learn.tsinghua.edu.cn/").unwrap();
        add(
            &other_host_jar,
            "wengine_vpn_ticket=wronghost; Path=/; HttpOnly",
            &learn_url,
        );
        assert!(!jar_has_webvpn_session(&other_host_jar));
    }

    #[test]
    fn is_learn_webview_target_matches_direct_and_webvpn_mapped_learn_urls() {
        let direct =
            Url::parse("https://learn.tsinghua.edu.cn/f/wlxt/index/course/student/").unwrap();
        let mapped = Url::parse(
            "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421fcf2408e297e7c4377068ea48d546d30ca8cc97bcc/f/wlxt/kczy/zy/student/beforePageList?wlkcid=123",
        )
        .unwrap();
        let other = Url::parse("https://info.tsinghua.edu.cn/index.jsp").unwrap();
        assert!(is_learn_webview_target(&direct));
        assert!(is_learn_webview_target(&mapped));
        assert!(!is_learn_webview_target(&other));
    }

    #[test]
    fn resolve_learn_homework_webview_url_maps_opaque_selector_and_falls_back_on_expired() {
        let submit_url = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/tijiao?wlkcid=course-1&xszyid=550e8400-e29b-41d4-a716-446655440000",
        )
        .unwrap();
        let (resolved, note) = resolve_learn_homework_webview_url(&submit_url, |sel| {
            if sel == "550e8400-e29b-41d4-a716-446655440000" {
                Some((
                    String::from("course-1"),
                    String::from("xszy-real-123"),
                    Some(String::from("zy-base-456")),
                ))
            } else {
                None
            }
        });
        assert!(note.is_none());
        assert_eq!(
            resolved.as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/tijiao?wlkcid=course-1&xszyid=xszy-real-123"
        );

        let view_zy = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/viewZy?wlkcid=course-1&xszyid=550e8400-e29b-41d4-a716-446655440000",
        )
        .unwrap();
        let (resolved_zy, note_zy) = resolve_learn_homework_webview_url(&view_zy, |_| {
            Some((
                String::from("course-1"),
                String::from("xszy-real-123"),
                Some(String::from("zy-base-456")),
            ))
        });
        assert!(note_zy.is_none());
        assert_eq!(
            resolved_zy.as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/viewZy?wlkcid=course-1&sfgq=0&zyid=zy-base-456&xszyid=xszy-real-123"
        );

        let (fallback, fallback_note) =
            resolve_learn_homework_webview_url(&submit_url, |_| None);
        assert!(fallback_note.is_some());
        assert_eq!(
            fallback.as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/beforePageList?wlkcid=course-1"
        );

        // When incoming wlkcid is a display code (e.g. 60680051), the verified
        // course_id from HomeworkSelection MUST win over the incoming param.
        let code_submit = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/tijiao?wlkcid=60680051&xszyid=550e8400-e29b-41d4-a716-446655440000",
        )
        .unwrap();
        let (code_resolved, code_note) = resolve_learn_homework_webview_url(&code_submit, |_| {
            Some((
                String::from("2026-2027-1142006068005190"),
                String::from("xszy-real-999"),
                None,
            ))
        });
        assert!(code_note.is_none());
        assert_eq!(
            code_resolved.as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/tijiao?wlkcid=2026-2027-1142006068005190&xszyid=xszy-real-999"
        );

        // Legacy title::dueAt key falls back to course homework list when expired.
        let key_submit = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/tijiao?wlkcid=60680051&xszyid=HW1%3A%3A2026-12-30T15%3A59%3A00.000Z",
        )
        .unwrap();
        let (key_fallback, key_note) =
            resolve_learn_homework_webview_url(&key_submit, |_| None);
        assert!(key_note.is_some());
        assert_eq!(
            key_fallback.as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/beforePageList?wlkcid=60680051"
        );
    }

    #[test]
    fn resolve_learn_course_webview_url_rewrites_display_code_and_falls_back_when_unmatched() {
        let hw_list = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/beforePageList?wlkcid=60680051",
        )
        .unwrap();
        let (resolved, note) = resolve_learn_course_webview_url(&hw_list, |req| {
            if req == "60680051" {
                Some(Some(String::from("2026-2027-1142006068005190")))
            } else {
                Some(None)
            }
        });
        assert!(note.is_none());
        assert_eq!(
            resolved.as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/beforePageList?wlkcid=2026-2027-1142006068005190"
        );

        let files_list = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kj/wlkc_kjxxb/student/beforePageList?wlkcid=60680051&sfgk=0",
        )
        .unwrap();
        let (files_resolved, files_note) = resolve_learn_course_webview_url(&files_list, |req| {
            if req == "60680051" {
                Some(Some(String::from("2026-2027-1142006068005190")))
            } else {
                Some(None)
            }
        });
        assert!(files_note.is_none());
        assert_eq!(
            files_resolved.as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/kj/wlkc_kjxxb/student/beforePageList?wlkcid=2026-2027-1142006068005190&sfgk=0"
        );

        let unknown = Url::parse(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/beforePageList?wlkcid=not-enrolled",
        )
        .unwrap();
        let (fallback, fallback_note) =
            resolve_learn_course_webview_url(&unknown, |_| Some(None));
        assert!(fallback_note.is_some());
        assert_eq!(
            fallback.as_str(),
            "https://learn.tsinghua.edu.cn/f/wlxt/index/course/student/"
        );
    }

    #[test]
    fn validate_webview_entry_url_allows_pinned_legacy_http_only() {
        let checkup = validate_webview_entry_url("http://166.111.5.254:8080/pdfReport/login?ticket=abc");
        assert!(checkup.is_ok());
        let webvpn = Url::parse("https://webvpn.tsinghua.edu.cn/").unwrap();
        let mapped = map_tsinghua_url_to_webvpn(&checkup.unwrap(), &webvpn).unwrap();
        assert!(mapped.as_str().starts_with("https://webvpn.tsinghua.edu.cn/http-8080/"));
        assert!(mapped.as_str().contains("/pdfReport/login?ticket=abc"));

        let archive = validate_webview_entry_url("http://dagdzkf.tsinghua.edu.cn/site/index");
        assert!(archive.is_ok());

        // Arbitrary IP or arbitrary HTTP host must remain rejected.
        assert!(validate_webview_entry_url("http://166.111.5.254:8080/admin").is_err());
        assert!(validate_webview_entry_url("http://166.111.4.100/").is_err());
        assert!(validate_webview_entry_url("http://info.tsinghua.edu.cn/").is_err());
    }

    #[test]
    fn is_identity_or_login_url_detects_auth_2fa_and_webvpn_login() {
        assert!(is_identity_or_login_url(
            &Url::parse("https://id.tsinghua.edu.cn/do/off/ui/auth/login/form/abc/0").unwrap()
        ));
        assert!(is_identity_or_login_url(
            &Url::parse("https://id.tsinghua.edu.cn/do/off/ui/auth/doubleauth/index").unwrap()
        ));
        assert!(is_identity_or_login_url(
            &Url::parse("https://webvpn.tsinghua.edu.cn/login").unwrap()
        ));
        assert!(!is_identity_or_login_url(
            &Url::parse("https://93001.tsinghua.edu.cn/").unwrap()
        ));
        assert!(!is_identity_or_login_url(
            &Url::parse("https://id.tsinghua.edu.cn/do/off/ui/pwd/change").unwrap()
        ));
    }

    #[test]
    fn canonical_roaming_yyfwid_maps_known_ticketed_direct_portals() {
        let pay = Url::parse("https://xfzsf.tsinghua.edu.cn/").unwrap();
        assert_eq!(
            canonical_roaming_yyfwid_for_direct_url(&pay),
            Some("FF64DE15F6E17E49236E60789BD789E2")
        );
        let sports = Url::parse("https://50.tsinghua.edu.cn/").unwrap();
        assert_eq!(
            canonical_roaming_yyfwid_for_direct_url(&sports),
            Some("5539ECF8CD815C7D3F5A8EE0A2D72441")
        );
        let repair = Url::parse("https://93001.tsinghua.edu.cn/").unwrap();
        assert_eq!(canonical_roaming_yyfwid_for_direct_url(&repair), None);
        let repair_submit = Url::parse("https://93001.tsinghua.edu.cn/#/repair/submit").unwrap();
        assert_eq!(
            canonical_roaming_yyfwid_for_direct_url(&repair_submit),
            Some("4AC7B911EE3330B25E87E355A83F3EAD")
        );
        let dining = Url::parse("https://93001.tsinghua.edu.cn/#/restaurant/index").unwrap();
        assert_eq!(
            canonical_roaming_yyfwid_for_direct_url(&dining),
            Some("DCD747B37D4A0D9A077278E9AB98EC56")
        );
    }

    #[test]
    fn one_time_ticket_and_html_redirect_helpers_work_for_93001_handoff() {
        let ticketed =
            Url::parse("https://93001.tsinghua.edu.cn/?ticket=ST-123456-abc").unwrap();
        assert!(url_has_one_time_sso_ticket(&ticketed));
        assert!(is_spa_ticket_handoff_host(&ticketed));

        let id_with_ticket =
            Url::parse("https://id.tsinghua.edu.cn/do/off/ui/auth/login/form?ticket=abc").unwrap();
        assert!(!url_has_one_time_sso_ticket(&id_with_ticket));

        let webvpn_id = Url::parse(
            "https://webvpn.tsinghua.edu.cn/https/77726476706e69737468656265737421f9f3/do/off/ui/auth/doubleauth/index",
        )
        .unwrap();
        assert!(is_identity_or_login_url(&webvpn_id));

        let mut target = ticketed.clone();
        let original = Url::parse("https://93001.tsinghua.edu.cn/#/repair/submit").unwrap();
        preserve_url_fragment(&mut target, &original);
        assert_eq!(target.fragment(), Some("/repair/submit"));

        let base = Url::parse("https://93001.tsinghua.edu.cn/").unwrap();
        let meta_html = r#"<html><head><meta http-equiv="refresh" content="0;url=https://id.tsinghua.edu.cn/do/off/ui/auth/login/form/abc/0?foo=1&amp;bar=2"></head></html>"#;
        assert_eq!(
            extract_html_redirect_url(&base, meta_html)
                .unwrap()
                .as_str(),
            "https://id.tsinghua.edu.cn/do/off/ui/auth/login/form/abc/0?foo=1&bar=2"
        );

        let js_html = r#"<script>window.location.replace("https://93001.tsinghua.edu.cn/?ticket=ST-999");</script>"#;
        assert_eq!(
            extract_html_redirect_url(&base, js_html).unwrap().as_str(),
            "https://93001.tsinghua.edu.cn/?ticket=ST-999"
        );
    }

    #[test]
    fn yuketang_webview_handoff_isolates_yuketang_cookies_from_tsinghua_sso() {
        use reqwest::cookie::CookieStore as _;
        let add = |jar: &CampusCookieStore, raw_url: &str, raw_cookie: &str| {
            let url = Url::parse(raw_url).unwrap();
            let hv = reqwest::header::HeaderValue::from_str(raw_cookie).unwrap();
            let mut iter = std::iter::once(&hv);
            jar.set_cookies(&mut iter, &url);
        };
        let jar = CampusCookieStore::default();
        add(
            &jar,
            "https://pro.yuketang.cn/",
            "sessionid=ykt_sess_123; Domain=pro.yuketang.cn; Path=/; Secure; HttpOnly",
        );
        add(
            &jar,
            "https://pro.yuketang.cn/",
            "csrftoken=ykt_csrf_456; Domain=.yuketang.cn; Path=/; Secure",
        );
        add(
            &jar,
            "https://id.tsinghua.edu.cn/",
            "JSESSIONID=thu_sso_secret; Domain=id.tsinghua.edu.cn; Path=/; Secure",
        );
        add(
            &jar,
            "https://webvpn.tsinghua.edu.cn/",
            "wengine_vpn_ticketwebvpn_tsinghua_edu_cn=vpn_secret; Domain=webvpn.tsinghua.edu.cn; Path=/; Secure",
        );

        let handoff = build_webview_session_handoff(
            &jar,
            "https://pro.yuketang.cn/v2/web/index",
            true,
        )
        .expect("pro.yuketang.cn should be allowlisted");
        assert_eq!(handoff.target_url, "https://pro.yuketang.cn/v2/web/index");
        assert!(handoff.authenticated);
        let names: Vec<&str> = handoff.cookies.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"sessionid"), "missing sessionid: {names:?}");
        assert!(names.contains(&"csrftoken"), "missing csrftoken: {names:?}");
        assert!(!names.contains(&"JSESSIONID"), "must not leak Tsinghua SSO cookie");
        assert!(
            !names.iter().any(|n| n.starts_with("wengine_vpn_ticket")),
            "must not leak WebVPN cookie"
        );
        assert!(cookies_have_yuketang_session(&handoff.cookies));
    }

    #[test]
    fn webvpn_failure_and_direct_public_campus_host_helpers_classify_accurately() {
        let webvpn = Url::parse("https://webvpn.tsinghua.edu.cn/").unwrap();
        let failed = Url::parse("https://webvpn.tsinghua.edu.cn/wengine-vpn/failed").unwrap();
        let failed_q =
            Url::parse("https://webvpn.tsinghua.edu.cn/wengine-vpn/failed?code=403").unwrap();
        let err_page = Url::parse("https://webvpn.tsinghua.edu.cn/wengine-vpn/error/502").unwrap();
        let cookie_ep = Url::parse("https://webvpn.tsinghua.edu.cn/wengine-vpn/cookie").unwrap();
        let login_ep = Url::parse("https://webvpn.tsinghua.edu.cn/login").unwrap();
        let mapped_ok = Url::parse(&format!(
            "https://webvpn.tsinghua.edu.cn/https/{LEARN_WEBVPN_MAPPING}/"
        ))
        .unwrap();

        assert!(is_webvpn_failure_url(&failed, &webvpn));
        assert!(is_webvpn_failure_url(&failed_q, &webvpn));
        assert!(is_webvpn_failure_url(&err_page, &webvpn));
        assert!(!is_webvpn_failure_url(&cookie_ep, &webvpn));
        assert!(!is_webvpn_failure_url(&login_ep, &webvpn));
        assert!(!is_webvpn_failure_url(&mapped_ok, &webvpn));

        let local_vpn = Url::parse("http://127.0.0.1:41234/").unwrap();
        let local_failed = Url::parse("http://127.0.0.1:41234/wengine-vpn/failed").unwrap();
        let other_local = Url::parse("http://127.0.0.1:41235/wengine-vpn/failed").unwrap();
        assert!(is_webvpn_failure_url(&local_failed, &local_vpn));
        assert!(!is_webvpn_failure_url(&other_local, &local_vpn));

        let hall_event =
            Url::parse("https://www.hall.tsinghua.edu.cn/info/pwzx_hdap/5684").unwrap();
        let hall_root = Url::parse("https://hall.tsinghua.edu.cn/").unwrap();
        let hall_http =
            Url::parse("http://www.hall.tsinghua.edu.cn/info/pwzx_hdap/5684").unwrap();
        let learn_home = Url::parse("https://learn.tsinghua.edu.cn/").unwrap();
        let evil_hall = Url::parse("https://evilhall.tsinghua.edu.cn/").unwrap();
        assert!(is_direct_public_campus_webview_host(&hall_event));
        assert!(is_direct_public_campus_webview_host(&hall_root));
        assert!(!is_direct_public_campus_webview_host(&hall_http));
        assert!(!is_direct_public_campus_webview_host(&learn_home));
        assert!(!is_direct_public_campus_webview_host(&evil_hall));
    }

    #[test]
    fn direct_hall_webview_handoff_keeps_sso_and_drops_unrelated_webvpn_mapping_cookies() {
        let jar = CampusCookieStore::default();
        let id_url = Url::parse("https://id.tsinghua.edu.cn/").unwrap();
        jar.add_cookie_str("SESSION=sso-token; Path=/; Secure; HttpOnly", &id_url);
        let webvpn_root = Url::parse("https://webvpn.tsinghua.edu.cn/").unwrap();
        jar.add_cookie_str(
            "wengine_vpn_ticketwebvpn_tsinghua_edu_cn=vpn-master; Path=/; Secure; HttpOnly",
            &webvpn_root,
        );
        let learn_base = Url::parse(&format!(
            "https://webvpn.tsinghua.edu.cn/https/{LEARN_WEBVPN_MAPPING}/"
        ))
        .unwrap();
        jar.add_cookie_str(
            &format!("LEARN_SID=learn-only; Path=/https/{LEARN_WEBVPN_MAPPING}/; Secure"),
            &learn_base,
        );

        let handoff = build_webview_session_handoff(
            &jar,
            "https://www.hall.tsinghua.edu.cn/info/pwzx_hdap/5684",
            true,
        )
        .expect("hall direct URL should be allowlisted");
        assert_eq!(
            handoff.target_url,
            "https://www.hall.tsinghua.edu.cn/info/pwzx_hdap/5684"
        );
        assert!(handoff.authenticated);
        let names: Vec<&str> = handoff.cookies.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"SESSION"));
        assert!(names.contains(&"wengine_vpn_ticketwebvpn_tsinghua_edu_cn"));
        assert!(
            !names.contains(&"LEARN_SID"),
            "direct host handoff must not export unrelated WebVPN mapping cookies: {names:?}"
        );
    }
}
