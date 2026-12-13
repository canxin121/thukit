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
const IDENTITY_ORIGIN: &str = "https://id.tsinghua.edu.cn/";
const WEBVPN_ORIGIN: &str = "https://webvpn.tsinghua.edu.cn/";

/// One non-expired HTTP cookie handed off to a domain-allowlisted WebView.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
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

    if !host_is_allowed_tsinghua_domain(host) {
        return Err(String::from("WebView 仅允许访问 tsinghua.edu.cn 域内页面"));
    }

    Ok(url)
}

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
/// - `webvpn.tsinghua.edu.cn` (WebVPN gateway cookies, if any)
/// - the validated `target_url` host and its parent `.tsinghua.edu.cn` domain
///
/// Never includes expired cookies, third-party cookies, or plaintext password cookies.
pub fn extract_webview_cookies(
    jar: &CampusCookieStore,
    target_url: &Url,
) -> Result<Vec<WebViewCookieDto>, String> {
    let validated_target = validate_webview_target_url(target_url.as_str())?;
    let identity_url = Url::parse(IDENTITY_ORIGIN).expect("static identity origin");
    let webvpn_url = Url::parse(WEBVPN_ORIGIN).expect("static webvpn origin");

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
            if !host_is_allowed_tsinghua_domain(normalized_domain) {
                continue;
            }

            let matches_scope = cookie.domain.matches(&identity_url)
                || cookie.domain.matches(&webvpn_url)
                || cookie.domain.matches(&validated_target);
            if !matches_scope {
                continue;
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
                path: cookie.path.as_ref().to_owned(),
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
    let target_url = validate_webview_target_url(raw_target_url)?;
    let cookies = extract_webview_cookies(jar, &target_url)?;
    let note = if !authenticated {
        Some(String::from("统一身份认证会话尚未建立，WebView 可能需要重新登录"))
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
            "https://cab.hs.lib.tsinghua.edu.cn/",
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
}
