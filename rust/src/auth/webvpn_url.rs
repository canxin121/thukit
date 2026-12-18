//! URL resolution for campus services reached through a WebVPN mapping.
//!
//! Url::join treats a route beginning with '/' as an origin absolute path.
//! That is correct for a normal origin, but it silently removes the
//! `/https/<mapping>/` or `/http/<mapping>/` prefix used by Tsinghua WebVPN.
//! Keep this small helper at the request boundary so every adapter applies the
//! same path and origin policy.

use reqwest::Url;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum WebVpnUrlError {
    #[error("base URL must use http(s), have a host, and contain no userinfo, query, or fragment")]
    InvalidBase,

    #[error(
        "endpoint route must be an absolute path without query, fragment, whitespace, or traversal"
    )]
    InvalidRoute,

    #[error("endpoint must stay on the configured origin")]
    OriginMismatch,

    #[error("endpoint must stay inside the configured WebVPN mapping")]
    MappingEscape,
}

/// Resolves a route while retaining a trailing base path such as
/// /https/<mapping>/. Normal origin bases keep the usual Url::join behaviour
/// for backwards-compatible origin-only clients.
pub(crate) fn resolve_endpoint(base: &Url, route: &str) -> Result<Url, WebVpnUrlError> {
    validate_base(base)?;
    validate_route(route)?;

    let endpoint = if let Some(prefix) = base_path_prefix(base) {
        let mut endpoint = base.clone();
        endpoint.set_path(&format!("{prefix}{route}"));
        endpoint
    } else {
        base.join(route).map_err(|_| WebVpnUrlError::InvalidRoute)?
    };

    if !endpoint_is_allowed(base, &endpoint) {
        return Err(if same_origin(base, &endpoint) {
            WebVpnUrlError::MappingEscape
        } else {
            WebVpnUrlError::OriginMismatch
        });
    }
    Ok(endpoint)
}

/// Resolves either a route or an absolute URL and applies the same mapping
/// boundary. Absolute URLs are useful for profiled legacy responses, but they
/// can never switch to another origin or another WebVPN mapping.
pub(crate) fn resolve_endpoint_or_absolute(
    base: &Url,
    route_or_url: &str,
) -> Result<Url, WebVpnUrlError> {
    if let Ok(candidate) = Url::parse(route_or_url) {
        validate_base(base)?;
        if !endpoint_is_allowed(base, &candidate) {
            return Err(if !same_origin(base, &candidate) {
                WebVpnUrlError::OriginMismatch
            } else {
                WebVpnUrlError::MappingEscape
            });
        }
        return Ok(candidate);
    }
    resolve_endpoint(base, route_or_url)
}

/// Compares the URL authority used for a campus request. Fragments and
/// userinfo are never accepted at a request boundary.
pub(crate) fn same_origin(base: &Url, candidate: &Url) -> bool {
    base.scheme() == candidate.scheme()
        && base.host_str() == candidate.host_str()
        && base.port_or_known_default() == candidate.port_or_known_default()
        && candidate.username().is_empty()
        && candidate.password().is_none()
        && candidate.fragment().is_none()
}

/// Returns whether candidate remains inside the base path when the base has an
/// explicit directory prefix. The comparison is segment-boundary aware, so
/// /https/map-two/... cannot satisfy /https/map/.
pub(crate) fn path_is_within_base(base: &Url, candidate: &Url) -> bool {
    let Some(prefix) = base_path_prefix(base) else {
        return true;
    };
    let candidate_path = candidate.path();
    candidate_path == prefix || candidate_path.starts_with(&format!("{prefix}/"))
}

/// Returns whether a candidate is safe for a request made against base.
pub(crate) fn endpoint_is_allowed(base: &Url, candidate: &Url) -> bool {
    same_origin(base, candidate) && path_is_within_base(base, candidate)
}

/// Validate the fully decoded path before an automatic HTTP redirect is
/// dispatched. The WebVPN gateway can decode separators and nested escapes;
/// comparing only the raw cipher-host prefix misses encoded dot traversal.
/// The caller separately validates the URL origin and the observed mapping.
pub(crate) fn redirect_path_stays_in_mapping(
    candidate: &Url,
    protocol: &str,
    mapping: &str,
) -> bool {
    let mut path = candidate.path().to_owned();
    while path.contains('%') {
        let Some(decoded) = percent_decode(&path) else {
            return false;
        };
        if decoded == path {
            return false;
        }
        path = decoded;
    }
    if path.contains('\\') || path.chars().any(char::is_control) {
        return false;
    }
    let mut normalized = candidate.clone();
    normalized.set_path(&path);
    let prefix = format!("/{protocol}/{mapping}");
    normalized.path() == prefix || normalized.path().starts_with(&format!("{prefix}/"))
}

/// Validates a completed WebVPN handoff URL when its mapping is discovered from
/// the URL itself. This is for identity navigation only; business reads still
/// use their fixed mapping. Decode every path layer, reject traversal segments,
/// then prove the path retains the discovered mapping prefix.
pub(crate) fn safe_discovered_mapping_path(candidate: &Url, protocol: &str, mapping: &str) -> bool {
    if !matches!(protocol, "http" | "https" | "http-80" | "https-443")
        || mapping.is_empty()
        || mapping.len() > 512
        || !mapping.starts_with("77726476706e69737468656265737421")
        || !mapping.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return false;
    }
    let Some(path) = decoded_webvpn_navigation_path(candidate.path()) else {
        return false;
    };
    let prefix = format!("/{protocol}/{mapping}");
    path == prefix || path.starts_with(&format!("{prefix}/"))
}

/// Returns a path after validating and decoding every percent-encoding layer.
/// Dot segments, controls, backslashes, malformed escapes, and oversized paths
/// are rejected before a caller can use the decoded path for routing.
pub(crate) fn decoded_webvpn_navigation_path(path: &str) -> Option<String> {
    if path.len() > 2048 || path.contains(['\\', '\r', '\n']) {
        return None;
    }
    let mut decoded = path.to_owned();
    while decoded.contains('%') {
        let next = percent_decode(&decoded)?;
        if next == decoded || next.len() > 4096 {
            return None;
        }
        decoded = next;
    }
    if decoded.contains('\\')
        || decoded.chars().any(char::is_control)
        || decoded
            .split('/')
            .any(|segment| matches!(segment, "." | ".."))
    {
        return None;
    }
    Some(decoded)
}

pub(crate) fn safe_webvpn_navigation_path(path: &str) -> bool {
    decoded_webvpn_navigation_path(path).is_some()
}

/// Allows a bounded WebVPN GET navigation path while excluding common route
/// names that mutate data or end the current session when invoked by GET.
pub(crate) fn safe_webvpn_readonly_navigation_path(path: &str) -> bool {
    let Some(path) = decoded_webvpn_navigation_path(path) else {
        return false;
    };
    !path.split('/').any(|segment| {
        matches!(
            segment.to_ascii_lowercase().as_str(),
            "logout"
                | "logoff"
                | "signout"
                | "delete"
                | "remove"
                | "cancel"
                | "create"
                | "submit"
                | "save"
                | "update"
                | "payment"
                | "pay"
                | "book"
                | "booking"
                | "reserve"
                | "trust"
                | "send"
                | "verify"
                | "register"
                | "enroll"
                | "activate"
                | "reset"
                | "edit"
                | "check"
                | "checksingle"
        )
    })
}

/// Discovers a WebVPN wrapper prefix after decoding its path separators.
/// The returned protocol and opaque mapping token still need validation by
/// [`safe_discovered_mapping_path`] before the URL can be fetched.
pub(crate) fn discovered_mapping_scope(candidate: &Url) -> Option<(String, String)> {
    let mut path = candidate.path().to_owned();
    while path.contains('%') {
        let decoded = percent_decode(&path)?;
        if decoded == path || decoded.len() > 4096 {
            return None;
        }
        path = decoded;
    }
    if path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|segment| matches!(segment, "." | ".."))
    {
        return None;
    }
    let (protocol, tail) = path.strip_prefix('/')?.split_once('/')?;
    let (scheme, port) = protocol.split_once('-').unwrap_or((protocol, ""));
    if !matches!(scheme, "http" | "https")
        || (!port.is_empty() && !port.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    const PREFIX: &str = "77726476706e69737468656265737421";
    if !tail.starts_with(PREFIX) {
        return None;
    }
    let end = tail
        .find(|character: char| !character.is_ascii_hexdigit())
        .unwrap_or(tail.len());
    Some((protocol.to_owned(), tail[..end].to_owned()))
}

/// Accepts the exact Identity callback path after bounded percent decoding.
/// Encoded traversal, malformed escapes, controls, and every other path stay
/// outside this narrow WebVPN navigation exception.
pub(crate) fn safe_identity_callback_path(path: &str) -> bool {
    let Some(decoded) = decoded_webvpn_navigation_path(path) else {
        return false;
    };
    matches!(
        decoded.as_str(),
        "/do/off/ui/auth/login/redirect2Jsp" | "/do/off/ui/auth/login/redirect2Jsp/"
    )
}

fn validate_base(base: &Url) -> Result<(), WebVpnUrlError> {
    if !matches!(base.scheme(), "http" | "https")
        || base.host_str().is_none()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
        || base.path().contains('\\')
        || base
            .path()
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        || unsafe_encoded_path(base.path())
    {
        return Err(WebVpnUrlError::InvalidBase);
    }
    Ok(())
}

fn validate_route(route: &str) -> Result<(), WebVpnUrlError> {
    if route.trim().is_empty()
        || !route.starts_with('/')
        || route.starts_with("//")
        || route.contains(['?', '#', '\\'])
        || route
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        || route
            .split('/')
            .any(|segment| matches!(segment, "." | ".."))
        || invalid_percent_encoding(route)
        || unsafe_encoded_path(route)
    {
        return Err(WebVpnUrlError::InvalidRoute);
    }
    Ok(())
}

fn base_path_prefix(base: &Url) -> Option<&str> {
    let path = base.path();
    if path.is_empty() || path == "/" || !path.ends_with('/') {
        return None;
    }
    Some(path.trim_end_matches('/'))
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

fn unsafe_encoded_path(value: &str) -> bool {
    let mut current = value.to_owned();
    loop {
        if invalid_percent_encoding(&current) {
            return true;
        }
        let bytes = current.as_bytes();
        if bytes.windows(3).any(|window| {
            window[0] == b'%'
                && hex_value(window[1])
                    .zip(hex_value(window[2]))
                    .is_some_and(|(high, low)| {
                        matches!((high << 4) | low, b'.' | b'/' | b'\\' | 0x00..=0x1f | 0x7f)
                    })
        }) {
            return true;
        }
        if !current.contains('%') {
            return false;
        }
        let Some(decoded) = percent_decode(&current) else {
            return true;
        };
        if decoded == current {
            return false;
        }
        current = decoded;
    }
}

pub(crate) fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        let high = hex_value(*bytes.get(index + 1)?)?;
        let low = hex_value(*bytes.get(index + 2)?)?;
        decoded.push((high << 4) | low);
        index += 3;
    }
    String::from_utf8(decoded).ok()
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}
