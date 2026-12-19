#[path = "session_authority.rs"]
mod authority;
pub(crate) use authority::{
    SessionLease, begin_explicit_authority_with_opt_in, load_authorized_state, revoke_authority,
};

use chrono::{DateTime, Duration, Utc};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    io::Write,
    path::{Path, PathBuf},
};

const SCHEMA: u32 = 1;
const MAX_AGE: Duration = Duration::days(30);
// Account metadata contains no authentication material, but it can locate a
// matching explicitly saved private-vault record and account-scoped cache. Keep
// that recovery context bounded independently of the shorter Cookie lifetime;
// every successful login/service proof refreshes the timestamp.
const ACCOUNT_METADATA_MAX_AGE: Duration = Duration::days(365);
const MAX_PAYLOAD_BYTES: usize = 512 * 1024;
const SESSION_FILE: &str = "campus-session-v1.json";
const YUKETANG_SESSION_FILE: &str = "yuketang-session-v1.json";
const YUKETANG_SESSION_MAX_AGE: Duration = Duration::days(90);
const SESSION_LOCK_FILE: &str = "campus-session-store-v1.lock";
const ACCOUNT_METADATA_SCHEMA: u32 = 1;
const ACCOUNT_METADATA_FILE: &str = "campus-account-v1.json";
const RESUME_DIAGNOSTIC_FILE: &str = "backend-session-resume.json";
const STORAGE_DIR_OVERRIDE: &str = "THUDO_SESSION_DIR";
// Preserve explicit overrides used by existing SDK hosts and offline fixtures.
const LEGACY_STORAGE_DIR_OVERRIDES: [&str; 2] = ["SHUIMULI_SESSION_DIR", "THYOU_SESSION_DIR"];

/// A resumable authenticated browser session.
///
/// This intentionally contains no account password. The serialized cookie
/// store is still an authentication credential and therefore lives only in
/// the application's private data directory with owner-only Unix permissions.
/// The file backend is deliberately the same Rust-owned persistence boundary
/// on every platform; it does not call an operating-system credential or
/// secret-service API.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResumeSnapshot {
    schema: u32,
    pub(crate) username: String,
    pub(crate) saved_at: DateTime<Utc>,
    /// A completed bootstrap is a navigation checkpoint, not a service proof.
    /// Restored services still validate their own responses/CSRF/account.
    #[serde(default)]
    pub(crate) portal_bootstrap_completed: bool,
    /// Stable trusted-device binding, not a password, ticket or CSRF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_fingerprint: Option<String>,
    cookie_store_json: String,
}

fn default_trust_device_requested() -> bool {
    true
}

/// Non-sensitive account context used to locate an explicitly saved private
/// credential after the Cookie snapshot has expired.  This file is not an
/// authentication proof: it contains no password, Cookie, ticket, CSRF token,
/// response body, or service-session flag.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ResumeAccountMetadata {
    schema: u32,
    pub(crate) username: String,
    pub(crate) academic_stage: Option<crate::protocol::AcademicStage>,
    pub(crate) last_successful_login: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_fingerprint: Option<String>,
    #[serde(default)]
    pub(crate) credentials_saved: bool,
    #[serde(default = "default_trust_device_requested")]
    pub(crate) trust_device_requested: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) trusted_device_fingerprint3: Option<String>,
    /// A manual LoginPage stage choice is a routing preference, not live
    /// service proof.  Keep its provenance so a later automatic recovery can
    /// preserve the user's explicit override instead of re-running the
    /// student-id heuristic and silently changing the selected endpoint.
    #[serde(default)]
    pub(crate) stage_selection_explicit: bool,
    /// Independent network account selected under this Identity owner. This
    /// is only a locator for rechecking the carried cookies, never proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) self_service_username: Option<String>,
    #[serde(default)]
    pub(crate) self_service_resume_allowed: bool,
}

impl fmt::Debug for ResumeAccountMetadata {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResumeAccountMetadata")
            .field("schema", &self.schema)
            .field("username", &"[redacted]")
            .field("academic_stage", &self.academic_stage)
            .field("last_successful_login", &self.last_successful_login)
            .field("credentials_saved", &self.credentials_saved)
            .field("trust_device_requested", &self.trust_device_requested)
            .field(
                "trusted_device_fingerprint3",
                &self
                    .trusted_device_fingerprint3
                    .as_ref()
                    .map(|_| "[redacted]"),
            )
            .field("stage_selection_explicit", &self.stage_selection_explicit)
            .finish()
    }
}

impl ResumeAccountMetadata {
    pub(crate) fn new(
        username: &str,
        academic_stage: Option<crate::protocol::AcademicStage>,
        device_fingerprint: Option<&str>,
        credentials_saved: bool,
    ) -> Result<Self, String> {
        Self::new_with_stage_selection(
            username,
            academic_stage,
            device_fingerprint,
            credentials_saved,
            false,
        )
    }

    pub(crate) fn new_with_stage_selection(
        username: &str,
        academic_stage: Option<crate::protocol::AcademicStage>,
        device_fingerprint: Option<&str>,
        credentials_saved: bool,
        stage_selection_explicit: bool,
    ) -> Result<Self, String> {
        let username = username.trim();
        if username.is_empty() || username.len() > 128 || username.chars().any(char::is_control) {
            return Err(String::from("resume account metadata is invalid"));
        }
        let device_fingerprint = match device_fingerprint {
            Some(value) if is_valid_device_fingerprint(value) => Some(value.to_owned()),
            Some(_) => return Err(String::from("resume account metadata is invalid")),
            None => None,
        };
        if stage_selection_explicit && academic_stage.is_none() {
            return Err(String::from("resume account metadata is invalid"));
        }
        Ok(Self {
            schema: ACCOUNT_METADATA_SCHEMA,
            username: username.to_owned(),
            academic_stage,
            last_successful_login: Utc::now(),
            device_fingerprint,
            credentials_saved,
            trust_device_requested: true,
            trusted_device_fingerprint3: None,
            stage_selection_explicit,
            self_service_username: None,
            self_service_resume_allowed: false,
        })
    }

    pub(crate) fn with_credentials_saved(mut self, credentials_saved: bool) -> Self {
        self.credentials_saved = credentials_saved;
        self
    }

    pub(crate) fn device_fingerprint(&self) -> Option<&str> {
        self.device_fingerprint.as_deref()
    }

    fn is_well_formed(&self, now: DateTime<Utc>) -> bool {
        self.schema == ACCOUNT_METADATA_SCHEMA
            && !self.username.trim().is_empty()
            && self.username.len() <= 128
            && !self.username.chars().any(char::is_control)
            && self.last_successful_login <= now + Duration::minutes(5)
            && self
                .device_fingerprint
                .as_deref()
                .is_none_or(is_valid_device_fingerprint)
            && self.trusted_device_fingerprint3.as_deref().is_none_or(|value| {
                !value.trim().is_empty()
                    && value.len() <= 256
                    && !value.chars().any(char::is_control)
            })
            && (!self.stage_selection_explicit || self.academic_stage.is_some())
            && self.self_service_username.as_ref().is_none_or(|username| {
                !username.trim().is_empty()
                    && username.len() <= 128
                    && !username.chars().any(char::is_control)
            })
            && (!self.self_service_resume_allowed || self.self_service_username.is_some())
    }

    fn is_current(&self, now: DateTime<Utc>) -> bool {
        self.is_well_formed(now)
            // A user who explicitly opted into the private credential files
            // has chosen a durable recovery boundary. Keep that non-secret
            // locator until logout/revocation; unsaved account-only cache
            // shells remain bounded to avoid retaining abandoned accounts.
            && (self.credentials_saved
                || now - self.last_successful_login <= ACCOUNT_METADATA_MAX_AGE)
    }
}

impl fmt::Debug for ResumeSnapshot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResumeSnapshot")
            .field("schema", &self.schema)
            .field("username", &"[redacted]")
            .field("saved_at", &self.saved_at)
            .field("cookie_payload_len", &self.cookie_store_json.len())
            .finish()
    }
}

impl ResumeSnapshot {
    pub(crate) fn new(username: &str, cookie_store: &[u8]) -> Result<Self, String> {
        let username = username.trim();
        if username.is_empty()
            || username.len() > 128
            || username.chars().any(char::is_control)
            || cookie_store.is_empty()
            || cookie_store.len() > MAX_PAYLOAD_BYTES
        {
            return Err(String::from("resume session input is invalid"));
        }
        Ok(Self {
            schema: SCHEMA,
            username: username.to_owned(),
            saved_at: Utc::now(),
            portal_bootstrap_completed: false,
            cookie_store_json: {
                let value = std::str::from_utf8(cookie_store).map_err(|_| {
                    String::from("resume session cookie payload must be UTF-8 JSON")
                })?;
                serde_json::from_str::<serde_json::Value>(value).map_err(|_| {
                    String::from("resume session cookie payload must be valid JSON")
                })?;
                value.to_owned()
            },
            device_fingerprint: None,
        })
    }

    pub(crate) fn device_fingerprint(&self) -> Option<&str> {
        self.device_fingerprint
            .as_deref()
            .filter(|value| is_valid_device_fingerprint(value))
    }

    pub(crate) fn with_device_fingerprint(mut self, value: &str) -> Result<Self, String> {
        if value.len() != 32 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("resume device metadata is invalid".to_owned());
        }
        self.device_fingerprint = Some(value.to_owned());
        Ok(self)
    }

    pub(crate) fn cookie_store(&self) -> Result<Vec<u8>, String> {
        let bytes = self.cookie_store_json.as_bytes().to_vec();
        if bytes.is_empty()
            || bytes.len() > MAX_PAYLOAD_BYTES
            || serde_json::from_slice::<serde_json::Value>(&bytes).is_err()
        {
            return Err(String::from("resume session cookie payload is invalid"));
        }
        Ok(bytes)
    }

    pub(crate) fn expires_at(&self) -> DateTime<Utc> {
        self.saved_at + MAX_AGE
    }

    fn is_well_formed(&self, now: DateTime<Utc>) -> bool {
        self.schema == SCHEMA
            && !self.username.trim().is_empty()
            && self.username.len() <= 128
            && !self.username.chars().any(char::is_control)
            && self.saved_at <= now + Duration::minutes(5)
            && self
                .device_fingerprint
                .as_deref()
                .is_none_or(is_valid_device_fingerprint)
            && self.cookie_store().is_ok()
    }

    fn is_current(&self, now: DateTime<Utc>) -> bool {
        self.is_well_formed(now) && now < self.expires_at()
    }
}

fn is_valid_device_fingerprint(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(unix)]
fn private_file_permissions(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::symlink_metadata(path)
        .map_err(|_| String::from("resume session file metadata is unavailable"))?
        .permissions()
        .mode();
    if mode & 0o777 != 0o600 {
        return Err(String::from("resume session file is not private storage"));
    }
    Ok(())
}

#[cfg(not(unix))]
fn private_file_permissions(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn encode_snapshot(snapshot: &ResumeSnapshot) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec_pretty(snapshot)
        .map_err(|_| String::from("resume session could not be encoded"))?;
    if bytes.is_empty() || bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(String::from("resume session payload is too large"));
    }
    Ok(bytes)
}

fn decode_snapshot(bytes: &[u8]) -> Result<ResumeSnapshot, String> {
    if bytes.is_empty() || bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(String::from("resume session JSON is invalid"));
    }
    serde_json::from_slice(bytes).map_err(|_| String::from("resume session JSON is invalid"))
}

fn configured_storage_override(
    current: Option<PathBuf>,
    legacy: Option<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    if let Some(path) = current.or(legacy) {
        if path.is_absolute() {
            return Ok(Some(path));
        }
        return Err(String::from(
            "resume session directory override must be absolute",
        ));
    }
    Ok(None)
}

#[cfg(any(target_os = "macos", test))]
fn macos_storage_dir(home: PathBuf) -> PathBuf {
    const CONTAINER_MARKER: &str = "/Library/Containers/io.github.canxin121.thudo/Data";
    let container = if home.to_string_lossy().contains(CONTAINER_MARKER) {
        home
    } else {
        home.join("Library/Containers/io.github.canxin121.thudo/Data")
    };
    container.join("Library/Application Support/THUdo")
}

fn storage_dir() -> Result<PathBuf, String> {
    let legacy = LEGACY_STORAGE_DIR_OVERRIDES
        .iter()
        .find_map(|key| std::env::var_os(key).map(PathBuf::from));
    if let Some(path) = configured_storage_override(
        std::env::var_os(STORAGE_DIR_OVERRIDE).map(PathBuf::from),
        legacy,
    )? {
        return Ok(path);
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| String::from("resume session home directory is unavailable"))?;
        return Ok(macos_storage_dir(home));
    }

    #[cfg(target_os = "ios")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| String::from("resume session home directory is unavailable"))?;
        return Ok(home.join("Library/Application Support/THUdo"));
    }

    #[cfg(target_os = "windows")]
    {
        let root = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .ok_or_else(|| String::from("resume session app data directory is unavailable"))?;
        return Ok(root.join("THUdo"));
    }

    #[cfg(target_os = "android")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| String::from("resume session app home directory is unavailable"))?;
        return Ok(home.join("files/THUdo"));
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    {
        if let Some(root) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
            && root.is_absolute()
        {
            return Ok(root.join("THUdo"));
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| String::from("resume session home directory is unavailable"))?;
        return Ok(home.join(".local/share/THUdo"));
    }

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| String::from("resume session home directory is unavailable"))?;
        Ok(home.join(".thudo"))
    }
}

/// Returns the private application-data root used by both resumable sessions
/// and Rust-owned slow-changing caches.  Callers only receive the directory
/// location; credentials, cookies, tickets, and CSRF values never leave the
/// persistence module through this helper.
pub(crate) fn application_data_dir() -> Result<PathBuf, String> {
    storage_dir()
}

fn session_path() -> Result<PathBuf, String> {
    Ok(storage_dir()?.join(SESSION_FILE))
}

fn account_metadata_path() -> Result<PathBuf, String> {
    Ok(storage_dir()?.join(ACCOUNT_METADATA_FILE))
}

pub(crate) fn ensure_private_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(String::from(
                "resume session directory is not private storage",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder
                .create(path)
                .map_err(|_| String::from("resume session directory could not be created"))?;
        }
        Err(_) => {
            return Err(String::from(
                "resume session directory metadata is unavailable",
            ));
        }
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| String::from("resume session directory metadata is unavailable"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(String::from(
            "resume session directory is not private storage",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| String::from("resume session directory permissions could not be set"))?;
    }
    Ok(())
}

fn private_writer(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .map_err(|_| String::from("resume session file could not be opened"))
}

fn session_lock_path(parent: &Path) -> PathBuf {
    parent.join(SESSION_LOCK_FILE)
}

const SESSION_STORE_LOCK_BUDGET: std::time::Duration = std::time::Duration::from_millis(400);
const SESSION_STORE_LOCK_INITIAL_BACKOFF: std::time::Duration = std::time::Duration::from_millis(5);
const SESSION_STORE_LOCK_MAX_BACKOFF: std::time::Duration = std::time::Duration::from_millis(40);

fn session_store_process_mutex(parent: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    let mut guard = map.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard
        .entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

/// All session snapshots and account recovery metadata share one lock.  The
/// two files form one recovery boundary: a reader must not observe metadata
/// from one login together with a Cookie snapshot from another login, and a
/// writer must not let an atomic rename race with a constructor's cleanup.
fn open_session_store_lock(parent: &Path) -> Result<File, String> {
    let path = session_lock_path(parent);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(String::from(
                "resume session lock is not regular private storage",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err(String::from("resume session lock metadata is unavailable")),
    }

    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(&path)
        .map_err(|_| String::from("resume session lock could not be opened"))?;
    if private_file_permissions(&path).is_err() {
        return Err(String::from("resume session lock is not private storage"));
    }
    let deadline = std::time::Instant::now() + SESSION_STORE_LOCK_BUDGET;
    let mut backoff = SESSION_STORE_LOCK_INITIAL_BACKOFF;
    loop {
        if fs2::FileExt::try_lock_exclusive(&file).is_ok() {
            return Ok(file);
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            return Err(String::from("resume session lock could not be acquired"));
        }
        let remaining = deadline.saturating_duration_since(now);
        std::thread::sleep(backoff.min(remaining));
        backoff = (backoff * 2).min(SESSION_STORE_LOCK_MAX_BACKOFF);
    }
}

fn with_session_store_lock<T>(
    parent: &Path,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    ensure_private_directory(parent)?;
    let inproc = session_store_process_mutex(parent);
    let _inproc_guard = inproc.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let lock = open_session_store_lock(parent)?;
    let result = operation();
    let unlock = lock.unlock();
    if result.is_ok() && unlock.is_err() {
        return Err(String::from("resume session lock could not be released"));
    }
    result
}

fn reject_symlink(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => Err(
            String::from("resume session file is not regular private storage"),
        ),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(String::from("resume session file metadata is unavailable")),
    }
}

fn commit_file(temporary: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let backup = destination.with_extension("json.bak");
        let _ = fs::remove_file(&backup);
        if destination.exists() {
            fs::rename(destination, &backup)
                .map_err(|_| String::from("resume session previous file could not be staged"))?;
        }
        if fs::rename(temporary, destination).is_err() {
            let _ = fs::rename(&backup, destination);
            return Err(String::from("resume session file could not be committed"));
        }
        let _ = fs::remove_file(&backup);
    }
    #[cfg(not(target_os = "windows"))]
    {
        fs::rename(temporary, destination)
            .map_err(|_| String::from("resume session file could not be committed"))?;
    }
    Ok(())
}

fn save_at_unlocked(path: &Path, snapshot: &ResumeSnapshot) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| String::from("resume session path is invalid"))?;
    ensure_private_directory(parent)?;
    reject_symlink(path)?;
    let payload = encode_snapshot(snapshot)?;
    let suffix = Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let temporary = parent.join(format!(
        ".{SESSION_FILE}.tmp-{}-{suffix}",
        std::process::id()
    ));
    let mut file = private_writer(&temporary)?;
    let write_result = file
        .write_all(&payload)
        .and_then(|_| file.write_all(b"\n"))
        .and_then(|_| file.sync_all());
    if write_result.is_err() {
        let _ = fs::remove_file(&temporary);
        return Err(String::from("resume session file could not be written"));
    }
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600)).is_err() {
            let _ = fs::remove_file(&temporary);
            return Err(String::from(
                "resume session file permissions could not be set",
            ));
        }
    }
    if let Err(error) = commit_file(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|_| String::from("resume session file permissions could not be set"))?;
        if let Ok(directory) = File::open(parent) {
            let _ = directory.sync_all();
        }
    }
    Ok(())
}

fn save_at(path: &Path, snapshot: &ResumeSnapshot) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| String::from("resume session path is invalid"))?;
    with_session_store_lock(parent, || save_at_unlocked(path, snapshot))
}

fn clear_at_unlocked(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(String::from("resume session file could not be removed")),
    }
}

fn clear_at(path: &Path) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| String::from("resume session path is invalid"))?;
    with_session_store_lock(parent, || clear_at_unlocked(path))
}

fn load_at_unlocked(path: &Path) -> Result<Option<ResumeSnapshot>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(String::from("resume session file metadata is unavailable")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(String::from(
            "resume session file is not a regular file; the file was preserved",
        ));
    }
    if private_file_permissions(path).is_err() {
        return Err(String::from(
            "resume session file permissions are invalid; the file was preserved",
        ));
    }
    if metadata.len() == 0 || metadata.len() > MAX_PAYLOAD_BYTES as u64 {
        return Err(String::from(
            "resume session file size is invalid; the file was preserved",
        ));
    }
    let payload =
        fs::read(path).map_err(|_| String::from("resume session file could not be read"))?;
    let snapshot = decode_snapshot(&payload)
        .map_err(|_| String::from("resume session JSON is invalid; the file was preserved"))?;
    let now = Utc::now();
    if !snapshot.is_well_formed(now) {
        return Err(String::from(
            "resume session data is invalid; the file was preserved",
        ));
    }
    if !snapshot.is_current(now) {
        clear_at_unlocked(path)?;
        return Ok(None);
    }
    Ok(Some(snapshot))
}

fn load_at(path: &Path) -> Result<Option<ResumeSnapshot>, String> {
    let parent = path
        .parent()
        .ok_or_else(|| String::from("resume session path is invalid"))?;
    with_session_store_lock(parent, || load_at_unlocked(path))
}

fn load_from_root(root: &Path) -> Result<Option<ResumeSnapshot>, String> {
    with_session_store_lock(root, || load_at_unlocked(&root.join(SESSION_FILE)))
}

pub(crate) fn save_at_root(root: &Path, snapshot: &ResumeSnapshot) -> Result<(), String> {
    if snapshot.device_fingerprint().is_none() {
        return Err(String::from("resume session device binding is required"));
    }
    with_session_store_lock(root, || {
        save_at_unlocked(&root.join(SESSION_FILE), snapshot)
    })
}

pub(crate) fn save(snapshot: &ResumeSnapshot) -> Result<(), String> {
    save_at_root(&storage_dir()?, snapshot)
}

fn load_account_metadata_at_unlocked(path: &Path) -> Result<Option<ResumeAccountMetadata>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(String::from("resume account metadata is unavailable")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(String::from(
            "resume account metadata is not a regular file; the file was preserved",
        ));
    }
    if metadata.len() == 0 || metadata.len() > 16 * 1024 {
        return Err(String::from(
            "resume account metadata size is invalid; the file was preserved",
        ));
    }
    private_file_permissions(path).map_err(|_| {
        String::from("resume account metadata permissions are invalid; the file was preserved")
    })?;
    let payload =
        fs::read(path).map_err(|_| String::from("resume account metadata could not be read"))?;
    let metadata: ResumeAccountMetadata = serde_json::from_slice(&payload).map_err(|_| {
        String::from("resume account metadata JSON is invalid; the file was preserved")
    })?;
    if !metadata.is_well_formed(Utc::now()) {
        return Err(String::from(
            "resume account metadata is invalid; the file was preserved",
        ));
    }
    if !metadata.is_current(Utc::now()) {
        clear_at_unlocked(path)?;
        return Ok(None);
    }
    Ok(Some(metadata))
}

fn load_account_metadata_at(path: &Path) -> Result<Option<ResumeAccountMetadata>, String> {
    let parent = path
        .parent()
        .ok_or_else(|| String::from("resume account metadata path is invalid"))?;
    with_session_store_lock(parent, || load_account_metadata_at_unlocked(path))
}

fn save_account_metadata_at_unlocked(
    path: &Path,
    metadata: &ResumeAccountMetadata,
) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| String::from("resume account metadata path is invalid"))?;
    ensure_private_directory(parent)?;
    reject_symlink(&path)?;
    let payload = serde_json::to_vec(metadata)
        .map_err(|_| String::from("resume account metadata could not be encoded"))?;
    if payload.is_empty() || payload.len() > 16 * 1024 {
        return Err(String::from("resume account metadata is too large"));
    }
    let temporary = parent.join(format!(
        ".{ACCOUNT_METADATA_FILE}.tmp-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let mut file = private_writer(&temporary)?;
    if file
        .write_all(&payload)
        .and_then(|_| file.write_all(b"\n"))
        .and_then(|_| file.sync_all())
        .is_err()
    {
        let _ = fs::remove_file(&temporary);
        return Err(String::from("resume account metadata could not be written"));
    }
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600)).is_err() {
            let _ = fs::remove_file(&temporary);
            return Err(String::from(
                "resume account metadata permissions could not be set",
            ));
        }
    }
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "resume account metadata could not be committed: {error}"
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|_| String::from("resume account metadata permissions could not be set"))?;
        if let Ok(directory) = File::open(parent) {
            let _ = directory.sync_all();
        }
    }
    Ok(())
}

pub(crate) fn save_account_metadata_at_root(
    root: &Path,
    metadata: &ResumeAccountMetadata,
) -> Result<(), String> {
    with_session_store_lock(root, || {
        save_account_metadata_at_unlocked(&root.join(ACCOUNT_METADATA_FILE), metadata)
    })
}

/// Commits the readable Cookie snapshot and its non-secret account locator
/// as one recovery boundary. Each file is still written through its own
/// atomic temporary-file replacement, but the shared store lock prevents a
/// constructor or another Runtime from observing the pair between commits.
/// If the second commit fails, remove the session snapshot so a half-written
/// pair cannot authorize or scope a later restore.
pub(crate) fn save_resume_state_at_root(
    root: &Path,
    snapshot: &ResumeSnapshot,
    metadata: &ResumeAccountMetadata,
) -> Result<(), String> {
    if snapshot.device_fingerprint().is_none()
        || snapshot.username != metadata.username
        || metadata.device_fingerprint() != snapshot.device_fingerprint()
    {
        return Err(String::from("resume state account binding is invalid"));
    }
    with_session_store_lock(root, || {
        let session_path = root.join(SESSION_FILE);
        if let Err(error) = save_at_unlocked(&session_path, snapshot) {
            let _ = clear_at_unlocked(&session_path);
            return Err(error);
        }
        if let Err(error) =
            save_account_metadata_at_unlocked(&root.join(ACCOUNT_METADATA_FILE), metadata)
        {
            // The metadata may have failed before or after its rename. In
            // both cases removing the snapshot is the safe outcome: the
            // remaining metadata can at most scope a cache shell or a later
            // explicit private-vault recovery, never authorize Cookie use.
            let _ = clear_at_unlocked(&session_path);
            return Err(error);
        }
        Ok(())
    })
}

pub(crate) fn save_account_metadata(metadata: &ResumeAccountMetadata) -> Result<(), String> {
    save_account_metadata_at_root(&storage_dir()?, metadata)
}

pub(crate) fn load_account_metadata_at_root(
    root: &Path,
) -> Result<Option<ResumeAccountMetadata>, String> {
    with_session_store_lock(root, || {
        load_account_metadata_at_unlocked(&root.join(ACCOUNT_METADATA_FILE))
    })
}

pub(crate) fn load_account_metadata() -> Result<Option<ResumeAccountMetadata>, String> {
    load_account_metadata_at_root(&storage_dir()?)
}

pub(crate) fn clear_session_at_root(root: &Path) -> Result<(), String> {
    with_session_store_lock(root, || clear_at_unlocked(&root.join(SESSION_FILE)))
}

pub(crate) fn clear_session() -> Result<(), String> {
    clear_session_at_root(&storage_dir()?)
}

pub(crate) fn clear_account_metadata_at_root(root: &Path) -> Result<(), String> {
    with_session_store_lock(root, || {
        clear_at_unlocked(&root.join(ACCOUNT_METADATA_FILE))
    })
}

pub(crate) fn clear_account_metadata() -> Result<(), String> {
    clear_account_metadata_at_root(&storage_dir()?)
}

pub(crate) fn load() -> Result<Option<ResumeSnapshot>, String> {
    load_from_root(&storage_dir()?)
}

pub(crate) fn load_at_root(root: &Path) -> Result<Option<ResumeSnapshot>, String> {
    load_from_root(root)
}

/// Independent persisted Hetang Yuketang (`pro.yuketang.cn`) cookie snapshot.
///
/// Stored separately from Tsinghua Identity cookies so WeChat/QR-authenticated
/// Yuketang sessions survive app restarts and Django `Set-Cookie` rotations
/// without mixing cookies into the Identity recovery boundary.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct YuketangSessionSnapshot {
    schema: u32,
    pub(crate) saved_at: DateTime<Utc>,
    pub(crate) last_touched_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_fingerprint: Option<String>,
    cookie_store_json: String,
}

impl fmt::Debug for YuketangSessionSnapshot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("YuketangSessionSnapshot")
            .field("schema", &self.schema)
            .field("saved_at", &self.saved_at)
            .field("last_touched_at", &self.last_touched_at)
            .field("cookie_payload_len", &self.cookie_store_json.len())
            .finish()
    }
}

impl YuketangSessionSnapshot {
    pub(crate) fn new(cookie_store: &[u8]) -> Result<Self, String> {
        if cookie_store.is_empty() || cookie_store.len() > MAX_PAYLOAD_BYTES {
            return Err(String::from("yuketang session payload is invalid"));
        }
        let cookie_store_json = String::from_utf8(cookie_store.to_vec())
            .map_err(|_| String::from("yuketang session payload is not valid UTF-8"))?;
        let now = Utc::now();
        Ok(Self {
            schema: SCHEMA,
            saved_at: now,
            last_touched_at: now,
            device_fingerprint: None,
            cookie_store_json,
        })
    }

    pub(crate) fn with_device_fingerprint(mut self, value: &str) -> Result<Self, String> {
        if !is_valid_device_fingerprint(value) {
            return Err(String::from("yuketang session device fingerprint is invalid"));
        }
        self.device_fingerprint = Some(value.to_owned());
        Ok(self)
    }

    pub(crate) fn device_fingerprint(&self) -> Option<&str> {
        self.device_fingerprint.as_deref()
    }

    pub(crate) fn cookie_store(&self) -> Result<Vec<u8>, String> {
        if self.cookie_store_json.is_empty() || self.cookie_store_json.len() > MAX_PAYLOAD_BYTES {
            return Err(String::from("yuketang session payload is invalid"));
        }
        Ok(self.cookie_store_json.as_bytes().to_vec())
    }

    fn is_current(&self, now: DateTime<Utc>) -> bool {
        self.schema == SCHEMA
            && !self.cookie_store_json.is_empty()
            && self.cookie_store_json.len() <= MAX_PAYLOAD_BYTES
            && self.saved_at <= now + Duration::minutes(5)
            && self.last_touched_at <= now + Duration::minutes(5)
            && now - self.last_touched_at <= YUKETANG_SESSION_MAX_AGE
            && self
                .device_fingerprint
                .as_deref()
                .is_none_or(is_valid_device_fingerprint)
    }
}

pub(crate) fn save_yuketang_session_at_root(
    root: &Path,
    snapshot: &YuketangSessionSnapshot,
) -> Result<(), String> {
    let path = root.join(YUKETANG_SESSION_FILE);
    with_session_store_lock(root, || {
        ensure_private_directory(root)?;
        reject_symlink(&path)?;
        let payload = serde_json::to_vec(snapshot)
            .map_err(|_| String::from("yuketang session serialization failed"))?;
        if payload.len() > MAX_PAYLOAD_BYTES {
            return Err(String::from("yuketang session payload is too large"));
        }
        let suffix = Utc::now().timestamp_nanos_opt().unwrap_or_default();
        let temporary = root.join(format!(
            ".{YUKETANG_SESSION_FILE}.tmp-{}-{suffix}",
            std::process::id()
        ));
        let mut file = private_writer(&temporary)?;
        let write_result = file
            .write_all(&payload)
            .and_then(|_| file.write_all(b"
"))
            .and_then(|_| file.sync_all());
        if write_result.is_err() {
            let _ = fs::remove_file(&temporary);
            return Err(String::from("yuketang session file could not be written"));
        }
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600)).is_err() {
                let _ = fs::remove_file(&temporary);
                return Err(String::from(
                    "yuketang session file permissions could not be set",
                ));
            }
        }
        if let Err(error) = commit_file(&temporary, &path) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
                .map_err(|_| String::from("yuketang session file permissions could not be set"))?;
            if let Ok(directory) = File::open(root) {
                let _ = directory.sync_all();
            }
        }
        Ok(())
    })
}

pub(crate) fn load_yuketang_session_at_root(
    root: &Path,
) -> Result<Option<YuketangSessionSnapshot>, String> {
    let path = root.join(YUKETANG_SESSION_FILE);
    with_session_store_lock(root, || {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(String::from("yuketang session file metadata is unavailable")),
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(String::from("yuketang session file is not regular private storage"));
        }
        if metadata.len() as usize > MAX_PAYLOAD_BYTES {
            let _ = clear_at_unlocked(&path);
            return Ok(None);
        }
        private_file_permissions(&path)?;
        let bytes = fs::read(&path)
            .map_err(|_| String::from("yuketang session file could not be read"))?;
        let snapshot: YuketangSessionSnapshot = match serde_json::from_slice(&bytes) {
            Ok(snapshot) => snapshot,
            Err(_) => {
                let _ = clear_at_unlocked(&path);
                return Ok(None);
            }
        };
        if !snapshot.is_current(Utc::now()) {
            let _ = clear_at_unlocked(&path);
            return Ok(None);
        }
        Ok(Some(snapshot))
    })
}

pub(crate) fn clear_yuketang_session_at_root(root: &Path) -> Result<(), String> {
    with_session_store_lock(root, || {
        clear_at_unlocked(&root.join(YUKETANG_SESSION_FILE))
    })
}

pub(crate) fn clear_at_root(root: &Path) -> Result<(), String> {
    with_session_store_lock(root, || {
        clear_at_unlocked(&root.join(SESSION_FILE))?;
        clear_at_unlocked(&root.join(ACCOUNT_METADATA_FILE))?;
        clear_at_unlocked(&root.join(YUKETANG_SESSION_FILE))
    })
}

pub(crate) fn clear() -> Result<(), String> {
    clear_at_root(&storage_dir()?)
}

#[cfg(debug_assertions)]
pub(crate) fn record_resume_diagnostic_at(root: &Path, status: &str) {
    tracing::info!(target:"thukit::storage",event="session_restore",outcome=status);
    if ensure_private_directory(root).is_err() {
        return;
    }
    let path = root.join(RESUME_DIAGNOSTIC_FILE);
    let encoded = serde_json::json!({
        "schema": 1,
        "storage": "private_file",
        "status": status,
        "updated_at": Utc::now(),
    });
    let Ok(bytes) = serde_json::to_vec_pretty(&encoded) else {
        return;
    };
    let temporary = root.join(format!(".{RESUME_DIAGNOSTIC_FILE}.tmp"));
    let Ok(mut file) = private_writer(&temporary) else {
        return;
    };
    if file
        .write_all(&bytes)
        .and_then(|_| file.write_all(b"\n"))
        .and_then(|_| file.sync_all())
        .is_err()
    {
        let _ = fs::remove_file(&temporary);
        return;
    }
    drop(file);
    if commit_file(&temporary, &path).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
    }
}

#[cfg(debug_assertions)]
pub(crate) fn record_resume_diagnostic(status: &str) {
    if let Ok(root) = storage_dir() {
        record_resume_diagnostic_at(&root, status);
    }
}

#[cfg(not(debug_assertions))]
pub(crate) fn record_resume_diagnostic(_status: &str) {}

#[cfg(not(debug_assertions))]
pub(crate) fn record_resume_diagnostic_at(_root: &Path, _status: &str) {}

#[cfg(test)]
mod storage_override_tests {
    use super::*;

    #[test]
    fn configured_storage_override_prefers_current_then_legacy_and_rejects_relative() {
        let current = PathBuf::from("/tmp/thudo-session");
        let legacy = PathBuf::from("/tmp/shuimuli-session");
        assert_eq!(
            configured_storage_override(Some(current.clone()), Some(legacy.clone())),
            Ok(Some(current))
        );
        assert_eq!(
            configured_storage_override(None, Some(legacy.clone())),
            Ok(Some(legacy))
        );
        assert_eq!(configured_storage_override(None, None), Ok(None));
        assert!(configured_storage_override(Some(PathBuf::from("relative/path")), None).is_err());
        assert_eq!(STORAGE_DIR_OVERRIDE, "THUDO_SESSION_DIR");
        assert_eq!(
            LEGACY_STORAGE_DIR_OVERRIDES,
            ["SHUIMULI_SESSION_DIR", "THYOU_SESSION_DIR"]
        );
    }

    #[test]
    fn macos_storage_dir_uses_current_sandbox_container_without_nesting() {
        let sandboxed =
            PathBuf::from("/Users/alice/Library/Containers/io.github.canxin121.thudo/Data");
        assert_eq!(
            macos_storage_dir(sandboxed),
            PathBuf::from(
                "/Users/alice/Library/Containers/io.github.canxin121.thudo/Data/Library/Application Support/THUdo"
            )
        );
        let host_home = PathBuf::from("/Users/alice");
        assert_eq!(
            macos_storage_dir(host_home),
            PathBuf::from(
                "/Users/alice/Library/Containers/io.github.canxin121.thudo/Data/Library/Application Support/THUdo"
            )
        );
    }

    #[test]
    fn ensure_private_directory_creates_missing_root_and_rejects_symlinks() {
        let base =
            std::env::temp_dir().join(format!("thukit-private-dir-{}", uuid::Uuid::new_v4()));
        let nested = base.join("Application Support/THUdo");
        assert!(ensure_private_directory(&nested).is_ok());
        assert!(nested.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::symlink_metadata(&nested).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
            let link = base.join("symlink-root");
            std::os::unix::fs::symlink(&nested, &link).unwrap();
            assert!(ensure_private_directory(&link).is_err());
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn concurrent_session_store_saves_do_not_collide_on_lock() {
        let root = std::env::temp_dir().join(format!(
            "thukit-session-store-conc-{}",
            uuid::Uuid::new_v4()
        ));
        let threads = 6usize;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(threads));
        let mut handles = Vec::with_capacity(threads);

        for t in 0..threads {
            let root = root.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                for i in 0..8usize {
                    let payload = format!(r#"[{{"t":{t},"i":{i}}}]"#);
                    let snap = ResumeSnapshot::new("2020000001", payload.as_bytes())
                        .expect("snapshot")
                        .with_device_fingerprint("0123456789abcdef0123456789abcdef")
                        .expect("valid device fingerprint");
                    assert!(save_at_root(&root, &snap).is_ok());
                }
            }));
        }
        for handle in handles {
            handle.join().expect("saver thread should succeed");
        }
        assert!(load_at_root(&root).expect("load snapshot").is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn yuketang_session_persists_only_yuketang_cookies_and_merges_without_overwriting_identity() {
        let root = std::env::temp_dir().join(format!(
            "thukit-ykt-persist-{}",
            uuid::Uuid::new_v4()
        ));
        let jar = crate::transport::CampusCookieStore::default();
        let ykt_url = reqwest::Url::parse("https://pro.yuketang.cn/pc/web_login").unwrap();
        let id_url = reqwest::Url::parse("https://id.tsinghua.edu.cn/do/off/ui/auth/login").unwrap();

        // Session-only cookie (no Expires) + csrftoken on Yuketang, plus an Identity cookie.
        jar.add_cookie_str("sessionid=ykt_sess_v1; Path=/; HttpOnly; Secure", &ykt_url);
        jar.add_cookie_str("csrftoken=csrf_v1; Path=/; Domain=.yuketang.cn", &ykt_url);
        jar.add_cookie_str("TGC=thu_secret_ticket; Path=/; HttpOnly; Secure", &id_url);

        let bytes = jar
            .snapshot_yuketang_bytes()
            .expect("snapshot yuketang")
            .expect("should have yuketang cookies");
        let raw_json = String::from_utf8_lossy(&bytes);
        assert!(raw_json.contains("ykt_sess_v1"));
        assert!(raw_json.contains("csrf_v1"));
        assert!(
            !raw_json.contains("thu_secret_ticket"),
            "Identity cookies must never leak into Yuketang snapshot"
        );

        let snap = YuketangSessionSnapshot::new(&bytes)
            .expect("build yuketang snapshot")
            .with_device_fingerprint("0123456789abcdef0123456789abcdef")
            .expect("valid fingerprint");
        save_yuketang_session_at_root(&root, &snap).expect("save yuketang snapshot");

        // Fresh jar with an existing Identity cookie: merging Yuketang must preserve Identity.
        let fresh_jar = crate::transport::CampusCookieStore::default();
        fresh_jar.add_cookie_str("TGC=fresh_thu_ticket; Path=/; HttpOnly; Secure", &id_url);

        let loaded = load_yuketang_session_at_root(&root)
            .expect("load yuketang snapshot")
            .expect("snapshot should exist");
        let merged = fresh_jar
            .merge_yuketang_bytes(&loaded.cookie_store().expect("cookie bytes"))
            .expect("merge yuketang cookies");
        assert_eq!(merged, 2);

        use reqwest::cookie::CookieStore as _;
        let ykt_header = fresh_jar
            .cookies(&ykt_url)
            .expect("yuketang cookies restored")
            .to_str()
            .unwrap()
            .to_owned();
        assert!(ykt_header.contains("sessionid=ykt_sess_v1"));
        assert!(ykt_header.contains("csrftoken=csrf_v1"));

        let id_header = fresh_jar
            .cookies(&id_url)
            .expect("identity cookie preserved")
            .to_str()
            .unwrap()
            .to_owned();
        assert!(id_header.contains("TGC=fresh_thu_ticket"));

        // Simulated Django Set-Cookie rotation overwrites persisted sessionid.
        fresh_jar.add_cookie_str("sessionid=ykt_sess_v2_rotated; Path=/; HttpOnly; Secure", &ykt_url);
        let rotated_bytes = fresh_jar
            .snapshot_yuketang_bytes()
            .expect("snapshot rotated")
            .expect("rotated cookies present");
        let rotated_snap = YuketangSessionSnapshot::new(&rotated_bytes)
            .expect("build rotated snapshot")
            .with_device_fingerprint("0123456789abcdef0123456789abcdef")
            .expect("valid fingerprint");
        save_yuketang_session_at_root(&root, &rotated_snap).expect("overwrite rotated snapshot");

        let reloaded = load_yuketang_session_at_root(&root)
            .expect("reload")
            .expect("reloaded snapshot");
        let reloaded_text = String::from_utf8(reloaded.cookie_store().unwrap()).unwrap();
        assert!(reloaded_text.contains("ykt_sess_v2_rotated"));
        assert!(!reloaded_text.contains("ykt_sess_v1"));

        // Full logout clear_at_root removes Yuketang snapshot as well.
        clear_at_root(&root).expect("clear_at_root");
        assert!(
            load_yuketang_session_at_root(&root)
                .expect("load after clear")
                .is_none()
        );
        let _ = fs::remove_dir_all(&root);
    }
}
