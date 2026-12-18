//! Single authoritative `id.tsinghua.edu.cn` SSO broker for `CampusRuntime`.
//!
//! All target-application login page fetches, password-free trusted-device
//! `checkSingle` continuations, and target-roam credential submissions route
//! through this module so every campus service reuses the runtime's ONE shared
//! [`IdentityExecutionClient`], its shared Cookie jar, and its non-empty device
//! `fingerprint`.

use super::*;
use crate::identity_execution::{IdentityExecutionError, IdentityHttpResponse};

/// Target-app roam submission contract shared by Portal, CampusCard,
/// Electricity, Reserves, Library Booking, Cloud, and eReserves, aligned with
/// primary login (`singleLogin=on`, `deviceName`, `fingerGenPrint3`, and
/// dynamic `hidden_fields` from the fetched login page).
/// Kept private to this module so no caller outside the broker can build a raw
/// target-roam login input or omit the runtime device fingerprint.
fn portal_roam_login_input<'a>(
    username: &'a str,
    wire_password: &'a str,
    fingerprint: &'a str,
    fingerprint_v3: &'a str,
    hidden_fields: &'a [crate::identity::LoginFormHiddenField],
) -> LoginFormInput<'a> {
    LoginFormInput::new(username, PasswordInput::precomputed_wire(wire_password))
        .with_hidden_fields(hidden_fields)
        .with_device_name(DEFAULT_DEVICE_NAME)
        .with_fingerprint(fingerprint)
        .with_generated_fingerprint("")
        .with_generated_fingerprint_v3(fingerprint_v3)
        .with_captcha("")
        .with_single_login("on")
}

/// Continues a server-selected trusted-device `checkSingle` form on an
/// already-fetched identity navigation response using the runtime's shared
/// [`IdentityExecutionClient`] and device `fingerprint`.
///
/// Used by standalone adapters (such as `discover_lib_read::DiscoverLibAdapter`)
/// that receive `(identity, fingerprint)` from [`CampusRuntime::sso_shared_identity`]
/// without ever constructing an ad-hoc `IdentityClient` or omitting `fingerprint`.
pub(crate) async fn continue_shared_sso_check_single(
    identity: &IdentityExecutionClient,
    status: reqwest::StatusCode,
    final_url: Url,
    body: String,
    fingerprint: &str,
) -> Result<Option<IdentityHttpResponse>, IdentityExecutionError> {
    if fingerprint.trim().is_empty() {
        return Ok(None);
    }
    let page = IdentityHttpResponse::from_service_navigation(status, final_url, None, body);
    identity.continue_service_check_single(&page, fingerprint).await
}

impl CampusRuntime {
    /// Fetches a target-application login page on `id.tsinghua.edu.cn` using
    /// the runtime's single shared [`IdentityExecutionClient`] and Cookie jar.
    pub(super) async fn sso_fetch_target_login_page(
        &self,
        path: &str,
    ) -> Result<IdentityHttpResponse, IdentityExecutionError> {
        self.identity.identity().fetch_login_page_at_path(path).await
    }

    /// Continues a server-selected trusted-device `checkSingle` form using the
    /// runtime's single shared [`IdentityExecutionClient`] and `&self.fingerprint`.
    pub(super) async fn sso_continue_check_single(
        &self,
        page: &IdentityHttpResponse,
    ) -> Result<Option<IdentityHttpResponse>, IdentityExecutionError> {
        self.identity
            .identity()
            .continue_service_check_single(page, &self.fingerprint)
            .await
    }

    /// Builds an [`IdentityHttpResponse`] from an in-flight service navigation
    /// and delegates to [`Self::sso_continue_check_single`].
    pub(super) async fn sso_continue_check_single_from_nav(
        &self,
        status: reqwest::StatusCode,
        final_url: Url,
        body: String,
    ) -> Result<Option<IdentityHttpResponse>, IdentityExecutionError> {
        let page = IdentityHttpResponse::from_service_navigation(status, final_url, None, body);
        self.sso_continue_check_single(&page).await
    }

    /// Submits a target-application password roam form aligned with primary
    /// login (`portal_roam_login_input`), including `&self.fingerprint`,
    /// persisted `trusted_device_fingerprint3`, `singleLogin=on`,
    /// `deviceName`, and any dynamic `hidden_fields` from the login page.
    pub(super) async fn sso_submit_target_password(
        &self,
        app_id: &str,
        username: &str,
        wire_password: &str,
        hidden_fields: &[crate::identity::LoginFormHiddenField],
    ) -> Result<IdentityHttpResponse, IdentityExecutionError> {
        let fingerprint_v3 = self
            .trusted_device_fingerprint3
            .as_deref()
            .unwrap_or("");
        let input = portal_roam_login_input(
            username,
            wire_password,
            &self.fingerprint,
            fingerprint_v3,
            hidden_fields,
        );
        self.identity
            .identity()
            .submit_login_for_app_id(app_id, input)
            .await
    }

    /// Exposes the runtime's single shared [`IdentityExecutionClient`] and
    /// device `fingerprint` for adapters (e.g. `DiscoverLibAdapter`) that need
    /// SAML/SSO continuation without constructing an ad-hoc `IdentityClient`.
    pub(super) fn sso_shared_identity(&self) -> (&IdentityExecutionClient, &str) {
        (self.identity.identity(), &self.fingerprint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", dir.display()))
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|entry| entry.path());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }

    fn skip_raw_string(chars: &[char], idx: usize) -> Option<usize> {
        let len = chars.len();
        let start_after_prefix = if chars[idx] == 'r' {
            if idx > 0 && (chars[idx - 1].is_alphanumeric() || chars[idx - 1] == '_') {
                return None;
            }
            idx + 1
        } else if chars[idx] == 'b' && idx + 1 < len && chars[idx + 1] == 'r' {
            if idx > 0 && (chars[idx - 1].is_alphanumeric() || chars[idx - 1] == '_') {
                return None;
            }
            idx + 2
        } else {
            return None;
        };
        let mut k = start_after_prefix;
        while k < len && chars[k] == '#' {
            k += 1;
        }
        if k >= len || chars[k] != '"' {
            return None;
        }
        let hashes = k - start_after_prefix;
        let mut cur = k + 1;
        while cur < len {
            if chars[cur] == '"' {
                let mut h = 0;
                while cur + 1 + h < len && h < hashes && chars[cur + 1 + h] == '#' {
                    h += 1;
                }
                if h == hashes {
                    return Some(cur + 1 + hashes);
                }
            }
            cur += 1;
        }
        Some(len)
    }

    fn skip_normal_string(chars: &[char], idx: usize) -> usize {
        let len = chars.len();
        let mut cur = idx + 1;
        while cur < len {
            if chars[cur] == '\\' && cur + 1 < len {
                cur += 2;
            } else if chars[cur] == '"' {
                return cur + 1;
            } else {
                cur += 1;
            }
        }
        len
    }

    fn skip_char_literal(chars: &[char], idx: usize) -> Option<usize> {
        let len = chars.len();
        if idx + 2 >= len || chars[idx] != '\'' {
            return None;
        }
        if chars[idx + 1] == '\\' {
            let limit = (idx + 12).min(len);
            let mut cur = idx + 2;
            while cur < limit {
                if chars[cur] == '\n' {
                    return None;
                }
                if chars[cur] == '\'' {
                    return Some(cur + 1);
                }
                cur += 1;
            }
            return None;
        }
        if chars[idx + 1] != '\'' && chars[idx + 1] != '\n' && chars[idx + 2] == '\'' {
            return Some(idx + 3);
        }
        None
    }

    fn skip_block_comment(chars: &[char], idx: usize) -> usize {
        let len = chars.len();
        let mut depth = 1usize;
        let mut cur = idx + 2;
        while cur < len && depth > 0 {
            if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '*' {
                depth += 1;
                cur += 2;
            } else if cur + 1 < len && chars[cur] == '*' && chars[cur + 1] == '/' {
                depth -= 1;
                cur += 2;
            } else {
                cur += 1;
            }
        }
        cur
    }

    fn match_cfg_test_attr(chars: &[char], idx: usize) -> Option<usize> {
        let len = chars.len();
        if idx + 1 >= len || chars[idx] != '#' || chars[idx + 1] != '[' {
            return None;
        }
        let mut cur = idx + 2;
        let skip_ws = |pos: &mut usize| {
            while *pos < len && chars[*pos].is_whitespace() {
                *pos += 1;
            }
        };
        let match_ident = |pos: &mut usize, word: &str| -> bool {
            let target: Vec<char> = word.chars().collect();
            if *pos + target.len() > len {
                return false;
            }
            if &chars[*pos..*pos + target.len()] != target.as_slice() {
                return false;
            }
            *pos += target.len();
            true
        };
        skip_ws(&mut cur);
        if !match_ident(&mut cur, "cfg") {
            return None;
        }
        skip_ws(&mut cur);
        if cur >= len || chars[cur] != '(' {
            return None;
        }
        cur += 1;
        skip_ws(&mut cur);
        if !match_ident(&mut cur, "test") {
            return None;
        }
        skip_ws(&mut cur);
        if cur >= len || chars[cur] != ')' {
            return None;
        }
        cur += 1;
        skip_ws(&mut cur);
        if cur >= len || chars[cur] != ']' {
            return None;
        }
        Some(cur + 1)
    }

    fn skip_attribute(chars: &[char], idx: usize) -> usize {
        let len = chars.len();
        let mut depth = 1usize;
        let mut cur = idx + 2;
        while cur < len && depth > 0 {
            if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '/' {
                while cur < len && chars[cur] != '\n' {
                    cur += 1;
                }
            } else if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '*' {
                cur = skip_block_comment(chars, cur);
            } else if let Some(next) = skip_raw_string(chars, cur) {
                cur = next;
            } else if chars[cur] == '"' {
                cur = skip_normal_string(chars, cur);
            } else if let Some(next) = skip_char_literal(chars, cur) {
                cur = next;
            } else if chars[cur] == '[' {
                depth += 1;
                cur += 1;
            } else if chars[cur] == ']' {
                depth -= 1;
                cur += 1;
            } else {
                cur += 1;
            }
        }
        cur
    }

    fn skip_cfg_test_item(chars: &[char], mut cur: usize) -> usize {
        let len = chars.len();
        // Skip any whitespace, comments, or stacked outer attributes (`#[allow(...)]`, etc.).
        loop {
            while cur < len && chars[cur].is_whitespace() {
                cur += 1;
            }
            if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '/' {
                while cur < len && chars[cur] != '\n' {
                    cur += 1;
                }
                continue;
            }
            if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '*' {
                cur = skip_block_comment(chars, cur);
                continue;
            }
            if cur + 1 < len && chars[cur] == '#' && chars[cur + 1] == '[' {
                cur = skip_attribute(chars, cur);
                continue;
            }
            break;
        }

        let mut brace_depth = 0usize;
        let mut entered_braces = false;
        while cur < len {
            if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '/' {
                while cur < len && chars[cur] != '\n' {
                    cur += 1;
                }
            } else if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '*' {
                cur = skip_block_comment(chars, cur);
            } else if let Some(next) = skip_raw_string(chars, cur) {
                cur = next;
            } else if chars[cur] == '"' {
                cur = skip_normal_string(chars, cur);
            } else if let Some(next) = skip_char_literal(chars, cur) {
                cur = next;
            } else if chars[cur] == '{' {
                brace_depth += 1;
                entered_braces = true;
                cur += 1;
            } else if chars[cur] == '}' {
                brace_depth = brace_depth.saturating_sub(1);
                cur += 1;
                if entered_braces && brace_depth == 0 {
                    break;
                }
            } else if chars[cur] == ';' && !entered_braces {
                cur += 1;
                break;
            } else {
                cur += 1;
            }
        }
        cur
    }

    fn strip_cfg_test_and_comments(source: &str) -> String {
        let chars: Vec<char> = source.chars().collect();
        let len = chars.len();
        let mut out = String::with_capacity(source.len());
        let mut cur = 0usize;
        while cur < len {
            if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '/' {
                while cur < len && chars[cur] != '\n' {
                    cur += 1;
                }
            } else if cur + 1 < len && chars[cur] == '/' && chars[cur + 1] == '*' {
                cur = skip_block_comment(&chars, cur);
                out.push(' ');
            } else if let Some(after_attr) = match_cfg_test_attr(&chars, cur) {
                cur = skip_cfg_test_item(&chars, after_attr);
                out.push('\n');
            } else if let Some(next) = skip_raw_string(&chars, cur) {
                cur = next;
                out.push_str("\"\"");
            } else if chars[cur] == '"' {
                cur = skip_normal_string(&chars, cur);
                out.push_str("\"\"");
            } else if let Some(next) = skip_char_literal(&chars, cur) {
                cur = next;
                out.push_str("''");
            } else {
                out.push(chars[cur]);
                cur += 1;
            }
        }
        out
    }

    #[test]
    fn single_sso_broker_source_boundary_guardrail() {
        let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_root, &mut files);
        assert!(
            files.len() >= 20,
            "expected >= 20 engine source files under {}, found {}",
            src_root.display(),
            files.len()
        );

        let mut scanned: BTreeMap<String, String> = BTreeMap::new();
        for file in files {
            let rel = file
                .strip_prefix(&src_root)
                .expect("file under src")
                .to_string_lossy()
                .replace('\\', "/");
            let raw = fs::read_to_string(&file)
                .unwrap_or_else(|err| panic!("failed to read {}: {err}", file.display()));
            scanned.insert(rel, strip_cfg_test_and_comments(&raw));
        }

        for required in [
            "runtime/identity_sso_broker.rs",
            "runtime/runtime.rs",
            "services/library/discover_lib_read.rs",
            "core/transport.rs",
        ] {
            assert!(
                scanned.contains_key(required),
                "expected guardrail to scan {required}"
            );
        }

        // 1. `IdentityClient::new` must appear ONLY once, in `api/runtime.rs`.
        let mut identity_client_new_hits: Vec<(String, usize)> = Vec::new();
        for (rel, code) in &scanned {
            let count = code.matches("IdentityClient::new").count();
            if count > 0 {
                identity_client_new_hits.push((rel.clone(), count));
            }
        }
        assert_eq!(
            identity_client_new_hits,
            vec![("runtime/runtime.rs".to_owned(), 1)],
            "IdentityClient::new must be constructed ONLY once in runtime/runtime.rs, got: {identity_client_new_hits:?}"
        );

        // 2. `IdentityExecutionClient::with_transport` must never appear outside `identity_execution.rs`.
        let mut ad_hoc_exec_hits: Vec<String> = Vec::new();
        for (rel, code) in &scanned {
            if rel != "auth/identity_execution.rs"
                && code.contains("IdentityExecutionClient::with_transport")
            {
                ad_hoc_exec_hits.push(rel.clone());
            }
        }
        assert!(
            ad_hoc_exec_hits.is_empty(),
            "IdentityExecutionClient::with_transport is forbidden outside identity_execution.rs: {ad_hoc_exec_hits:?}"
        );

        // 3. Low-level `id.tsinghua.edu.cn` SSO primitives must appear ONLY in the allowlisted core/broker files.
        let sso_allowlist = [
            "runtime/identity_sso_broker.rs",
            "auth/identity_execution.rs",
            "auth/identity_session.rs",
            "auth/portal_resume.rs",
        ];
        let guarded_sso_symbols = [
            "fetch_login_page_at_path",
            "continue_service_check_single",
            "submit_check_single_multipart",
            "submit_login_for_app_id",
            "portal_roam_login_input",
        ];
        let mut violations: Vec<String> = Vec::new();
        for (rel, code) in &scanned {
            if sso_allowlist.contains(&rel.as_str()) {
                continue;
            }
            for sym in guarded_sso_symbols {
                if code.contains(sym) {
                    violations.push(format!("{rel} contains `{sym}`"));
                }
            }
        }
        assert!(
            violations.is_empty(),
            "Low-level SSO primitives bypassed identity_sso_broker.rs:\n{}",
            violations.join("\n")
        );

        // 4. `reqwest::Client::new` / `reqwest::Client::builder` must appear ONLY in `transport.rs`.
        let mut raw_reqwest_violations: Vec<String> = Vec::new();
        for (rel, code) in &scanned {
            if rel == "core/transport.rs" {
                continue;
            }
            for sym in ["reqwest::Client::new", "reqwest::Client::builder"] {
                if code.contains(sym) {
                    raw_reqwest_violations.push(format!("{rel} contains `{sym}`"));
                }
            }
        }
        assert!(
            raw_reqwest_violations.is_empty(),
            "Raw reqwest::Client construction is forbidden outside transport.rs:\n{}",
            raw_reqwest_violations.join("\n")
        );
    }

    #[derive(Debug, Clone)]
    struct RecordedHttpRequest {
        method: String,
        path: String,
        headers_lower: String,
        body: String,
    }

    async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<RecordedHttpRequest> {
        let mut raw = Vec::new();
        let mut buf = [0u8; 4096];
        let mut header_end: Option<usize> = None;
        let mut content_length: usize = 0;
        loop {
            let n = socket.read(&mut buf).await.ok()?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if header_end.is_none() {
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    let end = pos + 4;
                    header_end = Some(end);
                    let header_str = String::from_utf8_lossy(&raw[..pos]);
                    for line in header_str.lines() {
                        if let Some((name, value)) = line.split_once(':') {
                            if name.trim().eq_ignore_ascii_case("content-length") {
                                content_length = value.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                }
            }
            if let Some(end) = header_end {
                if raw.len() >= end + content_length {
                    break;
                }
            }
        }
        let end = header_end?;
        let header_str = String::from_utf8_lossy(&raw[..end - 4]).into_owned();
        let body = String::from_utf8_lossy(&raw[end..]).into_owned();
        let mut lines = header_str.lines();
        let request_line = lines.next()?;
        let mut parts = request_line.split_whitespace();
        let method = parts.next()?.to_owned();
        let path = parts.next()?.to_owned();
        Some(RecordedHttpRequest {
            method,
            path,
            headers_lower: header_str.to_ascii_lowercase(),
            body,
        })
    }

    #[tokio::test]
    async fn sso_broker_reuses_single_fingerprint_across_multiple_app_targets_without_extra_login() {
        let id_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind id mock");
        let id_addr = id_listener.local_addr().expect("id addr");
        let discover_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind discover mock");
        let discover_addr = discover_listener.local_addr().expect("discover addr");

        let recorded_id_requests: Arc<Mutex<Vec<RecordedHttpRequest>>> =
            Arc::new(Mutex::new(Vec::new()));
        let recorded_for_server = Arc::clone(&recorded_id_requests);
        let check_single_html =
            "<html><body><form method=\"post\" action=\"/do/off/ui/auth/login/checkSingle\"></form></body></html>";
        let check_single_html_server = check_single_html.to_owned();

        let id_server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = id_listener.accept().await else {
                    break;
                };
                let Some(req) = read_http_request(&mut socket).await else {
                    continue;
                };
                let is_check_single =
                    req.method == "POST" && req.path == "/do/off/ui/auth/login/checkSingle";
                recorded_for_server.lock().unwrap().push(req);

                let resp = if is_check_single {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{discover_addr}/transition?ticket=MOCK_BROKER_TICKET\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        check_single_html_server.len(),
                        check_single_html_server
                    )
                };
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let expected_jwt = "eyJhbGciOiJIUzI1NiJ9.eyJ1c2VyIjoiMjAyNDAwMDAwMSJ9.brokersig123";
        let discover_server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = discover_listener.accept().await else {
                    break;
                };
                let Some(req) = read_http_request(&mut socket).await else {
                    continue;
                };
                let resp = if req.path.starts_with("/samlsp/redirectLogin") {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{id_addr}/do/off/ui/auth/login/form/discover_saml_app/0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else if req.path.starts_with("/tsinghuasearch/primo/samlTicket") {
                    let body = format!(
                        r#"{{"code":200,"msg":"请求成功","data":{{"returnflag":true,"jwt":"{expected_jwt}"}}}}"#
                    );
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                };
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let temp_root =
            std::env::temp_dir().join(format!("thukit-sso-broker-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&temp_root).expect("create temp root");

        let mut runtime = CampusRuntime::new_with_stage_mode(
            "2025-2026-2".to_owned(),
            false,
            temp_root.join("cache.json").to_string_lossy().into_owned(),
            false,
            false,
            Some(temp_root.clone()),
            None,
            None,
        )
        .expect("build runtime");

        let expected_fp = "broker-shared-device-fp-0123456789abcdef";
        runtime.fingerprint = expected_fp.to_owned();

        let id_origin = format!("http://{id_addr}");
        let id_base_url = Url::parse(&id_origin).expect("id url");
        let profile = IdentityLoginProfile::new(
            IDENTITY_APP_ID,
            "/do/off/ui/auth/login/form/{appId}/0",
            LoginFormProfile::new(
                "/do/off/ui/auth/login/check",
                FormEncoding::UrlEncoded,
                LoginFormFields::common(),
            ),
            SecondAuthProfile::new(
                "/b/doubleAuth/login",
                "type",
                "action",
                Vec::new(),
                SecondAuthActions::new(None, None, None, None),
            ),
        );
        let mock_client = IdentityClient::new(
            IdentityClientConfig::new(id_origin.clone(), profile).expect("mock config"),
        )
        .expect("mock identity client");
        let mock_exec =
            IdentityExecutionClient::new(mock_client, DEFAULT_USER_AGENT).expect("mock exec");
        mock_exec
            .transport()
            .cookie_jar()
            .add_cookie_str("JSESSIONID=shared-sso-jar-cookie; Path=/", &id_base_url);
        mock_exec
            .transport()
            .cookie_jar()
            .add_cookie_str("TGC=shared-tgc-ticket; Path=/", &id_base_url);
        runtime.identity = IdentitySessionOrchestrator::new(mock_exec);

        // Target 1: Portal (`sso_fetch_target_login_page` + `sso_continue_check_single`)
        let portal_page = runtime
            .sso_fetch_target_login_page(&format!("/do/off/ui/auth/login/form/{PORTAL_ID_APP_ID}"))
            .await
            .expect("portal login page");
        let portal_checked = runtime
            .sso_continue_check_single(&portal_page)
            .await
            .expect("portal checkSingle")
            .expect("portal checkSingle should submit");
        assert!(portal_checked.redirect_location.is_some());

        // Target 2: Electricity (`sso_fetch_target_login_page` + `sso_continue_check_single`)
        let elec_page = runtime
            .sso_fetch_target_login_page(&format!(
                "/do/off/ui/auth/login/form/{}",
                crate::dorm_electricity_read::ELECTRICITY_WEBVPN_TARGET
            ))
            .await
            .expect("electricity login page");
        let elec_checked = runtime
            .sso_continue_check_single(&elec_page)
            .await
            .expect("electricity checkSingle")
            .expect("electricity checkSingle should submit");
        assert!(elec_checked.redirect_location.is_some());

        // Target 3: CampusCard (`sso_fetch_target_login_page` + `sso_continue_check_single`)
        let card_page = runtime
            .sso_fetch_target_login_page(&format!(
                "/do/off/ui/auth/login/form/{CAMPUS_CARD_SSO_TARGET}"
            ))
            .await
            .expect("card login page");
        let card_checked = runtime
            .sso_continue_check_single(&card_page)
            .await
            .expect("card checkSingle")
            .expect("card checkSingle should submit");
        assert!(card_checked.redirect_location.is_some());

        // Target 4: Sports (`sso_continue_check_single_from_nav`)
        let sports_nav_url =
            Url::parse(&format!("http://{id_addr}/do/off/ui/auth/login/form/sports_app/0"))
                .expect("sports url");
        let sports_checked = runtime
            .sso_continue_check_single_from_nav(
                reqwest::StatusCode::OK,
                sports_nav_url,
                check_single_html.to_owned(),
            )
            .await
            .expect("sports checkSingle")
            .expect("sports checkSingle should submit");
        assert!(sports_checked.redirect_location.is_some());

        // Target 5: DiscoverLib (`sso_shared_identity` + `authenticate_via_saml_with_identity`)
        let discover_adapter = crate::discover_lib_read::DiscoverLibAdapter::with_transport(
            runtime.identity.transport().clone(),
            &format!("http://{discover_addr}"),
        )
        .expect("discover adapter");
        let (shared_identity, shared_fp) = runtime.sso_shared_identity();
        assert_eq!(shared_fp, expected_fp);
        let jwt = discover_adapter
            .authenticate_via_saml_with_identity(shared_identity, shared_fp)
            .await
            .expect("discover_lib SAML should complete via shared SSO broker");
        assert_eq!(jwt, expected_jwt);

        id_server.abort();
        discover_server.abort();
        let _ = fs::remove_dir_all(&temp_root);

        let requests = recorded_id_requests.lock().unwrap().clone();
        let password_posts: Vec<_> = requests
            .iter()
            .filter(|req| req.path == "/do/off/ui/auth/login/check")
            .collect();
        assert!(
            password_posts.is_empty(),
            "expected ZERO password login POSTs to /do/off/ui/auth/login/check, got {}",
            password_posts.len()
        );

        let check_single_posts: Vec<_> = requests
            .iter()
            .filter(|req| req.method == "POST" && req.path == "/do/off/ui/auth/login/checkSingle")
            .collect();
        assert_eq!(
            check_single_posts.len(),
            5,
            "expected 5 checkSingle POSTs (Portal, Electricity, CampusCard, Sports, DiscoverLib), got {}",
            check_single_posts.len()
        );

        let expected_fp_part = format!(
            "Content-Disposition: form-data; name=\"fingerPrint\"\r\n\r\n{expected_fp}\r\n"
        );
        for (idx, post) in check_single_posts.iter().enumerate() {
            assert!(
                post.body.contains(&expected_fp_part),
                "checkSingle POST #{idx} missing exact shared fingerPrint field; body={:?}",
                post.body
            );
            assert!(
                post.headers_lower.contains("jsessionid=shared-sso-jar-cookie")
                    && post.headers_lower.contains("tgc=shared-tgc-ticket"),
                "checkSingle POST #{idx} did not reuse shared CookieJar; headers={}",
                post.headers_lower
            );
        }
    }

    #[test]
    fn account_sessions_does_not_report_authenticated_while_service_second_factor_pending() {
        let temp_root =
            std::env::temp_dir().join(format!("thukit-acct-sessions-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&temp_root).expect("create temp root");

        let mut runtime = CampusRuntime::new_with_stage_mode(
            "2025-2026-2".to_owned(),
            false,
            temp_root.join("cache.json").to_string_lossy().into_owned(),
            false,
            false,
            Some(temp_root.clone()),
            None,
            None,
        )
        .expect("build runtime");

        let user = UserIdentity {
            username: "2024000001".to_owned(),
            display_name: None,
        };
        runtime
            .coordinator
            .begin_authentication(ServiceId::Identity)
            .expect("begin auth");
        runtime
            .coordinator
            .mark_authenticated(ServiceId::Identity, user, None, None, None)
            .expect("mark authenticated");

        runtime.service_second_factor = Some(PendingServiceSecondFactor {
            target: ServiceSecondFactorTarget::CampusCard,
            challenge: crate::protocol::SecondFactorChallenge {
                methods: vec![SecondFactorMethod::Mobile],
                masked_phone: Some("138****0000".to_owned()),
                expires_at: None,
            },
        });

        let pending_sessions = runtime.account_sessions();
        assert_ne!(
            pending_sessions.identity.state, "authenticated",
            "account_sessions must not emit state=authenticated while service 2FA is pending"
        );
        assert_eq!(pending_sessions.identity.state, "needs_interaction");
        assert_eq!(
            pending_sessions.identity.second_factor_methods,
            vec!["mobile".to_owned()]
        );
        assert!(!pending_sessions.identity.overview_available);

        runtime.service_second_factor = None;
        let ready_sessions = runtime.account_sessions();
        assert_eq!(ready_sessions.identity.state, "authenticated");
        assert!(ready_sessions.identity.second_factor_methods.is_empty());
        assert!(ready_sessions.identity.masked_phone.is_none());

        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn portal_roam_login_input_includes_single_login_device_name_fp3_and_hidden_fields() {
        let hidden = vec![
            crate::identity::LoginFormHiddenField::new("_csrf", "csrf-tok-123"),
            crate::identity::LoginFormHiddenField::new("dynamic_key", "dyn-val-456"),
        ];
        let input = portal_roam_login_input(
            "2023010001",
            "04deadbeef",
            "0123456789abcdef0123456789abcdef",
            "persisted-fp3-value",
            &hidden,
        );
        let profile = IdentityLoginProfile::new(
            PORTAL_ID_APP_ID,
            "/do/off/ui/auth/login/form/{appId}/0",
            LoginFormProfile::new(
                "/do/off/ui/auth/login/check",
                FormEncoding::UrlEncoded,
                LoginFormFields::common(),
            ),
            SecondAuthProfile::new(
                "/b/doubleAuth/login",
                "type",
                "action",
                Vec::new(),
                SecondAuthActions::new(None, None, None, None),
            ),
        );
        let client = IdentityClient::new(
            IdentityClientConfig::new("https://id.tsinghua.edu.cn", profile)
                .expect("identity config"),
        )
        .expect("identity client");
        let form = client
            .build_urlencoded_login_form(input)
            .expect("urlencoded roam form");
        let dummy_url = Url::parse(&format!("https://example.invalid/?{}", form.encoded_body()))
            .expect("parse form query");
        let parsed: BTreeMap<String, String> = dummy_url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();

        assert_eq!(parsed.get("singleLogin").map(String::as_str), Some("on"));
        assert_eq!(
            parsed.get("deviceName").map(String::as_str),
            Some(DEFAULT_DEVICE_NAME)
        );
        assert_eq!(
            parsed.get("fingerPrint").map(String::as_str),
            Some("0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            parsed.get("fingerGenPrint3").map(String::as_str),
            Some("persisted-fp3-value")
        );
        assert_eq!(parsed.get("_csrf").map(String::as_str), Some("csrf-tok-123"));
        assert_eq!(
            parsed.get("dynamic_key").map(String::as_str),
            Some("dyn-val-456")
        );
    }

    #[tokio::test]
    async fn no_redirect_client_uses_transport_user_agent_across_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let recorded: Arc<Mutex<Vec<RecordedHttpRequest>>> = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = Arc::clone(&recorded);
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                if let Some(req) = read_http_request(&mut socket).await {
                    let path = req.path.clone();
                    rec_clone.lock().unwrap().push(req);
                    let resp = if path == "/do/off/ui/auth/login/redirect2Jsp" {
                        format!(
                            "HTTP/1.1 302 Found\r\nLocation: http://{addr}/do/off/ui/auth/login/form/ALL_ZHJW/0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                    } else {
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_owned()
                    };
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                }
            }
        });

        let custom_ua = "Mozilla/5.0 (Test-Consistent-UA)";
        let profile = IdentityLoginProfile::new(
            PORTAL_ID_APP_ID,
            "/do/off/ui/auth/login/form/{appId}/0",
            LoginFormProfile::new(
                "/do/off/ui/auth/login/check",
                FormEncoding::UrlEncoded,
                LoginFormFields::common(),
            ),
            SecondAuthProfile::new(
                "/b/doubleAuth/login",
                "type",
                "action",
                Vec::new(),
                SecondAuthActions::new(None, None, None, None),
            ),
        );
        let client = IdentityClient::new(
            IdentityClientConfig::new(format!("http://{addr}"), profile).expect("identity config"),
        )
        .expect("identity client");
        let exec = IdentityExecutionClient::new(client, custom_ua).expect("exec client");
        assert_eq!(exec.transport().user_agent(), custom_ua);
        let resp = exec
            .fetch_redirect(&format!("http://{addr}/do/off/ui/auth/login/redirect2Jsp"))
            .await
            .expect("fetch redirect");
        assert_eq!(resp.status, reqwest::StatusCode::OK);
        server.abort();

        let reqs = recorded.lock().unwrap().clone();
        assert_eq!(reqs.len(), 2);
        for (idx, req) in reqs.iter().enumerate() {
            assert!(
                req.headers_lower
                    .contains(&format!("user-agent: {}", custom_ua.to_ascii_lowercase())),
                "request #{idx} should carry transport UA `{custom_ua}`, got headers:\n{}",
                req.headers_lower
            );
            assert!(
                !req.headers_lower.contains("thyou/identity"),
                "request #{idx} must not send hardcoded THYou/identity UA"
            );
        }
    }
}
