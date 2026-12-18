//! Application-owned tracing, with a deny-by-default field boundary.
//! Never record arguments, URLs, headers, bodies, usernames or credentials.
use chrono::{SecondsFormat, Utc};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fmt,
    fs::{self, File, OpenOptions},
    future::Future,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};
use tracing::{
    Dispatch, Event, Instrument, Level, Metadata, Subscriber,
    field::{Field, Visit},
};
use tracing_appender::non_blocking::{NonBlocking, NonBlockingBuilder, WorkerGuard};
use tracing_subscriber::{Layer, layer::Context, prelude::*, registry::LookupSpan};

const NOISY_THIRD_PARTY_CRATES: &[&str] = &[
    "hyper",
    "hyper_util",
    "reqwest",
    "rustls",
    "h2",
    "mio",
    "tokio",
    "want",
    "tower",
];

#[allow(dead_code)]
#[path = "telemetry_labels.rs"]
mod labels;
#[path = "telemetry_timing.rs"]
pub mod timing;
static IDS: AtomicU64 = AtomicU64::new(1);
static REQUESTS: AtomicU64 = AtomicU64::new(0);

/// A WebVPN site mapping consists of the public fixed IV followed by a hex
/// encoded host selector. It is not a URL or session ticket. The narrow form
/// is used only to diagnose a blocked INFO news redirect.
pub(crate) fn safe_webvpn_mapping_id(value: &str) -> bool {
    const IV: &str = "77726476706e69737468656265737421";
    value.starts_with(IV)
        && (64..=96).contains(&value.len())
        && value.len() % 2 == 0
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}
pub(crate) fn next_id() -> u64 {
    IDS.fetch_add(1, Ordering::Relaxed)
}

fn write_json_buffered(writer: &mut impl Write, value: &impl serde::Serialize) -> io::Result<()> {
    let mut buffered = BufWriter::with_capacity(64 * 1024, writer);
    serde_json::to_writer_pretty(&mut buffered, value)?;
    buffered.write_all(b"\n")?;
    buffered.flush()
}

pub(crate) fn diagnostic_reason(error: &str) -> &'static str {
    // Only copy an already source-owned fixed diagnostic code, never raw
    // URL/body text. The public UI message may carry this code in parentheses.
    if let Some(start) = error.find('（')
        && let Some(end) = error[start + '（'.len_utf8()..].find('）')
    {
        let code = &error[start + '（'.len_utf8()..start + '（'.len_utf8() + end];
        if let Some(known) = labels::REASONS
            .iter()
            .chain(labels::DIAGNOSTIC_REASONS.iter())
            .copied()
            .find(|known| *known == code)
        {
            return known;
        }
    }
    match error {
        "统一认证需要图形验证码，当前密码登录未完成" => {
            return "image_captcha_required";
        }
        "统一认证登录会话已失效，请重新发起登录" => {
            return "identity_session_invalid";
        }
        "统一认证未通过，具体原因待确认，请查看认证诊断" => {
            return "identity_login_rejected";
        }
        _ => {}
    }
    if error.contains("验证码错误") || error.contains("verification code was rejected") {
        return "verification_code_rejected";
    }
    if error.contains("密码错误") || error.contains("用户名或密码错误") {
        return "credentials_rejected";
    }
    labels::REASONS
        .iter()
        .chain(labels::DIAGNOSTIC_REASONS.iter())
        .copied()
        .find(|reason| *reason == error)
        .unwrap_or_else(|| crate::live_validation::error_reason(error))
}

pub(crate) struct HttpTrace {
    id: u64,
    endpoint: &'static str,
    method: &'static str,
    start: Instant,
    dispatched_at: Option<Instant>,
    collector: Option<timing::Collector>,
    done: bool,
}
impl HttpTrace {
    pub(crate) fn begin(request: &reqwest::Request) -> Self {
        let trace = Self {
            id: next_id(),
            endpoint: endpoint(request.url()),
            method: method(request.method()),
            start: Instant::now(),
            dispatched_at: None,
            collector: timing::Collector::current(),
            done: false,
        };
        tracing::trace!(target:"thukit::http",event="request_queued",request_id=trace.id,endpoint=trace.endpoint,method=trace.method,loopback=crate::request_gate::is_loopback(request.url()));
        trace
    }
    pub(crate) fn waited(&self, queue: std::time::Duration, rate: std::time::Duration) {
        if let Some(c) = &self.collector {
            c.phase(timing::Phase::GateQueue, queue);
            c.phase(timing::Phase::RateLimit, rate);
        }
        tracing::trace!(target:"thukit::http",event="request_wait_finished",request_id=self.id,
            endpoint=self.endpoint,gate_queue_us=timing::micros(queue),rate_limit_us=timing::micros(rate));
    }
    pub(crate) fn dispatched(&mut self) {
        self.dispatched_at = Some(Instant::now());
        if let Some(c) = &self.collector {
            c.update(|m| m.requests += 1);
        }
        REQUESTS.fetch_add(1, Ordering::Relaxed);
        tracing::trace!(target:"thukit::http",event="request_dispatched",request_id=self.id,endpoint=self.endpoint,method=self.method,wait_ms=self.start.elapsed().as_millis() as u64);
    }
    pub(crate) fn finish(&mut self, result: &mut Result<reqwest::Response, reqwest::Error>) {
        self.done = true;
        let elapsed = self.start.elapsed();
        let duration_ms = elapsed.as_millis() as u64;
        let headers = self
            .dispatched_at
            .map_or(std::time::Duration::ZERO, |at| at.elapsed());
        if let Some(c) = &self.collector {
            c.phase(timing::Phase::ResponseHeaders, headers);
            c.update(|m| {
                if result.is_ok() {
                    m.responses += 1;
                } else {
                    m.transport_failures += 1;
                }
            });
        }
        tracing::trace!(target:"thukit::http",event="request_timing",request_id=self.id,
            endpoint=self.endpoint,method=self.method,headers_us=timing::micros(headers),
            duration_us=timing::micros(elapsed),outcome=if result.is_ok() {"success"} else {"failed"});
        match result {
            Ok(response) => {
                response.extensions_mut().insert(timing::ResponseStamp {
                    request_id: self.id,
                    endpoint: self.endpoint,
                    collector: self.collector.clone(),
                });
                let http_status = response.status().as_u16();
                let redirect_present = response.headers().contains_key(reqwest::header::LOCATION);
                let cookie_updated = response.headers().contains_key(reqwest::header::SET_COOKIE);
                let bytes = response.content_length().unwrap_or(0);
                if response.status().is_client_error() || response.status().is_server_error() {
                    tracing::warn!(target:"thukit::http",event="response_headers",request_id=self.id,endpoint=self.endpoint,method=self.method,http_status,redirect_present,cookie_updated,bytes,duration_ms);
                } else {
                    tracing::debug!(target:"thukit::http",event="response_headers",request_id=self.id,endpoint=self.endpoint,method=self.method,http_status,redirect_present,cookie_updated,bytes,duration_ms);
                }
            }
            Err(error) => {
                let reason = if error.is_timeout() {
                    "timeout"
                } else if error.is_connect() {
                    "connect"
                } else if error.is_body() {
                    "body_read"
                } else {
                    "transport"
                };
                tracing::warn!(target:"thukit::http",event="request_failed",request_id=self.id,endpoint=self.endpoint,method=self.method,reason,duration_ms);
            }
        }
    }
}
impl Drop for HttpTrace {
    fn drop(&mut self) {
        if !self.done {
            if let Some(c) = &self.collector {
                c.update(|m| m.cancellations += 1);
            }
            tracing::warn!(target:"thukit::http",event="request_cancelled",request_id=self.id,endpoint=self.endpoint,duration_ms=self.start.elapsed().as_millis() as u64);
        }
    }
}

pub(crate) fn service_name(service: crate::protocol::ServiceId) -> &'static str {
    use crate::protocol::ServiceId::*;
    match service {
        Identity => "identity",
        Learn => "learn",
        Registrar => "registrar",
        Info => "info",
        Usereg => "usereg",
        Library => "library",
        CampusCard => "campus_card",
    }
}
pub(crate) fn state_name(state: crate::protocol::ServiceSessionState) -> &'static str {
    use crate::protocol::ServiceSessionState::*;
    match state {
        Anonymous => "anonymous",
        Authenticating => "authenticating",
        RequiresSecondFactor => "requires_second_factor",
        Authenticated => "authenticated",
        Expired => "expired",
    }
}
pub fn request_count() -> u64 {
    REQUESTS.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verbosity {
    Off,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}
impl Verbosity {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        match value.to_ascii_lowercase().as_str() {
            "off" => Ok(Self::Off),
            "error" => Ok(Self::Error),
            "warn" => Ok(Self::Warn),
            "info" => Ok(Self::Info),
            "debug" => Ok(Self::Debug),
            "trace" => Ok(Self::Trace),
            _ => Err("invalid_log_level"),
        }
    }
    fn permits(self, level: &Level) -> bool {
        let level = match *level {
            Level::ERROR => Self::Error,
            Level::WARN => Self::Warn,
            Level::INFO => Self::Info,
            Level::DEBUG => Self::Debug,
            Level::TRACE => Self::Trace,
        };
        self >= level
    }
}

#[derive(Clone, Debug)]
pub struct LogConfig {
    pub level: Verbosity,
    pub modules: BTreeMap<String, Verbosity>,
    pub console: bool,
    pub max_file_bytes: u64,
    pub retained_files: usize,
}
impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: Verbosity::Info,
            modules: BTreeMap::new(),
            console: false,
            max_file_bytes: 4 * 1024 * 1024,
            retained_files: 4,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EngineLogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl From<EngineLogLevel> for Verbosity {
    fn from(value: EngineLogLevel) -> Self {
        match value {
            EngineLogLevel::Trace => Self::Trace,
            EngineLogLevel::Debug => Self::Debug,
            EngineLogLevel::Info => Self::Info,
            EngineLogLevel::Warn => Self::Warn,
            EngineLogLevel::Error => Self::Error,
        }
    }
}

impl From<&Level> for EngineLogLevel {
    fn from(value: &Level) -> Self {
        match *value {
            Level::ERROR => Self::Error,
            Level::WARN => Self::Warn,
            Level::INFO => Self::Info,
            Level::DEBUG => Self::Debug,
            Level::TRACE => Self::Trace,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineLogRecord {
    pub seq: u64,
    pub timestamp_ms: i64,
    pub level: EngineLogLevel,
    pub source: String,
    pub target: String,
    pub message: String,
    pub fields_json: Option<String>,
}

pub type EngineLogSink = Box<dyn Fn(EngineLogRecord) + Send + Sync + 'static>;

fn is_first_party_target(target: &str) -> bool {
    matches!(target, "thukit" | "thukit_engine" | "thukit_sdk" | "thukit_ffi")
        || target.starts_with("thukit::")
        || target.starts_with("thukit_engine::")
        || target.starts_with("thukit_sdk::")
        || target.starts_with("thukit_ffi::")
}

fn is_noisy_third_party_target(target: &str) -> bool {
    NOISY_THIRD_PARTY_CRATES.iter().any(|crate_name| {
        target == *crate_name
            || target
                .strip_prefix(crate_name)
                .is_some_and(|rest| rest.starts_with("::"))
    })
}

pub fn normalize_log_target(target: &str) -> String {
    if let Some(rest) = target.strip_prefix("thukit_engine::") {
        format!("thukit::{rest}")
    } else if target == "thukit_engine" {
        "thukit".to_owned()
    } else {
        target.to_owned()
    }
}

fn match_override(target: &str, overrides: &BTreeMap<String, Verbosity>) -> Option<Verbosity> {
    if overrides.is_empty() {
        return None;
    }
    let normalized = normalize_log_target(target);
    let short_module = normalized.strip_prefix("thukit::");

    let mut best_len = 0usize;
    let mut best_level = None;

    for (pattern, &level) in overrides {
        let p = pattern.trim();
        if p.is_empty() {
            continue;
        }
        let matched = target == p
            || normalized == p
            || target
                .strip_prefix(p)
                .is_some_and(|rest| rest.starts_with("::"))
            || normalized
                .strip_prefix(p)
                .is_some_and(|rest| rest.starts_with("::"))
            || short_module.is_some_and(|m| {
                m == p
                    || m.strip_prefix(p)
                        .is_some_and(|rest| rest.starts_with("::"))
            });
        if matched && p.len() >= best_len {
            best_len = p.len();
            best_level = Some(level);
        }
    }
    best_level
}

fn target_enabled(
    target: &str,
    level: &Level,
    is_span: bool,
    default_level: Verbosity,
    overrides: &BTreeMap<String, Verbosity>,
) -> bool {
    if let Some(override_level) = match_override(target, overrides) {
        if override_level == Verbosity::Off {
            return false;
        }
        return is_span || override_level.permits(level);
    }
    if is_noisy_third_party_target(target) || !is_first_party_target(target) {
        return false;
    }
    if default_level == Verbosity::Off {
        return false;
    }
    is_span || default_level.permits(level)
}

impl LogConfig {
    /// Examples: `info`, `debug,http=trace,auth=debug`, `info,thukit_engine::service_cache=debug`.
    pub fn parse(spec: &str, console: bool) -> Result<Self, &'static str> {
        let mut config = Self {
            console,
            ..Default::default()
        };
        if spec.is_empty() || spec.len() > 512 {
            return Err("invalid_log_filter");
        }
        for (i, part) in spec.split(',').enumerate() {
            let part = part.trim();
            if let Some((module, level)) = part.split_once('=') {
                let module = module.trim();
                if module.is_empty()
                    || !module
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':' || b == b'-')
                {
                    return Err("unknown_log_module");
                }
                config
                    .modules
                    .insert(module.into(), Verbosity::parse(level.trim())?);
            } else if i == 0 {
                config.level = Verbosity::parse(part)?;
            } else {
                return Err("invalid_log_filter");
            }
        }
        Ok(config)
    }
    pub fn enabled(&self, meta: &Metadata<'_>) -> bool {
        target_enabled(
            meta.target(),
            meta.level(),
            meta.is_span(),
            self.level,
            &self.modules,
        )
    }
}

/// Only new private directories/files owned by this workflow are created.
/// Existing symlink destinations are rejected, never followed or chmod'd.
pub fn private_dir(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err(io::Error::other("unsafe_output_directory"));
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(path)?;
        }
        Err(e) => return Err(e),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::other("output_directory_not_private"));
        }
    }
    Ok(())
}
pub fn new_private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).read(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
pub fn write_private_json(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("invalid_report_path"))?;
    private_dir(parent)?;
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink() || !m.is_file()) {
        return Err(io::Error::other("unsafe_report_path"));
    }
    let tmp = parent.join(format!(".report-{}.tmp", uuid::Uuid::new_v4().simple()));
    let result = (|| {
        let mut file = new_private_file(&tmp)?;
        // serde emits many tiny writes for pretty JSON. Buffer them without
        // weakening the sync-before-rename checkpoint or error cleanup.
        write_json_buffered(&mut file, value)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

struct RollingWriter {
    directory: PathBuf,
    stem: &'static str,
    max: u64,
    keep: usize,
    index: u64,
    size: u64,
    file: File,
    paths: VecDeque<PathBuf>,
    failed: Arc<AtomicBool>,
}
impl RollingWriter {
    fn new(
        directory: &Path,
        stem: &'static str,
        config: &LogConfig,
        failed: Arc<AtomicBool>,
    ) -> io::Result<Self> {
        let path = directory.join(format!("{stem}.000001.jsonl"));
        let file = new_private_file(&path)?;
        Ok(Self {
            directory: directory.into(),
            stem,
            max: config.max_file_bytes,
            keep: config.retained_files,
            index: 1,
            size: 0,
            file,
            paths: VecDeque::from([path]),
            failed,
        })
    }
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.size > 0 && self.size.saturating_add(bytes.len() as u64) > self.max {
            self.file.flush()?;
            self.index += 1;
            let path = self
                .directory
                .join(format!("{}.{:06}.jsonl", self.stem, self.index));
            self.file = new_private_file(&path)?;
            self.paths.push_back(path);
            self.size = 0;
            while self.paths.len() > self.keep {
                if let Some(old) = self.paths.pop_front() {
                    fs::remove_file(old)?;
                }
            }
        }
        self.file.write_all(bytes)?;
        self.file.flush()?;
        self.size += bytes.len() as u64;
        Ok(())
    }
}
impl Write for RollingWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if let Err(e) = self.append(bytes) {
            self.failed.store(true, Ordering::Relaxed);
            return Err(e);
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

const SENSITIVE_KEY_SUBSTRINGS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "cookie",
    "set_cookie",
    "authorization",
    "ticket",
    "csrf",
    "session",
    "jsessionid",
    "body",
    "html",
    "username",
    "phone",
    "id_card",
    "card_no",
];

const SAFE_METADATA_KEYS: &[&str] = &[
    "cookie_updated",
    "csrf_present",
    "ticket_present",
    "session_recovery_us",
    "body_read_us",
    "binary_body_bytes",
    "body_shape",
    "decoded_text_bytes",
];

const MAX_LOG_VALUE_CHARS: usize = 512;

pub fn is_sensitive_log_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if SAFE_METADATA_KEYS.contains(&lower.as_str()) {
        return false;
    }
    SENSITIVE_KEY_SUBSTRINGS
        .iter()
        .any(|needle| lower.contains(needle))
}

fn is_query_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(b, b'#' | b'"' | b'\'' | b')' | b']' | b'}' | b'>' | b',')
}

fn is_token_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b';' | b',' | b'"' | b'\'' | b')' | b']' | b'}' | b'>' | b'\r' | b'\n'
        )
}

fn strip_url_query_strings(input: &str) -> String {
    if !input.contains('?') {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'?' {
            let query_start = i + 1;
            let mut query_end = query_start;
            while query_end < bytes.len() && !is_query_delimiter(bytes[query_end]) {
                query_end += 1;
            }
            let query_slice = &input[query_start..query_end];
            let preceded_by_url_char = i > 0
                && !bytes[i - 1].is_ascii_whitespace()
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b'/' | b'.' | b'-' | b'_'));
            if !query_slice.is_empty()
                && query_slice != "[REDACTED]"
                && (query_slice.contains('=') || preceded_by_url_char)
            {
                out.push_str("?[REDACTED]");
                i = query_end;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn mask_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    if !lower.contains("bearer ") {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let word_boundary = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if word_boundary && lower_bytes[i..].starts_with(b"bearer ") {
            out.push_str(&input[i..i + 7]);
            let mut j = i + 7;
            while j < bytes.len() && bytes[j] == b' ' {
                out.push(' ');
                j += 1;
            }
            let token_start = j;
            while j < bytes.len() && !is_token_delimiter(bytes[j]) {
                j += 1;
            }
            if j > token_start {
                out.push_str("[REDACTED]");
            }
            i = j;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn mask_header_line(input: &str, header_lower: &str, forbid_preceding_hyphen: bool) -> String {
    let lower = input.to_ascii_lowercase();
    if !lower.contains(header_lower) {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let lower_bytes = lower.as_bytes();
    let needle = header_lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let boundary_ok = if i == 0 {
            true
        } else {
            let prev = bytes[i - 1];
            !prev.is_ascii_alphanumeric() && (!forbid_preceding_hyphen || prev != b'-')
        };
        if boundary_ok && lower_bytes[i..].starts_with(needle) {
            out.push_str(&input[i..i + needle.len()]);
            let mut j = i + needle.len();
            while j < bytes.len() && bytes[j] != b'\r' && bytes[j] != b'\n' {
                j += 1;
            }
            out.push_str(" [REDACTED]");
            i = j;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn scrub_log_value(raw: &str) -> String {
    let s = mask_header_line(raw, "set-cookie:", false);
    let s = mask_header_line(&s, "cookie:", true);
    let s = mask_bearer_tokens(&s);
    let s = strip_url_query_strings(&s);
    if s.chars().count() > MAX_LOG_VALUE_CHARS {
        let mut truncated: String = s.chars().take(MAX_LOG_VALUE_CHARS - 3).collect();
        truncated.push_str("...");
        truncated
    } else {
        s
    }
}

#[derive(Default, Clone)]
struct RedactedFields {
    message: Option<String>,
    values: Map<String, Value>,
    redacted: usize,
}

impl RedactedFields {
    fn record_redacted(&mut self, name: &str) {
        self.values
            .insert(name.to_owned(), Value::String("[REDACTED]".to_owned()));
        self.redacted += 1;
    }
}

impl Visit for RedactedFields {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            let scrubbed = scrub_log_value(value);
            if scrubbed != value {
                self.redacted += 1;
            }
            self.message = Some(scrubbed);
            return;
        }
        if is_sensitive_log_key(field.name()) {
            self.record_redacted(field.name());
            return;
        }
        let scrubbed = scrub_log_value(value);
        if scrubbed != value {
            self.redacted += 1;
        }
        self.values
            .insert(field.name().to_owned(), Value::String(scrubbed));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        if is_sensitive_log_key(field.name()) {
            self.record_redacted(field.name());
        } else {
            self.values.insert(field.name().to_owned(), json!(value));
        }
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        if is_sensitive_log_key(field.name()) {
            self.record_redacted(field.name());
        } else {
            self.values.insert(field.name().to_owned(), json!(value));
        }
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        if is_sensitive_log_key(field.name()) {
            self.record_redacted(field.name());
        } else {
            self.values
                .insert(field.name().to_owned(), json!(value.to_string()));
        }
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        if is_sensitive_log_key(field.name()) {
            self.record_redacted(field.name());
        } else {
            self.values
                .insert(field.name().to_owned(), json!(value.to_string()));
        }
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        if is_sensitive_log_key(field.name()) {
            self.record_redacted(field.name());
        } else {
            self.values.insert(field.name().to_owned(), json!(value));
        }
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        if is_sensitive_log_key(field.name()) {
            self.record_redacted(field.name());
        } else {
            self.values.insert(field.name().to_owned(), json!(value));
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            let formatted = format!("{value:?}");
            let scrubbed = scrub_log_value(&formatted);
            if scrubbed != formatted {
                self.redacted += 1;
            }
            self.message = Some(scrubbed);
            return;
        }
        if is_sensitive_log_key(field.name()) {
            self.record_redacted(field.name());
            return;
        }
        let formatted = format!("{value:?}");
        let scrubbed = scrub_log_value(&formatted);
        if scrubbed != formatted {
            self.redacted += 1;
        }
        self.values
            .insert(field.name().to_owned(), Value::String(scrubbed));
    }
}

fn summarize_event_message(
    explicit_message: Option<String>,
    fields: &Map<String, Value>,
    fallback_name: &str,
) -> String {
    if let Some(msg) = explicit_message
        && !msg.is_empty()
    {
        return msg;
    }
    let Some(event_name) = fields.get("event").and_then(Value::as_str) else {
        return fallback_name.to_owned();
    };
    let mut parts = vec![event_name.to_owned()];
    for key in [
        "service",
        "operation",
        "endpoint",
        "method",
        "http_status",
        "outcome",
        "reason",
        "duration_ms",
    ] {
        if let Some(val) = fields.get(key) {
            match val {
                Value::String(s) if !s.is_empty() => parts.push(format!("{key}={s}")),
                Value::Number(n) => parts.push(format!("{key}={n}")),
                Value::Bool(b) => parts.push(format!("{key}={b}")),
                _ => {}
            }
        }
    }
    parts.join(" ")
}

struct FilterState {
    level: Verbosity,
    overrides: BTreeMap<String, Verbosity>,
}

struct GlobalLogHub {
    filter: RwLock<FilterState>,
    sink: Mutex<Option<EngineLogSink>>,
    sequence: AtomicU64,
}

impl GlobalLogHub {
    fn new(level: Verbosity) -> Self {
        Self {
            filter: RwLock::new(FilterState {
                level,
                overrides: BTreeMap::new(),
            }),
            sink: Mutex::new(None),
            sequence: AtomicU64::new(1),
        }
    }

    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        let guard = self.filter.read().unwrap_or_else(|e| e.into_inner());
        target_enabled(
            meta.target(),
            meta.level(),
            meta.is_span(),
            guard.level,
            &guard.overrides,
        )
    }

    fn has_sink(&self) -> bool {
        self.sink
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
}

struct AppBridgeLayer {
    hub: Arc<GlobalLogHub>,
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for AppBridgeLayer {
    fn enabled(&self, meta: &Metadata<'_>, _: Context<'_, S>) -> bool {
        self.hub.enabled(meta)
    }

    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        let mut fields = RedactedFields::default();
        attrs.record(&mut fields);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(fields);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        if !self.hub.enabled(event.metadata()) {
            return;
        }
        let mut event_fields = RedactedFields::default();
        event.record(&mut event_fields);

        let mut merged = Map::new();
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                if let Some(span_fields) = span.extensions().get::<RedactedFields>() {
                    for (k, v) in &span_fields.values {
                        merged.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        for (k, v) in event_fields.values {
            merged.insert(k, v);
        }

        let message = summarize_event_message(
            event_fields.message,
            &merged,
            event.metadata().name(),
        );
        let fields_json = if merged.is_empty() {
            None
        } else {
            serde_json::to_string(&merged).ok()
        };

        let record = EngineLogRecord {
            seq: self.hub.sequence.fetch_add(1, Ordering::Relaxed),
            timestamp_ms: Utc::now().timestamp_millis(),
            level: EngineLogLevel::from(event.metadata().level()),
            source: "rust".to_owned(),
            target: normalize_log_target(event.metadata().target()),
            message,
            fields_json,
        };

        let sink_guard = self.hub.sink.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(sink) = sink_guard.as_ref() {
            sink(record);
        }
    }
}

static GLOBAL_HUB: OnceLock<Arc<GlobalLogHub>> = OnceLock::new();
static GLOBAL_SUBSCRIBER: OnceLock<()> = OnceLock::new();

fn global_hub() -> &'static Arc<GlobalLogHub> {
    GLOBAL_HUB.get_or_init(|| Arc::new(GlobalLogHub::new(Verbosity::Info)))
}

/// Attaches (or hot-swaps) the app/Dart log sink and ensures the single
/// process-wide tracing subscriber is installed.
pub fn attach_app_log_sink(level: EngineLogLevel, sink: EngineLogSink) {
    let hub = global_hub();
    {
        let mut filter = hub.filter.write().unwrap_or_else(|e| e.into_inner());
        filter.level = Verbosity::from(level);
    }
    {
        let mut guard = hub.sink.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(sink);
    }
    GLOBAL_SUBSCRIBER.get_or_init(|| {
        let dispatch = Dispatch::new(
            tracing_subscriber::registry().with(AppBridgeLayer {
                hub: Arc::clone(hub),
            }),
        );
        let _ = tracing::dispatcher::set_global_default(dispatch);
    });
    tracing::callsite::rebuild_interest_cache();
}

/// Detaches the active app/Dart log sink without removing the global subscriber.
pub fn detach_app_log_sink() {
    if let Some(hub) = GLOBAL_HUB.get() {
        let mut guard = hub.sink.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }
}

/// Returns true when an app/Dart log sink is currently attached.
pub fn is_app_log_sink_attached() -> bool {
    GLOBAL_HUB.get().is_some_and(|hub| hub.has_sink())
}

/// Dynamically updates the global app log level and optional per-module overrides.
pub fn set_app_log_level(
    level: EngineLogLevel,
    module_overrides: Option<HashMap<String, EngineLogLevel>>,
) {
    let hub = global_hub();
    {
        let mut filter = hub.filter.write().unwrap_or_else(|e| e.into_inner());
        filter.level = Verbosity::from(level);
        if let Some(overrides) = module_overrides {
            filter.overrides = overrides
                .into_iter()
                .map(|(k, v)| (k, Verbosity::from(v)))
                .collect();
        }
    }
    tracing::callsite::rebuild_interest_cache();
}

struct SafeLayer {
    origin: Instant,
    config: LogConfig,
    run_id: String,
    events: NonBlocking,
    sequence: AtomicU64,
    failed: Arc<AtomicBool>,
    failed_reported: AtomicBool,
}
impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for SafeLayer {
    fn enabled(&self, meta: &Metadata<'_>, _: Context<'_, S>) -> bool {
        self.config.enabled(meta)
    }
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        let mut fields = RedactedFields::default();
        attrs.record(&mut fields);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(fields);
        }
    }
    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        if !self.config.enabled(event.metadata()) {
            return;
        }
        let mut fields = RedactedFields::default();
        event.record(&mut fields);
        let mut spans = Vec::new();
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                if let Some(safe) = span.extensions().get::<RedactedFields>() {
                    spans.push(Value::Object(safe.values.clone()));
                }
            }
        }
        let target = normalize_log_target(event.metadata().target());
        let module = target.strip_prefix("thukit::").unwrap_or(target.as_str());
        let message = summarize_event_message(fields.message, &fields.values, event.metadata().name());
        let value = json!({
            "schema": 1,
            "elapsed_us": timing::micros(self.origin.elapsed()),
            "version": env!("CARGO_PKG_VERSION"),
            "timestamp": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            "run_id": self.run_id,
            "sequence": self.sequence.fetch_add(1, Ordering::Relaxed),
            "pid": std::process::id(),
            "level": event.metadata().level().as_str(),
            "target": target,
            "module": module,
            "message": message,
            "fields": fields.values,
            "redacted_fields": fields.redacted,
            "spans": spans
        });
        if let Ok(mut bytes) = serde_json::to_vec(&value) {
            bytes.push(b'\n');
            let _ = self.events.clone().write_all(&bytes);
        }
        if self.config.console && *event.metadata().level() <= Level::INFO {
            let f = &value["fields"];
            let _ = writeln!(
                io::stderr(),
                "[{}][{}] {} {} {} {}ms",
                event.metadata().level(),
                module,
                f["operation"].as_str().or(f["case"].as_str()).unwrap_or(""),
                f["event"].as_str().unwrap_or(""),
                f["reason"].as_str().or(f["outcome"].as_str()).unwrap_or(""),
                f["duration_ms"].as_u64().unwrap_or(0)
            );
        }
        if self.failed.load(Ordering::Relaxed)
            && !self.failed_reported.swap(true, Ordering::Relaxed)
        {
            let _ = writeln!(
                io::stderr(),
                "[ERROR][storage] log_write_failed; detailed logs may be incomplete"
            );
        }
    }
}

/// Keep this guard alive until the CLI exits. Dropping flushes the queue.
pub struct LogSession {
    pub directory: PathBuf,
    pub run_id: String,
    pub dispatch: Dispatch,
    guard: Option<WorkerGuard>,
    failed: Arc<AtomicBool>,
    _lock: File,
}
impl LogSession {
    pub fn start(root: &Path, config: LogConfig) -> io::Result<Self> {
        if !(1024..=64 * 1024 * 1024).contains(&config.max_file_bytes)
            || !(1..=16).contains(&config.retained_files)
        {
            return Err(io::Error::other("invalid_rotation_config"));
        }
        private_dir(root)?;
        let run_id = uuid::Uuid::new_v4().simple().to_string();
        let directory = root.join(format!("session-{run_id}"));
        private_dir(&directory)?;
        let lock = new_private_file(&directory.join(".active"))?;
        fs2::FileExt::try_lock_exclusive(&lock)?;
        prune_sessions(root, &directory, 5)?;
        let failed = Arc::new(AtomicBool::new(false));
        let (events, guard) = NonBlockingBuilder::default()
            .buffered_lines_limit(4096)
            .lossy(true)
            .thread_name("thudo-log-events")
            .finish(RollingWriter::new(
                &directory,
                "events",
                &config,
                failed.clone(),
            )?);
        let layer = SafeLayer {
            origin: Instant::now(),
            config,
            run_id: run_id.clone(),
            events,
            sequence: AtomicU64::new(1),
            failed: failed.clone(),
            failed_reported: AtomicBool::new(false),
        };
        let dispatch = Dispatch::new(tracing_subscriber::registry().with(layer));
        Ok(Self {
            directory,
            run_id,
            dispatch,
            guard: Some(guard),
            failed,
            _lock: lock,
        })
    }
    pub fn healthy(&self) -> bool {
        !self.failed.load(Ordering::Relaxed)
    }
    pub fn flush(&mut self) {
        self.guard.take();
    }
}

fn prune_sessions(root: &Path, current: &Path, keep: usize) -> io::Result<()> {
    let mut directories = fs::read_dir(root)?
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.strip_prefix("session-")
                .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                && entry
                    .file_type()
                    .is_ok_and(|t| t.is_dir() && !t.is_symlink())
        })
        .collect::<Vec<_>>();
    directories.sort_by_key(|d| d.metadata().and_then(|m| m.modified()).ok());
    let count = directories.len().saturating_sub(keep);
    for entry in directories.into_iter().take(count) {
        if entry.path() == current {
            continue;
        }
        let path = entry.path().join(".active");
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
            && let Ok(lock) = OpenOptions::new().read(true).write(true).open(path)
            && fs2::FileExt::try_lock_exclusive(&lock).is_ok()
        {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

static APP_LOGGER: OnceLock<Mutex<Option<LogSession>>> = OnceLock::new();
pub(crate) fn init_app_logging() {
    if is_app_log_sink_attached() {
        return;
    }
    let standalone_enabled = std::env::var("THUKIT_STANDALONE_FILE_LOG")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    if !standalone_enabled {
        return;
    }
    APP_LOGGER.get_or_init(|| {
        if is_app_log_sink_attached() {
            return Mutex::new(None);
        }
        let root = std::env::var_os("THUDO_LOG_DIR")
            .or_else(|| std::env::var_os("SHUIMULI_LOG_DIR"))
            .or_else(|| std::env::var_os("THYOU_LOG_DIR"))
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(PathBuf::from).map(|home| {
                    if cfg!(target_os = "macos") {
                        home.join("Library/Logs/THUdo")
                    } else {
                        home.join(".local/state/thudo/logs")
                    }
                })
            });
        let spec = std::env::var("THUDO_LOG")
            .or_else(|_| std::env::var("SHUIMULI_LOG"))
            .or_else(|_| std::env::var("THYOU_LOG"))
            .unwrap_or_else(|_| "info".into());
        let logger = root.and_then(|root| {
            LogConfig::parse(&spec, false)
                .ok()
                .and_then(|c| LogSession::start(&root, c).ok())
        });
        if let Some(log) = logger {
            if tracing::dispatcher::set_global_default(log.dispatch.clone()).is_ok() {
                return Mutex::new(Some(log));
            }
        }
        Mutex::new(None)
    });
}

pub(crate) fn observe<T, E: fmt::Display>(
    service: &'static str,
    operation: &'static str,
    future: impl Future<Output = Result<T, E>>,
) -> impl Future<Output = Result<T, E>> {
    // Box the operation before wrapping it in timing/task-local futures.
    // Boxing only the final observer still copies the complete operation
    // into each nested state machine during construction and polling. In
    // Debug, overview -> session recovery exhausted a default 2 MiB worker
    // stack even before the recovery gate could return without any I/O.
    let future = Box::pin(future);
    let operation_id = next_id();
    let span =
        tracing::info_span!(target:"thukit::api", "operation", operation, service, operation_id);
    Box::pin(
        async move {
            struct End {
                start: Instant,
                done: bool,
            }
            impl Drop for End {
                fn drop(&mut self) {
                    if !self.done {
                        tracing::warn!(
                            target: "thukit::api",
                            event = "operation_finished",
                            outcome = "cancelled",
                            duration_ms = self.start.elapsed().as_millis() as u64,
                        );
                    }
                }
            }
            let mut end = End {
                start: Instant::now(),
                done: false,
            };
            tracing::debug!(target: "thukit::api", event = "operation_started");
            let (result, metrics) = if timing::Collector::current().is_some() {
                (future.await, None)
            } else {
                let (result, metrics) = timing::capture(future).await;
                tracing::debug!(
                    target: "thukit::api",
                    event = "operation_timing",
                    request_count = metrics.requests,
                    gate_queue_us = metrics.phase_us(timing::Phase::GateQueue),
                    rate_limit_us = metrics.phase_us(timing::Phase::RateLimit),
                    headers_us = metrics.phase_us(timing::Phase::ResponseHeaders),
                    body_read_us = metrics.phase_us(timing::Phase::ResponseBody),
                    decode_us = metrics.phase_us(timing::Phase::Decode),
                    cache_read_us = metrics.phase_us(timing::Phase::CacheRead),
                    cache_write_us = metrics.phase_us(timing::Phase::CacheWrite),
                    auth_bootstrap_us = metrics.phase_us(timing::Phase::AuthBootstrap),
                    service_handoff_us = metrics.phase_us(timing::Phase::ServiceHandoff),
                    session_recovery_us = metrics.phase_us(timing::Phase::SessionRecovery),
                    decoded_text_bytes = metrics.decoded_text_bytes,
                    binary_body_bytes = metrics.binary_body_bytes,
                    cache_hits = metrics.cache_hits,
                    cache_misses = metrics.cache_misses,
                );
                (result, Some(metrics))
            };
            end.done = true;
            let duration_ms = end.start.elapsed().as_millis() as u64;
            let request_count = metrics.as_ref().map_or(0, |m| m.requests);
            let cache_hits = metrics.as_ref().map_or(0, |m| m.cache_hits);
            let cache_misses = metrics.as_ref().map_or(0, |m| m.cache_misses);
            match &result {
                Ok(_) => tracing::info!(
                    target: "thukit::api",
                    event = "operation_finished",
                    outcome = "success",
                    duration_ms,
                    request_count,
                    cache_hits,
                    cache_misses,
                ),
                Err(error) => {
                    let text = error.to_string();
                    let reason = diagnostic_reason(&text);
                    let category = crate::live_validation::error_category(&text);
                    tracing::warn!(
                        target: "thukit::api",
                        event = "operation_finished",
                        outcome = "failed",
                        reason,
                        category,
                        duration_ms,
                        request_count,
                        cache_hits,
                        cache_misses,
                    );
                }
            }
            result
        }
        .instrument(span),
    )
}

pub(crate) fn endpoint(url: &reqwest::Url) -> &'static str {
    if crate::request_gate::is_loopback(url) {
        return "loopback";
    }
    match url.host_str().unwrap_or("") {
        "id.tsinghua.edu.cn" => "identity",
        "webvpn.tsinghua.edu.cn" => "webvpn",
        "oauth.tsinghua.edu.cn" => "oauth",
        "learn.tsinghua.edu.cn" => "learn",
        "zhjw.cic.tsinghua.edu.cn" => "registrar",
        "info.tsinghua.edu.cn" => "info",
        "card.tsinghua.edu.cn" => "campus_card",
        "usereg.tsinghua.edu.cn" => "usereg",
        "auth4.tsinghua.edu.cn" | "auth6.tsinghua.edu.cn" => "tunet",
        host if host.ends_with(".tsinghua.edu.cn") => "other_campus",
        _ => "external",
    }
}
pub(crate) fn method(method: &reqwest::Method) -> &'static str {
    match method.as_str() {
        "GET" => "get",
        "POST" => "post",
        "PUT" => "put",
        "DELETE" => "delete",
        "HEAD" => "head",
        "OPTIONS" => "options",
        "PATCH" => "patch",
        _ => "other",
    }
}
