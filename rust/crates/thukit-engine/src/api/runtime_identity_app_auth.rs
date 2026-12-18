//! Identity recovery for fixed, reference-pinned read applications.
//!
//! The public client uses Identity login routes for Reserves and library
//! booking history. These are separate from INFO's `yyfwid` roaming endpoint.
//! This module keeps the route, account check, one-shot credential POST and
//! resulting WebVPN mapping bound to the caller's existing Runtime.

use super::*;

const MAX_HANDOFF_HOPS: usize = 8;
const CAB_IDENTITY_LOGIN_PREFIX: &str = "/do/off/ui/auth/login/form/";
const CAB_IDENTITY_AUTH_PREFIX: &str = "/do/off/ui/auth/";
const CAB_SERVICE_HOST: &str = "cab.lib.tsinghua.edu.cn";

pub(super) fn mapping_base(target: ServiceSecondFactorTarget) -> Option<Url> {
    let value = match target {
        ServiceSecondFactorTarget::Reserves => RESERVES_WEBVPN_BASE_URL,
        ServiceSecondFactorTarget::LibraryBooking => LIBRARY_WEBVPN_BASE_URL,
        ServiceSecondFactorTarget::LibraryRoom => LIBRARY_ROOM_WEBVPN_BASE_URL,
        _ => return None,
    };
    Url::parse(value).ok()
}

fn login_payload(target: ServiceSecondFactorTarget) -> Option<&'static str> {
    match target {
        ServiceSecondFactorTarget::Reserves => Some(RESERVES_IDENTITY_PAYLOAD),
        ServiceSecondFactorTarget::LibraryBooking => Some(LIBRARY_BOOKING_IDENTITY_PAYLOAD),
        // CAB chooses its Identity payload from `/ic-web/auth/address`; its
        // route is handled only after that response has been validated.
        ServiceSecondFactorTarget::LibraryRoom => None,
        _ => None,
    }
}

fn service_stage(target: ServiceSecondFactorTarget) -> Option<(&'static str, &'static str)> {
    match target {
        ServiceSecondFactorTarget::Reserves => Some(("reserves", "reserves_handoff")),
        ServiceSecondFactorTarget::LibraryBooking => Some(("library", "library_booking_handoff")),
        ServiceSecondFactorTarget::LibraryRoom => Some(("library_room", "library_room_handoff")),
        _ => None,
    }
}


fn pinned_campus_origins_for_mapping(mapping: &Url) -> Vec<Url> {
    let mut origins = Vec::new();
    let path = mapping.path();
    let hosts: &[&str] = if path.starts_with("/http/77726476706e69737468656265737421e2f2529935266d43300480aed641303c455d43259619a3eaf6eebb99") {
        &["http://reserves.lib.tsinghua.edu.cn", "https://reserves.lib.tsinghua.edu.cn"]
    } else if path.starts_with("/https/77726476706e69737468656265737421f3f643d22b396a1e6a1b80a29f5d363409e413829737d1") {
        &["https://cab.lib.tsinghua.edu.cn", "http://cab.lib.tsinghua.edu.cn"]
    } else if path.starts_with("/https/77726476706e69737468656265737421e3f24088693c6152301c9aa596522b204c02212b859d0a19") {
        &["http://seat.lib.tsinghua.edu.cn", "https://seat.lib.tsinghua.edu.cn"]
    } else {
        &[]
    };
    for raw in hosts {
        if let Ok(url) = Url::parse(raw) {
            origins.push(url);
        }
    }
    origins
}

fn rebase_campus_callback_to_mapping(candidate: &Url, mapping: &Url) -> Option<Url> {
    let allowed = pinned_campus_origins_for_mapping(mapping);
    if !allowed.iter().any(|origin| same_origin(candidate, origin)) {
        return None;
    }
    if !candidate.username().is_empty()
        || candidate.password().is_some()
        || candidate.fragment().is_some()
        || candidate.path().len() > 2048
        || candidate.path().contains(['\\', '\r', '\n'])
        || candidate
            .query()
            .is_some_and(|q| q.len() > 8192 || q.contains(['\r', '\n']))
    {
        return None;
    }
    let mut target = mapping.clone();
    target.set_path(&format!(
        "{}{}",
        mapping.path().trim_end_matches('/'),
        candidate.path()
    ));
    target.set_query(candidate.query());
    mapped_target_url(&target, mapping).then_some(target)
}

fn response_candidate(
    client: &IdentityClient,
    mapping: &Url,
    final_url: &Url,
    status: reqwest::StatusCode,
    redirect_location: Option<&Url>,
    body: &str,
    config: &WebVpnIdentityConfig,
) -> Option<Url> {
    if status.is_success() && mapped_target_url(final_url, mapping) {
        return Some(final_url.clone());
    }
    if let Some(location) = redirect_location {
        if let Some(rebased) = rebase_campus_callback_to_mapping(location, mapping) {
            return Some(rebased);
        }
        let is_webvpn_other_navigation = webvpn_other_navigation_url_allowed(location, config);
        if accepted_specific_target_url(location, client, mapping, config)
            || (same_origin(final_url, config.webvpn_origin()) && is_webvpn_other_navigation)
        {
            return Some(location.clone());
        }
    }
    if !status.is_success() {
        return None;
    }

    let evidence = client.parse_login_page(body);
    if evidence.failure.is_some()
        || evidence.has_login_form
        || evidence.second_factor_marker.is_some()
        || client.service_check_single_action(final_url, body).is_some()
    {
        return None;
    }
    let identity_origin = client.config().base_url.clone();
    if let Some(found) = [
        identity_origin,
        config.oauth_origin().clone(),
        config.webvpn_origin().clone(),
    ]
    .iter()
    .find_map(|origin| {
        client
            .first_static_redirect_url_for_origin(final_url, body, origin)
            .filter(|candidate| {
                accepted_specific_target_url(candidate, client, mapping, config)
                    || (same_origin(final_url, config.webvpn_origin())
                        && webvpn_other_navigation_url_allowed(candidate, config))
            })
    }) {
        return Some(found);
    }
    pinned_campus_origins_for_mapping(mapping)
        .iter()
        .find_map(|origin| {
            client
                .first_static_redirect_url_for_origin(final_url, body, origin)
                .and_then(|candidate| rebase_campus_callback_to_mapping(&candidate, mapping))
        })
}

fn accepted_target_url(
    url: &Url,
    client: &IdentityClient,
    mapping: &Url,
    config: &WebVpnIdentityConfig,
) -> bool {
    accepted_specific_target_url(url, client, mapping, config)
        || webvpn_other_navigation_url_allowed(url, config)
}

fn accepted_specific_target_url(
    url: &Url,
    client: &IdentityClient,
    mapping: &Url,
    config: &WebVpnIdentityConfig,
) -> bool {
    mapped_target_url(url, mapping)
        || webvpn_shell_url_allowed(url, config)
        || webvpn_identity_callback_url_allowed(url, config)
        || cab_discovered_webvpn_url_allowed(url, config)
        || client.is_safe_handoff_redirect(url.as_str())
}

fn webvpn_navigation_components_safe(url: &Url, config: &WebVpnIdentityConfig) -> bool {
    same_origin(url, config.webvpn_origin())
        && url.path().len() <= 2048
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url
            .query()
            .is_none_or(|query| query.len() <= 8192 && safe_cab_login_query(query))
}

fn webvpn_shell_url_allowed(url: &Url, config: &WebVpnIdentityConfig) -> bool {
    webvpn_navigation_components_safe(url, config)
        && matches!(url.path(), "/" | "/login" | "/login/")
}

fn webvpn_identity_callback_url_allowed(url: &Url, config: &WebVpnIdentityConfig) -> bool {
    webvpn_navigation_components_safe(url, config)
        && crate::webvpn_url::safe_identity_callback_path(url.path())
}

fn webvpn_other_navigation_url_allowed(url: &Url, config: &WebVpnIdentityConfig) -> bool {
    if !webvpn_navigation_components_safe(url, config)
        || !crate::webvpn_url::safe_webvpn_readonly_navigation_path(url.path())
        || webvpn_shell_url_allowed(url, config)
        || webvpn_identity_callback_url_allowed(url, config)
        || cab_discovered_webvpn_url_allowed(url, config)
    {
        return false;
    }
    true
}

fn mapped_target_url(url: &Url, mapping: &Url) -> bool {
    same_origin(url, mapping)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.path().starts_with(mapping.path())
        && url.path().len() <= 2048
        && !url.path().contains(['\\', '\r', '\n'])
        && url
            .query()
            .is_none_or(|query| query.len() <= 8192 && !query.contains(['\r', '\n']))
}

pub(super) fn selected_handoff(
    client: &IdentityClient,
    response: &crate::identity_execution::IdentityHttpResponse,
    mapping: Url,
    config: &WebVpnIdentityConfig,
) -> Option<Url> {
    let candidate = response_candidate(
        client,
        &mapping,
        &response.final_url,
        response.status,
        response.redirect_location.as_ref(),
        response.body(),
        config,
    )
    .filter(|candidate| accepted_target_url(candidate, client, &mapping, config))?;

    // The pinned reference's `roam()` passes an Identity-selected destination
    // through `getWebVPNUrl()`, which sends it to OAuth's fixed lbredirect
    // broker before the service handoff. Preserve that ordering: following an
    // Identity callback directly can return 405 even though the reference
    // callback succeeds through the broker.
    reference_identity_handoff_url(&candidate, client, &mapping, config)
}

fn reference_identity_handoff_url(
    candidate: &Url,
    client: &IdentityClient,
    mapping: &Url,
    config: &WebVpnIdentityConfig,
) -> Option<Url> {
    if !accepted_target_url(candidate, client, mapping, config) {
        return None;
    }
    if !same_origin(candidate, &client.config().base_url) {
        return Some(candidate.clone());
    }

    let mut broker = config.oauth_origin().clone();
    broker.set_path("/lb-auth/lbredirect");
    broker.set_query(None);
    let uri = match candidate.query() {
        Some(query) => format!("{}?{query}", candidate.path()),
        None => candidate.path().to_owned(),
    };
    let safe_uri = uri.replace('&', "%26");
    broker.set_query(Some(&format!(
        "scheme={}&host={}&port={}&uri={safe_uri}",
        candidate.scheme(),
        candidate.host_str()?,
        candidate.port_or_known_default()?,
    )));
    accepted_target_url(&broker, client, mapping, config).then_some(broker)
}

pub(super) fn confirm_business_read(
    runtime: &mut CampusRuntime,
    target: ServiceSecondFactorTarget,
) {
    runtime.recovery.target_handoffs.remove(&target);
    runtime.recovery.target_credentials.remove(&target);
}

fn cab_auth_address_target(raw: &str, mapping: &Url, client: &IdentityClient) -> Option<Url> {
    if raw.len() > 4096 || raw.chars().any(char::is_control) || !safe_cab_raw_url_path(raw) {
        return None;
    }
    let source = Url::parse(raw).ok()?;
    if !source.username().is_empty() || source.password().is_some() || source.fragment().is_some() {
        return None;
    }
    // `getRedirectUrl` in the reference accepts an authAddress that already
    // points at Identity, as well as one that must be rebased through the CAB
    // WebVPN mapping. Keep direct routes on the configured Identity origin;
    // login forms need a validated app id, and earlier redirects stay within
    // the bounded Identity auth path below.
    if cab_identity_payload(&source, client, mapping).is_some() {
        return Some(source);
    }
    if cab_identity_auth_route_url_allowed(&source, client) {
        return Some(source);
    }
    if same_origin(&source, mapping) {
        if !mapped_target_url(&source, mapping)
            || !safe_cab_service_path(source.path())
            || source
                .query()
                .is_some_and(|query| !safe_cab_login_query(query))
        {
            return None;
        }
        return Some(source);
    }
    if source.scheme() != "https"
        || source.host_str() != Some(CAB_SERVICE_HOST)
        || source.port().is_some()
        || !safe_cab_service_path(source.path())
        || source
            .query()
            .is_some_and(|query| !safe_cab_login_query(query))
    {
        return None;
    }

    // The pinned reference replaces the exact CAB host with its fixed
    // WebVPN mapping before following this server-selected auth address. Keep
    // that behavior while rejecting path escapes and malformed URL parts.
    let mut target = mapping.clone();
    target.set_path(&format!(
        "{}{}",
        mapping.path().trim_end_matches('/'),
        source.path()
    ));
    target.set_query(source.query());
    target.set_fragment(None);
    mapped_target_url(&target, mapping).then_some(target)
}

fn cab_identity_payload(url: &Url, client: &IdentityClient, mapping: &Url) -> Option<String> {
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url
            .query()
            .is_some_and(|query| !safe_cab_login_query(query))
    {
        return None;
    }
    let identity_origin = &client.config().base_url;
    let path = if same_origin(url, identity_origin) {
        url.path().to_owned()
    } else if same_origin(url, mapping) && url.path().starts_with(mapping.path()) {
        let relative = url.path().strip_prefix(mapping.path())?;
        format!("/{relative}")
    } else {
        return None;
    };
    let route_payload = path.strip_prefix(CAB_IDENTITY_LOGIN_PREFIX)?;
    // Identity's public login forms use either `/form/{appId}` or
    // `/form/{appId}/0`. Preserve the suffix when fetching the login page;
    // credential submission is still bound to the validated app id alone.
    let app_id = route_payload.strip_suffix("/0").unwrap_or(route_payload);
    if !(8..=128).contains(&app_id.len())
        || !app_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    Some(match url.query() {
        Some(query) => format!("{route_payload}?{query}"),
        None => route_payload.to_owned(),
    })
}

fn cab_identity_auth_route_url_allowed(url: &Url, client: &IdentityClient) -> bool {
    if !same_origin(url, &client.config().base_url)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !safe_cab_identity_auth_path(url.path())
        || url
            .query()
            .is_some_and(|query| !safe_cab_login_query(query))
    {
        return false;
    }
    // A malformed form URL must never fall through and become a generic GET
    // just because its parent path is under Identity's auth namespace.
    !url.path().starts_with(CAB_IDENTITY_LOGIN_PREFIX)
}

fn safe_cab_identity_auth_path(path: &str) -> bool {
    path.starts_with(CAB_IDENTITY_AUTH_PREFIX) && safe_cab_service_path(path)
}

fn safe_cab_raw_url_path(raw: &str) -> bool {
    let Some((_, authority_and_path)) = raw.split_once("://") else {
        return false;
    };
    let first_boundary = authority_and_path
        .char_indices()
        .find(|(_, character)| matches!(character, '/' | '?' | '#'));
    let path = match first_boundary {
        Some((index, '/')) => authority_and_path[index..]
            .split(['?', '#'])
            .next()
            .unwrap_or("/"),
        Some((_, '?' | '#')) | None => "/",
        _ => return false,
    };
    safe_cab_service_path(path)
}

fn safe_cab_service_path(path: &str) -> bool {
    if !path.starts_with('/') || path.len() > 2048 || path.contains(['\\', '\r', '\n']) {
        return false;
    }
    let bytes = path.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            index += 1;
            continue;
        }
        if index + 2 >= bytes.len()
            || !bytes[index + 1].is_ascii_hexdigit()
            || !bytes[index + 2].is_ascii_hexdigit()
        {
            return false;
        }
        let high = cab_hex_value(bytes[index + 1]).expect("validated hexadecimal digit");
        let low = cab_hex_value(bytes[index + 2]).expect("validated hexadecimal digit");
        if matches!((high << 4) | low, b'.' | b'/' | b'\\' | 0x00..=0x1f | 0x7f) {
            return false;
        }
        index += 3;
    }
    true
}

fn cab_hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn safe_cab_login_query(query: &str) -> bool {
    if query.is_empty()
        || query.len() > 8192
        || query.chars().any(char::is_control)
        || query.contains('\\')
    {
        return false;
    }
    let bytes = query.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let Some(escape) = bytes.get(index + 1..index + 3) else {
                return false;
            };
            if escape.len() != 2 || !escape.iter().all(u8::is_ascii_hexdigit) {
                return false;
            }
            index += 3;
        } else {
            index += 1;
        }
    }
    true
}

fn cab_auth_address_route_class(raw: &str, mapping: &Url, client: &IdentityClient) -> &'static str {
    if raw.len() > 4096 || raw.chars().any(char::is_control) {
        return "unsafe_url_components";
    }
    let Ok(source) = Url::parse(raw) else {
        return "unsafe_url_components";
    };
    if !source.username().is_empty() || source.password().is_some() || source.fragment().is_some() {
        return "unsafe_url_components";
    }
    if same_origin(&source, &client.config().base_url) {
        if source.path().starts_with(CAB_IDENTITY_LOGIN_PREFIX) {
            return match source.query() {
                Some(query) if !safe_cab_login_query(query) => "identity_form_other_query",
                Some(_) => "identity_form_query",
                None => "identity_form",
            };
        }
        if cab_identity_auth_route_url_allowed(&source, client) {
            return "identity_intermediate_route";
        }
        return identity_other_path_route_class(&source);
    }
    if same_origin(&source, mapping) {
        return if mapped_target_url(&source, mapping) {
            "webvpn_mapping_target"
        } else {
            "webvpn_other_route"
        };
    }
    if source.scheme() == "https"
        && source.host_str() == Some(CAB_SERVICE_HOST)
        && source.port().is_none()
    {
        if source.path().starts_with(CAB_IDENTITY_LOGIN_PREFIX) {
            return match source.query() {
                Some(query) if !safe_cab_login_query(query) => "identity_form_other_query",
                Some(_) => "identity_form_query",
                None => "identity_form",
            };
        }
        if source.path().starts_with("/ic-web/") {
            return "webvpn_expected_mapping";
        }
        return cab_service_path_route_class(&source);
    }
    if source.host_str() == Some("webvpn.tsinghua.edu.cn") {
        return "webvpn_other_mapping";
    }
    "foreign_origin"
}

fn identity_handoff_route_class(
    url: &Url,
    client: &IdentityClient,
    mapping: &Url,
    config: &WebVpnIdentityConfig,
) -> &'static str {
    if mapped_target_url(url, mapping) {
        return "webvpn_mapping_target";
    }
    if let Some(route_class) = discovered_webvpn_route_class(url, config) {
        return route_class;
    }
    if url.host_str() == Some("webvpn.tsinghua.edu.cn") {
        if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
            return "unsafe_url_components";
        }
        if url.scheme() != config.webvpn_origin().scheme() {
            return "webvpn_other_protocol";
        }
        if url.port_or_known_default() != config.webvpn_origin().port_or_known_default() {
            return "webvpn_nondefault_port";
        }
        return "webvpn_other_mapping";
    }
    if same_origin(url, &client.config().base_url) {
        if url.path().starts_with(CAB_IDENTITY_LOGIN_PREFIX) {
            return if url.query().is_some() {
                "identity_form_query"
            } else {
                "identity_form"
            };
        }
        if cab_identity_auth_route_url_allowed(url, client) {
            return "identity_intermediate_route";
        }
        return if url.path().starts_with("/do/off/ui/auth/login/redirect2Jsp") {
            "identity_callback"
        } else {
            identity_other_path_route_class(url)
        };
    }
    if same_origin(url, config.oauth_origin()) {
        return if url.path().starts_with("/lb-auth/lbredirect") {
            "oauth_broker"
        } else if url.path().starts_with("/thu-oauth/") {
            "oauth_callback"
        } else {
            "oauth_other_route"
        };
    }
    if same_origin(url, mapping) {
        return "webvpn_other_route";
    }
    "foreign_origin"
}

fn identity_other_path_route_class(url: &Url) -> &'static str {
    if url.path() == "/" {
        "identity_root_route"
    } else if url.path().starts_with("/do/off/ui/") {
        "identity_ui_other_route"
    } else if url.path().starts_with("/do/") {
        "identity_do_other_route"
    } else {
        "identity_other_route"
    }
}

fn cab_service_path_route_class(url: &Url) -> &'static str {
    if url.path() == "/" {
        "cab_service_root_route"
    } else if url.path().starts_with("/do/off/ui/") {
        "cab_service_ui_other_route"
    } else if url.path().starts_with("/do/") {
        "cab_service_do_other_route"
    } else if url.path().starts_with("/auth/") {
        "cab_service_auth_other_route"
    } else if url.path().starts_with("/login/") {
        "cab_service_login_other_route"
    } else {
        "cab_service_other_route"
    }
}

fn cab_redirect_route_class(
    url: &Url,
    client: &IdentityClient,
    mapping: &Url,
    config: &WebVpnIdentityConfig,
) -> &'static str {
    if url.scheme() == "https" && url.host_str() == Some(CAB_SERVICE_HOST) && url.port().is_none() {
        return if url.path().starts_with("/ic-web/") {
            "webvpn_expected_mapping"
        } else {
            cab_service_path_route_class(url)
        };
    }
    identity_handoff_route_class(url, client, mapping, config)
}

fn discovered_webvpn_route_class(url: &Url, config: &WebVpnIdentityConfig) -> Option<&'static str> {
    if !same_origin(url, config.webvpn_origin()) {
        return None;
    }
    if url.fragment().is_some()
        || url
            .query()
            .is_some_and(|query| !safe_cab_login_query(query))
    {
        return Some("webvpn_mapping_components_rejected");
    }
    if webvpn_identity_callback_url_allowed(url, config) {
        return Some("webvpn_identity_callback");
    }
    if crate::webvpn_url::discovered_mapping_scope(url).is_none() {
        let path = url.path();
        if path == "/" {
            return Some("webvpn_home");
        }
        if matches!(path, "/login" | "/login/") {
            return Some("webvpn_login");
        }
        let segments = path.split('/').filter(|segment| !segment.is_empty());
        let mut has_auth = false;
        let mut has_login = false;
        let mut has_sso = false;
        let mut has_redirect = false;
        for segment in segments {
            let segment = segment.to_ascii_lowercase();
            has_auth |= segment == "auth";
            has_login |= segment == "login";
            has_sso |= segment == "sso";
            has_redirect |= segment.starts_with("redirect") || segment == "callback";
        }
        return Some(if has_auth {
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
            "webvpn_unmapped_route"
        });
    }
    Some(if cab_discovered_webvpn_url_allowed(url, config) {
        "webvpn_discovered_mapping"
    } else {
        "webvpn_discovered_mapping_rejected"
    })
}

fn trace_identity_handoff_unconfirmed(
    url: &Url,
    status: reqwest::StatusCode,
    client: &IdentityClient,
    mapping: &Url,
    config: &WebVpnIdentityConfig,
) {
    tracing::warn!(
        target: "thukit::auth",
        event = "identity_handoff",
        reason = "identity_handoff_unconfirmed",
        route_class = identity_handoff_route_class(url, client, mapping, config),
        http_status = status.as_u16(),
    );
}

fn reference_webvpn_handoff_completed(
    url: &Url,
    status: reqwest::StatusCode,
    mapping: &Url,
    config: &WebVpnIdentityConfig,
) -> bool {
    if !status.is_success()
        || !same_origin(url, config.webvpn_origin())
        || url.path().starts_with("/wengine-vpn/failed")
    {
        return false;
    }
    if mapped_target_url(url, mapping) {
        return true;
    }
    if let Some((protocol, token)) = crate::webvpn_url::discovered_mapping_scope(url) {
        return crate::webvpn_url::safe_discovered_mapping_path(url, &protocol, &token);
    }
    // The pinned OAuth handoff can complete on its WebVPN identity callback
    // or shell page before the target service Cookie is usable. These routes
    // are navigation evidence only; the exact service read and account
    // binding still have to prove the requested target.
    webvpn_shell_url_allowed(url, config)
        || webvpn_identity_callback_url_allowed(url, config)
        || webvpn_other_navigation_url_allowed(url, config)
}

fn cab_intermediate_url_allowed(
    url: &Url,
    client: &IdentityClient,
    mapping: &Url,
    config: &WebVpnIdentityConfig,
) -> bool {
    if mapped_target_url(url, mapping) {
        return true;
    }
    cab_identity_auth_route_url_allowed(url, client)
        || cab_discovered_webvpn_url_allowed(url, config)
        || cab_oauth_intermediate_url_allowed(url, client, config)
}

fn cab_discovered_webvpn_url_allowed(url: &Url, config: &WebVpnIdentityConfig) -> bool {
    if !same_origin(url, config.webvpn_origin())
        || url.path().len() > 2048
        || url.fragment().is_some()
        || url
            .query()
            .is_some_and(|query| !safe_cab_login_query(query))
    {
        return false;
    }
    let Some((protocol, token)) = crate::webvpn_url::discovered_mapping_scope(url) else {
        return false;
    };
    crate::webvpn_url::safe_discovered_mapping_path(url, &protocol, &token)
}

fn cab_oauth_intermediate_url_allowed(
    url: &Url,
    client: &IdentityClient,
    config: &WebVpnIdentityConfig,
) -> bool {
    same_origin(url, config.oauth_origin())
        && client.is_safe_handoff_redirect(url.as_str())
        && (url.path().starts_with("/lb-auth/lbredirect") || url.path().starts_with("/thu-oauth/"))
}

impl CampusRuntime {
    pub(super) async fn establish_identity_app_target(
        &mut self,
        user: &UserIdentity,
        target: ServiceSecondFactorTarget,
    ) -> Result<(), String> {
        let mapping =
            mapping_base(target).ok_or_else(|| self.record_error("目标服务身份配置无效"))?;
        self.establish_identity_app_target_at_mapping(user, target, mapping)
            .await
    }

    pub(super) async fn establish_cab_identity_app_target(
        &mut self,
        user: &UserIdentity,
        auth_address: &str,
    ) -> Result<(), String> {
        let target = ServiceSecondFactorTarget::LibraryRoom;
        let mapping =
            mapping_base(target).ok_or_else(|| self.record_error("目标服务身份配置无效"))?;
        let payload = self
            .discover_cab_identity_payload(auth_address, &mapping)
            .await?;
        self.establish_identity_app_target_with_mapping(user, target, &payload, mapping)
            .await
    }

    async fn discover_cab_identity_payload(
        &mut self,
        auth_address: &str,
        mapping: &Url,
    ) -> Result<String, String> {
        let service = "library_room";
        let stage = "library_room_handoff";
        let client = self.identity.identity().client().clone();
        let config = self.webvpn_identity_config.clone();
        let Some(mut current) = cab_auth_address_target(auth_address, mapping, &client) else {
            tracing::warn!(
                target: "thukit::auth",
                event = "identity_handoff",
                reason = "identity_redirect_rejected",
                route_class = cab_auth_address_route_class(auth_address, mapping, &client),
            );
            return Err(self.record_business_failure(service, stage, "identity_redirect_rejected"));
        };
        let mut visited = HashSet::new();

        for _ in 0..MAX_HANDOFF_HOPS {
            if let Some(payload) = cab_identity_payload(&current, &client, mapping) {
                return Ok(payload);
            }
            if !visited.insert(current.as_str().to_owned()) {
                return Err(self.record_business_failure(
                    service,
                    stage,
                    "identity_redirect_rejected",
                ));
            }

            let (status, final_url, redirect_location) = if mapped_target_url(&current, mapping)
                || cab_discovered_webvpn_url_allowed(&current, &config)
            {
                let response = self
                    .identity
                    .transport()
                    .get_text_response(current.as_str())
                    .await
                    .map_err(|_| {
                        self.record_business_failure(service, stage, "identity_network")
                    })?;
                let redirect_location = response
                    .redirect_location
                    .as_deref()
                    .and_then(|location| response.final_url.join(location).ok());
                (response.status, response.final_url, redirect_location)
            } else if cab_identity_auth_route_url_allowed(&current, &client) {
                let response = self
                    .identity
                    .identity()
                    .fetch_identity_auth_route_once(&current)
                    .await
                    .map_err(|_| {
                        self.record_business_failure(service, stage, "identity_network")
                    })?;
                (
                    response.status,
                    response.final_url,
                    response.redirect_location,
                )
            } else if cab_oauth_intermediate_url_allowed(&current, &client, &config) {
                let response = self
                    .identity
                    .identity()
                    .fetch_handoff_redirect(current.as_str())
                    .await
                    .map_err(|_| {
                        self.record_business_failure(service, stage, "identity_network")
                    })?;
                (
                    response.status,
                    response.final_url,
                    response.redirect_location,
                )
            } else {
                return Err(self.record_business_failure(
                    service,
                    stage,
                    "identity_redirect_rejected",
                ));
            };

            if let Some(payload) = cab_identity_payload(&final_url, &client, mapping) {
                return Ok(payload);
            }
            let Some(next) = redirect_location else {
                return Err(self.record_business_failure(
                    service,
                    stage,
                    "identity_target_unconfirmed",
                ));
            };
            if let Some(payload) = cab_identity_payload(&next, &client, mapping) {
                return Ok(payload);
            }
            if cab_intermediate_url_allowed(&next, &client, mapping, &config) {
                current = next;
                continue;
            }
            let reason = if status.is_redirection() {
                "identity_redirect_rejected"
            } else {
                "identity_target_unconfirmed"
            };
            tracing::warn!(
                target: "thukit::auth",
                event = "identity_handoff",
                reason,
                route_class = cab_redirect_route_class(&next, &client, mapping, &config),
            );
            return Err(self.record_business_failure(service, stage, reason));
        }
        Err(self.record_business_failure(service, stage, "identity_redirect_limit"))
    }

    /// Runs the same fixed target payload through an explicitly supplied
    /// WebVPN mapping, which the handoff checks validate. Production callers use
    /// [`Self::establish_identity_app_target`]; loopback readers pass their
    /// fixture mapping through this shared path.
    pub(super) async fn establish_identity_app_target_at_mapping(
        &mut self,
        user: &UserIdentity,
        target: ServiceSecondFactorTarget,
        mapping: Url,
    ) -> Result<(), String> {
        let payload =
            login_payload(target).ok_or_else(|| self.record_error("目标服务身份路由尚未确认"))?;
        self.establish_identity_app_target_with_mapping(user, target, payload, mapping)
            .await
    }

    async fn establish_identity_app_target_with_mapping(
        &mut self,
        user: &UserIdentity,
        target: ServiceSecondFactorTarget,
        payload: &str,
        mapping: Url,
    ) -> Result<(), String> {
        let (service, stage) =
            service_stage(target).ok_or_else(|| self.record_error("目标服务身份配置无效"))?;

        if !self.service_session_is_proven(ServiceId::Identity)
            || self
                .coordinator
                .registry()
                .snapshot_for(ServiceId::Identity)
                .user
                .as_ref()
                != Some(user)
        {
            return Err(self.record_business_failure(service, stage, "identity_account_binding"));
        }
        self.require_new_identity_handoff()?;
        if self.recovery.target_handoffs.contains(&target) {
            return Err(self.record_business_failure(
                service,
                stage,
                "identity_handoff_unconfirmed",
            ));
        }

        let path = format!("/do/off/ui/auth/login/form/{payload}");
        let page = self
            .identity
            .identity()
            .fetch_login_page_at_path(&path)
            .await
            .map_err(|_| self.record_business_failure(service, stage, "identity_network"))?;
        let client = self.identity.identity().client().clone();
        let config = self.webvpn_identity_config.clone();
        if let Some(candidate) = response_candidate(
            &client,
            &mapping,
            &page.final_url,
            page.status,
            page.redirect_location.as_ref(),
            page.body(),
            &config,
        )
        .and_then(|candidate| {
            reference_identity_handoff_url(&candidate, &client, &mapping, &config)
        }) {
            return self
                .finish_identity_app_handoff(user, target, candidate, mapping)
                .await;
        }
        if !page.status.is_success() {
            return Err(self.record_business_failure(service, stage, "identity_http"));
        }
        if let Some(response) = self
            .identity
            .identity()
            .continue_service_check_single(&page, &self.fingerprint)
            .await
            .map_err(|_| self.record_business_failure(service, stage, "identity_network"))?
        {
            self.recovery.target_handoffs.insert(target);
            let response_evidence = client.parse_login_page(response.body());
            if response_evidence.second_factor_marker.is_some() {
                return self.pause_for_service_second_factor(target).await;
            }
            if let Some(failure) = response_evidence.failure.as_ref() {
                failure.trace_safe_diagnostic();
            }
            let Some(candidate) = selected_handoff(&client, &response, mapping.clone(), &config)
            else {
                return Err(self.record_business_failure(
                    service,
                    stage,
                    "identity_target_unconfirmed",
                ));
            };
            return self
                .finish_identity_app_handoff(user, target, candidate, mapping)
                .await;
        }
        let evidence = client.parse_login_page(page.body());
        if evidence.second_factor_marker.is_some() {
            return self.pause_for_service_second_factor(target).await;
        }
        if evidence
            .failure
            .as_ref()
            .is_some_and(|failure| failure.reason != LoginFailureReason::Generic)
        {
            return Err(self.record_business_failure(service, stage, "identity_login_rejected"));
        }
        if !evidence.has_login_form {
            return Err(self.record_business_failure(
                service,
                stage,
                "identity_target_unconfirmed",
            ));
        }
        let Some(public_key) = evidence.sm2_public_key else {
            return Err(self.record_business_failure(
                service,
                stage,
                "identity_public_key_missing",
            ));
        };

        // Credential use stays inside the existing opt-in lifecycle. A fresh
        // primary password is normally dropped after Identity succeeds; only
        // an explicitly retained credential can authorize this later SSO.
        let password = zeroize::Zeroizing::new(match self.primary_password.clone() {
            Some(password) => password,
            None => self.load_target_credential(user, target)?,
        });
        let wire_password =
            zeroize::Zeroizing::new(encrypt_password(&password, &public_key.value).map_err(
                |_| self.record_business_failure(service, stage, "identity_key_invalid"),
            )?);
        let input = portal_roam_login_input(&user.username, &wire_password, &self.fingerprint);

        // Mark before the credential POST. A timeout or an unknown response
        // cannot submit the same login again on a later reader invocation.
        self.recovery.target_handoffs.insert(target);
        let response = self
            .identity
            .identity()
            .submit_login_for_app_id(payload.split('/').next().unwrap_or_default(), input)
            .await
            .map_err(|_| self.record_business_failure(service, stage, "identity_network"))?;
        let response_evidence = client.parse_login_page(response.body());
        if response_evidence.second_factor_marker.is_some() {
            return self.pause_for_service_second_factor(target).await;
        }
        if let Some(failure) = response_evidence.failure.as_ref() {
            failure.trace_safe_diagnostic();
            if failure.reason == LoginFailureReason::InvalidCredentials {
                self.record_identity_session_error(IdentitySessionError::LoginFailed {
                    reason: LoginFailureReason::InvalidCredentials,
                });
                return Err(self.require_identity_login("统一认证凭证已失效，请重新登录"));
            }
        }
        let Some(candidate) = selected_handoff(&client, &response, mapping.clone(), &config) else {
            return Err(self.record_business_failure(
                service,
                stage,
                "identity_target_unconfirmed",
            ));
        };
        self.finish_identity_app_handoff(user, target, candidate, mapping)
            .await
    }

    pub(super) async fn finish_completed_identity_app_handoff(
        &mut self,
        user: &UserIdentity,
        target: ServiceSecondFactorTarget,
        candidate: Url,
    ) -> Result<(), String> {
        let mapping =
            mapping_base(target).ok_or_else(|| self.record_error("目标服务身份配置无效"))?;
        self.finish_identity_app_handoff(user, target, candidate, mapping)
            .await
    }

    async fn finish_identity_app_handoff(
        &mut self,
        user: &UserIdentity,
        target: ServiceSecondFactorTarget,
        mut current: Url,
        mapping: Url,
    ) -> Result<(), String> {
        let (service, stage) =
            service_stage(target).ok_or_else(|| self.record_error("目标服务身份配置无效"))?;
        let client = self.identity.identity().client().clone();
        let config = self.webvpn_identity_config.clone();
        let mut visited = HashSet::new();

        for _ in 0..MAX_HANDOFF_HOPS {
            if !self.service_session_is_proven(ServiceId::Identity)
                || self
                    .coordinator
                    .registry()
                    .snapshot_for(ServiceId::Identity)
                    .user
                    .as_ref()
                    != Some(user)
            {
                return Err(self.record_business_failure(
                    service,
                    stage,
                    "identity_account_binding",
                ));
            }
            if !accepted_target_url(&current, &client, &mapping, &config)
                || !visited.insert(current.as_str().to_owned())
            {
                return Err(self.record_business_failure(
                    service,
                    stage,
                    "identity_redirect_rejected",
                ));
            }

            if mapped_target_url(&current, &mapping) {
                let response = self
                    .identity
                    .transport()
                    .get_text_response(current.as_str())
                    .await
                    .map_err(|_| self.record_business_failure(service, stage, "handoff_network"))?;
                if response.status.is_success() && mapped_target_url(&response.final_url, &mapping)
                {
                    return Ok(());
                }
                if let Some(location) = response.redirect_location.as_deref() {
                    current = response.final_url.join(location).map_err(|_| {
                        self.record_business_failure(service, stage, "identity_redirect_rejected")
                    })?;
                    continue;
                }
                trace_identity_handoff_unconfirmed(
                    &response.final_url,
                    response.status,
                    &client,
                    &mapping,
                    &config,
                );
                return Err(self.record_business_failure(
                    service,
                    stage,
                    "identity_handoff_unconfirmed",
                ));
            }

            let response = if same_origin(&current, config.webvpn_origin()) {
                if !(webvpn_shell_url_allowed(&current, &config)
                    || webvpn_identity_callback_url_allowed(&current, &config)
                    || webvpn_other_navigation_url_allowed(&current, &config)
                    || cab_discovered_webvpn_url_allowed(&current, &config))
                {
                    return Err(self.record_business_failure(
                        service,
                        stage,
                        "identity_redirect_rejected",
                    ));
                }
                self.identity
                    .identity()
                    .fetch_webvpn_handoff_route_once(&current, config.webvpn_origin())
                    .await
            } else {
                if !client.is_safe_handoff_redirect(current.as_str()) {
                    return Err(self.record_business_failure(
                        service,
                        stage,
                        "identity_redirect_rejected",
                    ));
                }
                self.identity
                    .identity()
                    .fetch_handoff_redirect(current.as_str())
                    .await
            }
            .map_err(|_| self.record_business_failure(service, stage, "handoff_network"))?;
            // The pinned `getWebVPNUrl()` / OAuth callback flow may finish on
            // an allowlisted WebVPN route before the caller retries its
            // specific read. Treat that bounded response as completion of
            // navigation only; the operation below still has to prove the
            // exact target mapping and account before clearing recovery state.
            if reference_webvpn_handoff_completed(
                &response.final_url,
                response.status,
                &mapping,
                &config,
            ) {
                return Ok(());
            }
            if let Some(next) = response_candidate(
                &client,
                &mapping,
                &response.final_url,
                response.status,
                response.redirect_location.as_ref(),
                response.body(),
                &config,
            ) {
                current = next;
                continue;
            }
            let diagnostic_url = response
                .redirect_location
                .as_ref()
                .filter(|location| !accepted_target_url(location, &client, &mapping, &config))
                .unwrap_or(&response.final_url);
            trace_identity_handoff_unconfirmed(
                diagnostic_url,
                response.status,
                &client,
                &mapping,
                &config,
            );
            return Err(self.record_business_failure(
                service,
                stage,
                "identity_handoff_unconfirmed",
            ));
        }
        Err(self.record_business_failure(service, stage, "identity_redirect_limit"))
    }
}
