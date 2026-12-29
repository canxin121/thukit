//! Unified, account-scoped, two-tier (L1 memory + L2 persistent disk)
//! Stale-While-Revalidate cache engine.
//!
//! L1 stores serialized JSON bytes alongside the UTC observation timestamp in
//! an in-process `RwLock<HashMap<..>>`. L2 persists eligible tiers
//! (`MediumPersistent` and `LongPersistent`) on disk via [`JsonFileCache`]
//! under hashed scope directories so raw account identifiers never appear in
//! file or directory names.

use std::{
    collections::HashMap,
    fmt, fs,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::{Duration, SystemTime},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha1::{Digest, Sha1};

use crate::{
    cache::JsonFileCache,
    error::ErrorCode,
    read::{CacheFreshness, ReadCoverage, ReadMetadata, ReadPolicy, ReadResult, ReadSource},
};

const DISK_CACHE_SCHEMA_VERSION: u32 = 1;
const DISK_CACHE_SERVICE: &str = "service_cache";
const PUBLIC_SCOPE_DIR: &str = "sc_public";
const ACCOUNT_SCOPE_DIR_PREFIX: &str = "sc_acct_";
const MAX_SANITIZED_KEY_PREFIX: usize = 48;

/// Scope separating public data from account-private cached data.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CacheScope {
    Public,
    Account(String),
}

impl CacheScope {
    fn dir_name(&self) -> String {
        match self {
            Self::Public => PUBLIC_SCOPE_DIR.to_owned(),
            Self::Account(account) => format!("{ACCOUNT_SCOPE_DIR_PREFIX}{}", sha1_hex(account)),
        }
    }

    fn hashed_id(&self) -> String {
        match self {
            Self::Public => "public".to_owned(),
            Self::Account(account) => format!("acct:{}", sha1_hex(account)),
        }
    }
}

/// Caching policy tier controlling TTL and whether L2 disk persistence is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheTier {
    NoCache,
    ShortMemory(Duration),
    MediumPersistent(Duration),
    LongPersistent(Duration),
}

impl CacheTier {
    /// Returns the freshness TTL for this tier, or `None` for [`CacheTier::NoCache`].
    pub fn ttl(&self) -> Option<Duration> {
        match *self {
            Self::NoCache => None,
            Self::ShortMemory(ttl) | Self::MediumPersistent(ttl) | Self::LongPersistent(ttl) => {
                Some(ttl)
            }
        }
    }

    /// Returns `true` if entries in this tier are eligible for L2 disk persistence.
    pub fn is_persistent(&self) -> bool {
        matches!(self, Self::MediumPersistent(_) | Self::LongPersistent(_))
    }
}

/// Error returned by [`ServiceCache::read_with_policy`].
#[derive(Debug, PartialEq, Eq)]
pub enum CacheReadError<E> {
    CacheMiss,
    Live(E),
}

impl<E: fmt::Display> fmt::Display for CacheReadError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CacheMiss => f.write_str("cache miss"),
            Self::Live(err) => write!(f, "live fetch failed: {err}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for CacheReadError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CacheMiss => None,
            Self::Live(err) => Some(err),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DiskFileStamp {
    modified: Option<SystemTime>,
    len: u64,
    #[cfg(unix)]
    ino: u64,
}

impl DiskFileStamp {
    fn from_metadata(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;

        Self {
            modified: meta.modified().ok(),
            len: meta.len(),
            #[cfg(unix)]
            ino: meta.ino(),
        }
    }

    fn of_path(path: &Path) -> Option<Self> {
        fs::metadata(path).ok().as_ref().map(Self::from_metadata)
    }
}

#[derive(Debug, Clone)]
struct MemoryCacheRecord {
    payload_bytes: Vec<u8>,
    saved_at: DateTime<Utc>,
    disk_stamp: Option<DiskFileStamp>,
}

/// Wrapper persisted inside [`JsonFileCache`] so that even empty collections,
/// empty strings, or `null` payloads are valid non-empty JSON objects and retain
/// their original key and exact UTC timestamp.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskCacheRecord {
    scope_id: String,
    key: String,
    saved_at: DateTime<Utc>,
    payload: serde_json::Value,
}

/// Aggregated statistics for the two-tier service cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ServiceCacheStats {
    pub memory_entries: usize,
    pub disk_files: usize,
    pub disk_bytes: u64,
}

#[derive(Debug)]
struct ServiceCacheInner {
    memory: RwLock<HashMap<(CacheScope, String), MemoryCacheRecord>>,
    directory: Option<PathBuf>,
    ttl_config: RwLock<crate::api::runtime::CacheTtlConfig>,
}

/// Unified two-tier (L1 memory + optional L2 disk) service cache.
#[derive(Debug, Clone)]
pub struct ServiceCache {
    inner: Arc<ServiceCacheInner>,
}

impl ServiceCache {
    /// Creates an in-memory-only cache with no L2 disk persistence.
    pub fn memory_only() -> Self {
        Self {
            inner: Arc::new(ServiceCacheInner {
                memory: RwLock::new(HashMap::new()),
                directory: None,
                ttl_config: RwLock::new(crate::api::runtime::CacheTtlConfig::default()),
            }),
        }
    }

    /// Creates a two-tier cache backed by `root` for L2 persistent storage.
    pub fn with_directory(root: PathBuf) -> Self {
        Self {
            inner: Arc::new(ServiceCacheInner {
                memory: RwLock::new(HashMap::new()),
                directory: Some(root),
                ttl_config: RwLock::new(crate::api::runtime::CacheTtlConfig::default()),
            }),
        }
    }

    /// Returns `true` when an L2 persistent directory is configured.
    pub fn is_persistent_enabled(&self) -> bool {
        self.inner.directory.is_some()
    }

    /// Reads a cached value from L1 memory, falling back to L2 disk for
    /// persistent tiers (promoting L2 hits into L1). When an L1 hit exists for
    /// a persistent tier and the L2 file on disk has changed, compares `saved_at`
    /// and adopts the L2 entry if it is strictly newer.
    pub fn read_cached<T: DeserializeOwned + Serialize + Clone>(
        &self,
        scope: &CacheScope,
        key: &str,
        tier: CacheTier,
    ) -> Option<ReadResult<T>> {
        let ttl = tier.ttl()?;

        // 1. Check L1 memory cache.
        let memory_hit = {
            let guard = self
                .inner
                .memory
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.get(&(scope.clone(), key.to_owned())).cloned()
        };

        let memory_candidate = memory_hit.and_then(|record| {
            serde_json::from_slice::<T>(&record.payload_bytes)
                .ok()
                .map(|value| (record, value))
        });

        let disk_path_and_stamp = if tier.is_persistent() {
            self.inner.directory.as_ref().and_then(|root| {
                let path = entry_file_path(root, scope, key);
                DiskFileStamp::of_path(&path).map(|stamp| (path, stamp))
            })
        } else {
            None
        };

        if let Some((record, value)) = &memory_candidate {
            let disk_changed = disk_path_and_stamp
                .as_ref()
                .is_some_and(|(_, stamp)| record.disk_stamp != Some(*stamp));
            if !disk_changed {
                let freshness = compute_freshness(record.saved_at, ttl);
                let metadata = ReadMetadata::new(
                    ReadSource::MemoryCache,
                    freshness,
                    record.saved_at,
                    ReadCoverage::Complete,
                    None,
                );
                return Some(ReadResult::new(value.clone(), metadata));
            }
        }

        // 2. Check L2 persistent disk cache if eligible and configured.
        let disk_candidate = disk_path_and_stamp.and_then(|(path, disk_stamp)| {
            let file_cache = JsonFileCache::<DiskCacheRecord>::new(
                &path,
                DISK_CACHE_SCHEMA_VERSION,
                DISK_CACHE_SERVICE,
            );
            let envelope = match file_cache.read() {
                Ok(Some(envelope)) => envelope,
                Ok(None) => return None,
                Err(err) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "service_cache_disk_read_failed",
                        error = %err,
                    );
                    return None;
                }
            };

            let record = envelope.payload;
            if record.scope_id != scope.hashed_id() || record.key != key {
                return None;
            }

            let value: T = serde_json::from_value(record.payload).ok()?;
            Some((record.saved_at, value, disk_stamp))
        });

        match (memory_candidate, disk_candidate) {
            (Some((mem_record, mem_value)), Some((disk_saved_at, _disk_value, _disk_stamp)))
                if disk_saved_at <= mem_record.saved_at =>
            {
                let freshness = compute_freshness(mem_record.saved_at, ttl);
                let metadata = ReadMetadata::new(
                    ReadSource::MemoryCache,
                    freshness,
                    mem_record.saved_at,
                    ReadCoverage::Complete,
                    None,
                );
                Some(ReadResult::new(mem_value, metadata))
            }
            (_, Some((disk_saved_at, disk_value, disk_stamp))) => {
                // Promote fresher L2 hit into L1 memory cache.
                if let Ok(payload_bytes) = serde_json::to_vec(&disk_value) {
                    let mut guard = self
                        .inner
                        .memory
                        .write()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    guard.insert(
                        (scope.clone(), key.to_owned()),
                        MemoryCacheRecord {
                            payload_bytes,
                            saved_at: disk_saved_at,
                            disk_stamp: Some(disk_stamp),
                        },
                    );
                }

                let freshness = compute_freshness(disk_saved_at, ttl);
                let metadata = ReadMetadata::new(
                    ReadSource::PersistentCache,
                    freshness,
                    disk_saved_at,
                    ReadCoverage::Complete,
                    None,
                );
                Some(ReadResult::new(disk_value, metadata))
            }
            (Some((mem_record, mem_value)), None) => {
                let freshness = compute_freshness(mem_record.saved_at, ttl);
                let metadata = ReadMetadata::new(
                    ReadSource::MemoryCache,
                    freshness,
                    mem_record.saved_at,
                    ReadCoverage::Complete,
                    None,
                );
                Some(ReadResult::new(mem_value, metadata))
            }
            (None, None) => None,
        }
    }

    /// Writes a live value into L1 memory and, for persistent tiers when a
    /// directory is configured, into L2 disk storage.
    pub fn write_cached<T: Serialize + Clone>(
        &self,
        scope: &CacheScope,
        key: &str,
        tier: CacheTier,
        value: &T,
    ) -> ReadMetadata {
        let now = Utc::now();
        let metadata = ReadMetadata::new(
            ReadSource::Live,
            CacheFreshness::NotApplicable,
            now,
            ReadCoverage::Complete,
            None,
        );

        if tier.ttl().is_none() {
            return metadata;
        }

        let mut disk_stamp = None;
        if tier.is_persistent()
            && let Some(root) = self.inner.directory.as_ref()
            && let Ok(payload) = serde_json::to_value(value)
        {
            let path = entry_file_path(root, scope, key);
            let file_cache = JsonFileCache::<DiskCacheRecord>::new(
                &path,
                DISK_CACHE_SCHEMA_VERSION,
                DISK_CACHE_SERVICE,
            );
            let record = DiskCacheRecord {
                scope_id: scope.hashed_id(),
                key: key.to_owned(),
                saved_at: now,
                payload,
            };
            match file_cache.write(record) {
                Ok(()) => {
                    disk_stamp = DiskFileStamp::of_path(&path);
                }
                Err(err) => {
                    tracing::warn!(
                        target: "thukit::storage",
                        event = "service_cache_disk_write_failed",
                        error = %err,
                    );
                }
            }
        }

        if let Ok(payload_bytes) = serde_json::to_vec(value) {
            let mut guard = self
                .inner
                .memory
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.insert(
                (scope.clone(), key.to_owned()),
                MemoryCacheRecord {
                    payload_bytes,
                    saved_at: now,
                    disk_stamp,
                },
            );
        }

        metadata
    }

    /// Reads data according to `policy`, using the two-tier cache and calling
    /// `fetch` only when required by the policy and tier.
    pub async fn read_with_policy<T, E, F, Fut>(
        &self,
        scope: &CacheScope,
        key: &str,
        tier: CacheTier,
        policy: ReadPolicy,
        fetch: F,
    ) -> Result<ReadResult<T>, CacheReadError<E>>
    where
        T: DeserializeOwned + Serialize + Clone,
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        if matches!(tier, CacheTier::NoCache) {
            if policy == ReadPolicy::CacheOnly {
                return Err(CacheReadError::CacheMiss);
            }
            let value = fetch().await.map_err(CacheReadError::Live)?;
            let metadata = ReadMetadata::new(
                ReadSource::Live,
                CacheFreshness::NotApplicable,
                Utc::now(),
                ReadCoverage::Complete,
                None,
            );
            return Ok(ReadResult::new(value, metadata));
        }

        match policy {
            ReadPolicy::CacheOnly => self
                .read_cached(scope, key, tier)
                .ok_or(CacheReadError::CacheMiss),
            ReadPolicy::PreferFreshCache => {
                if let Some(cached) = self.read_cached(scope, key, tier)
                    && cached.metadata().freshness() == CacheFreshness::Fresh
                {
                    return Ok(cached);
                }
                let value = fetch().await.map_err(CacheReadError::Live)?;
                let metadata = self.write_cached(scope, key, tier, &value);
                Ok(ReadResult::new(value, metadata))
            }
            ReadPolicy::Refresh => {
                let value = fetch().await.map_err(CacheReadError::Live)?;
                let metadata = self.write_cached(scope, key, tier, &value);
                Ok(ReadResult::new(value, metadata))
            }
            ReadPolicy::RefreshOrCached => match fetch().await {
                Ok(value) => {
                    let metadata = self.write_cached(scope, key, tier, &value);
                    Ok(ReadResult::new(value, metadata))
                }
                Err(err) => {
                    if let Some(cached) = self.read_cached::<T>(scope, key, tier) {
                        let cached_meta = cached.metadata().clone();
                        let fallback_meta = ReadMetadata::new(
                            cached_meta.source(),
                            CacheFreshness::Stale,
                            cached_meta.observed_at(),
                            cached_meta.coverage(),
                            Some(ErrorCode::ServiceUnavailable),
                        );
                        Ok(ReadResult::new(cached.into_data(), fallback_meta))
                    } else {
                        Err(CacheReadError::Live(err))
                    }
                }
            },
        }
    }

    /// Removes a single `(scope, key)` entry from L1 memory and L2 disk.
    pub fn invalidate(&self, scope: &CacheScope, key: &str) {
        {
            let mut guard = self
                .inner
                .memory
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(&(scope.clone(), key.to_owned()));
        }

        if let Some(root) = self.inner.directory.as_ref() {
            let path = entry_file_path(root, scope, key);
            if path.exists() {
                let file_cache = JsonFileCache::<DiskCacheRecord>::new(
                    &path,
                    DISK_CACHE_SCHEMA_VERSION,
                    DISK_CACHE_SERVICE,
                );
                let _ = file_cache.clear();
            }
        }
    }

    /// Removes all entries in `scope` whose key starts with `prefix` from L1
    /// memory and L2 disk.
    pub fn invalidate_prefix(&self, scope: &CacheScope, prefix: &str) {
        {
            let mut guard = self
                .inner
                .memory
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.retain(|(entry_scope, entry_key), _| {
                !(entry_scope == scope && entry_key.starts_with(prefix))
            });
        }

        let Some(root) = self.inner.directory.as_ref() else {
            return;
        };
        let scope_dir = scope_directory(root, scope);
        let Ok(entries) = fs::read_dir(&scope_dir) else {
            return;
        };
        let expected_scope_id = scope.hashed_id();

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let file_cache = JsonFileCache::<DiskCacheRecord>::new(
                &path,
                DISK_CACHE_SCHEMA_VERSION,
                DISK_CACHE_SERVICE,
            );
            if let Ok(Some(envelope)) = file_cache.read_preserving_invalid()
                && envelope.payload.scope_id == expected_scope_id
                && envelope.payload.key.starts_with(prefix)
            {
                let _ = file_cache.clear();
            }
        }
    }

    /// Removes all entries for `CacheScope::Account(account)` from L1 and L2.
    pub fn clear_account(&self, account: &str) {
        let scope = CacheScope::Account(account.to_owned());
        {
            let mut guard = self
                .inner
                .memory
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.retain(|(entry_scope, _), _| entry_scope != &scope);
        }

        if let Some(root) = self.inner.directory.as_ref() {
            let scope_dir = scope_directory(root, &scope);
            let _ = fs::remove_dir_all(&scope_dir);
        }
    }

    /// Removes all entries across every scope from L1 and L2.
    /// Updates the dynamic TTL configuration used by service-cache callers.
    pub fn set_ttl_config(&self, config: crate::api::runtime::CacheTtlConfig) {
        if let Ok(mut guard) = self.inner.ttl_config.write() {
            *guard = config;
        }
    }

    /// Returns a snapshot of the active dynamic TTL configuration.
    pub fn ttl_config(&self) -> crate::api::runtime::CacheTtlConfig {
        self.inner
            .ttl_config
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Returns memory entry count and L2 disk file count / byte size.
    pub fn stats(&self) -> ServiceCacheStats {
        let memory_entries = self
            .inner
            .memory
            .read()
            .map(|guard| guard.len())
            .unwrap_or(0);
        let (disk_files, disk_bytes) = self
            .inner
            .directory
            .as_deref()
            .map(scan_service_cache_disk)
            .unwrap_or((0, 0));
        ServiceCacheStats {
            memory_entries,
            disk_files,
            disk_bytes,
        }
    }

    pub fn clear_all(&self) {
        {
            let mut guard = self
                .inner
                .memory
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.clear();
        }

        let Some(root) = self.inner.directory.as_ref() else {
            return;
        };
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == PUBLIC_SCOPE_DIR || name.starts_with(ACCOUNT_SCOPE_DIR_PREFIX) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

const MAX_FUTURE_CLOCK_SKEW_SECS: i64 = 5 * 60;

fn compute_freshness(saved_at: DateTime<Utc>, ttl: Duration) -> CacheFreshness {
    let elapsed = Utc::now().signed_duration_since(saved_at);
    if elapsed < chrono::Duration::zero() {
        return if elapsed >= chrono::Duration::seconds(-MAX_FUTURE_CLOCK_SKEW_SECS) {
            CacheFreshness::Fresh
        } else {
            CacheFreshness::Stale
        };
    }
    let Ok(elapsed_std) = elapsed.to_std() else {
        return CacheFreshness::Stale;
    };
    if elapsed_std <= ttl {
        CacheFreshness::Fresh
    } else {
        CacheFreshness::Stale
    }
}

fn scope_directory(root: &Path, scope: &CacheScope) -> PathBuf {
    root.join(scope.dir_name())
}

fn entry_file_path(root: &Path, scope: &CacheScope, key: &str) -> PathBuf {
    let prefix = sanitize_key_prefix(key);
    let key_hash = &sha1_hex(key)[..16];
    let filename = if prefix.is_empty() {
        format!("{key_hash}.json")
    } else {
        format!("{prefix}_{key_hash}.json")
    };
    scope_directory(root, scope).join(filename)
}

fn sanitize_key_prefix(key: &str) -> String {
    let mut sanitized = String::with_capacity(key.len().min(MAX_SANITIZED_KEY_PREFIX));
    for ch in key.chars() {
        if sanitized.len() >= MAX_SANITIZED_KEY_PREFIX {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            sanitized.push(ch);
        } else {
            sanitized.push('_');
        }
    }
    sanitized.trim_matches('_').to_owned()
}

fn sha1_hex(input: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn scan_service_cache_disk(root: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let Ok(entries) = fs::read_dir(root) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str == PUBLIC_SCOPE_DIR || name_str.starts_with(ACCOUNT_SCOPE_DIR_PREFIX) {
                let (sub_files, sub_bytes) = scan_service_cache_dir_files(&path);
                files += sub_files;
                bytes += sub_bytes;
            }
        }
    }
    (files, bytes)
}

fn scan_service_cache_dir_files(dir: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            files += 1;
            bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    (files, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use uuid::Uuid;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct SamplePayload {
        title: String,
        count: u32,
    }

    struct TempCacheDir {
        path: PathBuf,
    }

    impl TempCacheDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("thukit_service_cache_test_{label}_{}", Uuid::new_v4()));
            fs::create_dir_all(&path).expect("create temp cache dir");
            Self { path }
        }

        fn path(&self) -> PathBuf {
            self.path.clone()
        }
    }

    impl Drop for TempCacheDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn collect_all_paths(root: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir(root) else {
            return out;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.push(path.clone());
                out.extend(collect_all_paths(&path));
            } else {
                out.push(path);
            }
        }
        out
    }

    #[test]
    fn tier_helpers_match_contract() {
        let d = Duration::from_secs(60);
        assert_eq!(CacheTier::NoCache.ttl(), None);
        assert!(!CacheTier::NoCache.is_persistent());

        assert_eq!(CacheTier::ShortMemory(d).ttl(), Some(d));
        assert!(!CacheTier::ShortMemory(d).is_persistent());

        assert_eq!(CacheTier::MediumPersistent(d).ttl(), Some(d));
        assert!(CacheTier::MediumPersistent(d).is_persistent());

        assert_eq!(CacheTier::LongPersistent(d).ttl(), Some(d));
        assert!(CacheTier::LongPersistent(d).is_persistent());
    }

    #[test]
    fn l1_memory_hit_and_miss() {
        let cache = ServiceCache::memory_only();
        assert!(!cache.is_persistent_enabled());

        let scope = CacheScope::Public;
        let tier = CacheTier::ShortMemory(Duration::from_secs(60));

        assert!(cache.read_cached::<SamplePayload>(&scope, "news", tier).is_none());

        let payload = SamplePayload {
            title: "Campus Notice".into(),
            count: 3,
        };
        let write_meta = cache.write_cached(&scope, "news", tier, &payload);
        assert_eq!(write_meta.source(), ReadSource::Live);

        let hit = cache
            .read_cached::<SamplePayload>(&scope, "news", tier)
            .expect("expected L1 hit");
        assert_eq!(hit.data(), &payload);
        assert_eq!(hit.metadata().source(), ReadSource::MemoryCache);
        assert_eq!(hit.metadata().freshness(), CacheFreshness::Fresh);
        assert_eq!(hit.metadata().coverage(), ReadCoverage::Complete);
        assert_eq!(hit.metadata().observed_at(), write_meta.observed_at());
    }

    #[test]
    fn l2_disk_persistence_survives_new_instance_and_promotes_to_l1() {
        let dir = TempCacheDir::new("l2_persist");
        let scope = CacheScope::Account("2020010001".into());
        let tier = CacheTier::MediumPersistent(Duration::from_secs(300));
        let payload = SamplePayload {
            title: "Grades".into(),
            count: 42,
        };

        let first = ServiceCache::with_directory(dir.path());
        assert!(first.is_persistent_enabled());
        let write_meta = first.write_cached(&scope, "registrar:grades", tier, &payload);

        // Fresh instance with cold L1 should hit L2 disk first.
        let second = ServiceCache::with_directory(dir.path());
        let disk_hit = second
            .read_cached::<SamplePayload>(&scope, "registrar:grades", tier)
            .expect("expected L2 disk hit");
        assert_eq!(disk_hit.data(), &payload);
        assert_eq!(disk_hit.metadata().source(), ReadSource::PersistentCache);
        assert_eq!(disk_hit.metadata().freshness(), CacheFreshness::Fresh);
        assert_eq!(disk_hit.metadata().observed_at(), write_meta.observed_at());

        // Second read on the same instance should now be served from promoted L1.
        let mem_hit = second
            .read_cached::<SamplePayload>(&scope, "registrar:grades", tier)
            .expect("expected promoted L1 hit");
        assert_eq!(mem_hit.data(), &payload);
        assert_eq!(mem_hit.metadata().source(), ReadSource::MemoryCache);
        assert_eq!(mem_hit.metadata().observed_at(), write_meta.observed_at());
    }

    #[test]
    fn ttl_fresh_vs_stale_classification() {
        let cache = ServiceCache::memory_only();
        let scope = CacheScope::Public;
        let payload = SamplePayload {
            title: "Weather".into(),
            count: 1,
        };

        let fresh_tier = CacheTier::ShortMemory(Duration::from_secs(60));
        cache.write_cached(&scope, "weather", fresh_tier, &payload);

        let fresh = cache
            .read_cached::<SamplePayload>(&scope, "weather", fresh_tier)
            .expect("expected fresh hit");
        assert_eq!(fresh.metadata().freshness(), CacheFreshness::Fresh);

        std::thread::sleep(Duration::from_millis(25));

        let expired_tier = CacheTier::ShortMemory(Duration::from_millis(10));
        let stale = cache
            .read_cached::<SamplePayload>(&scope, "weather", expired_tier)
            .expect("expected stale hit");
        assert_eq!(stale.metadata().freshness(), CacheFreshness::Stale);
        assert_eq!(stale.data(), &payload);
    }

    #[tokio::test]
    async fn no_cache_never_stores_and_handles_policies() {
        let dir = TempCacheDir::new("no_cache");
        let cache = ServiceCache::with_directory(dir.path());
        let scope = CacheScope::Public;
        let payload = SamplePayload {
            title: "Transient".into(),
            count: 7,
        };

        let meta = cache.write_cached(&scope, "otp", CacheTier::NoCache, &payload);
        assert_eq!(meta.source(), ReadSource::Live);
        assert!(
            cache
                .read_cached::<SamplePayload>(&scope, "otp", CacheTier::NoCache)
                .is_none()
        );
        assert!(collect_all_paths(&dir.path()).is_empty());

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = calls.clone();
        let err = cache
            .read_with_policy::<SamplePayload, &'static str, _, _>(
                &scope,
                "otp",
                CacheTier::NoCache,
                ReadPolicy::CacheOnly,
                || async move {
                    calls_ref.fetch_add(1, Ordering::SeqCst);
                    Ok(payload.clone())
                },
            )
            .await
            .expect_err("CacheOnly on NoCache must miss");
        assert_eq!(err, CacheReadError::CacheMiss);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let live = cache
            .read_with_policy::<SamplePayload, &'static str, _, _>(
                &scope,
                "otp",
                CacheTier::NoCache,
                ReadPolicy::PreferFreshCache,
                || async {
                    Ok(SamplePayload {
                        title: "Live".into(),
                        count: 9,
                    })
                },
            )
            .await
            .expect("PreferFreshCache on NoCache should fetch live");
        assert_eq!(live.metadata().source(), ReadSource::Live);
        assert_eq!(live.data().count, 9);
        assert!(collect_all_paths(&dir.path()).is_empty());
    }

    #[test]
    fn short_memory_never_writes_to_disk() {
        let dir = TempCacheDir::new("short_mem");
        let cache = ServiceCache::with_directory(dir.path());
        let scope = CacheScope::Account("alice".into());
        let tier = CacheTier::ShortMemory(Duration::from_secs(60));
        let payload = SamplePayload {
            title: "Session".into(),
            count: 1,
        };

        cache.write_cached(&scope, "ephemeral", tier, &payload);
        assert!(collect_all_paths(&dir.path()).is_empty());

        let second = ServiceCache::with_directory(dir.path());
        assert!(
            second
                .read_cached::<SamplePayload>(&scope, "ephemeral", tier)
                .is_none()
        );
    }

    #[tokio::test]
    async fn cache_only_never_calls_fetcher() {
        let cache = ServiceCache::memory_only();
        let scope = CacheScope::Public;
        let tier = CacheTier::ShortMemory(Duration::from_secs(60));
        let calls = Arc::new(AtomicUsize::new(0));

        // Miss case
        let c1 = calls.clone();
        let miss = cache
            .read_with_policy::<SamplePayload, &'static str, _, _>(
                &scope,
                "missing",
                tier,
                ReadPolicy::CacheOnly,
                || async move {
                    c1.fetch_add(1, Ordering::SeqCst);
                    Ok(SamplePayload {
                        title: "Nope".into(),
                        count: 0,
                    })
                },
            )
            .await;
        assert_eq!(miss.unwrap_err(), CacheReadError::CacheMiss);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        // Hit case (even when stale, CacheOnly returns cached without calling fetcher)
        let payload = SamplePayload {
            title: "Cached".into(),
            count: 5,
        };
        cache.write_cached(&scope, "present", tier, &payload);
        std::thread::sleep(Duration::from_millis(20));

        let c2 = calls.clone();
        let hit = cache
            .read_with_policy::<SamplePayload, &'static str, _, _>(
                &scope,
                "present",
                CacheTier::ShortMemory(Duration::from_millis(5)),
                ReadPolicy::CacheOnly,
                || async move {
                    c2.fetch_add(1, Ordering::SeqCst);
                    Ok(SamplePayload {
                        title: "ShouldNotRun".into(),
                        count: 99,
                    })
                },
            )
            .await
            .expect("CacheOnly should return existing stale entry");
        assert_eq!(hit.data(), &payload);
        assert_eq!(hit.metadata().freshness(), CacheFreshness::Stale);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn prefer_fresh_cache_skips_fetcher_when_fresh_and_refreshes_when_stale() {
        let cache = ServiceCache::memory_only();
        let scope = CacheScope::Public;
        let calls = Arc::new(AtomicUsize::new(0));

        let initial = SamplePayload {
            title: "v1".into(),
            count: 1,
        };
        cache.write_cached(&scope, "feed", CacheTier::ShortMemory(Duration::from_secs(60)), &initial);

        // Fresh -> skip fetcher
        let c1 = calls.clone();
        let res1 = cache
            .read_with_policy::<SamplePayload, &'static str, _, _>(
                &scope,
                "feed",
                CacheTier::ShortMemory(Duration::from_secs(60)),
                ReadPolicy::PreferFreshCache,
                || async move {
                    c1.fetch_add(1, Ordering::SeqCst);
                    Ok(SamplePayload {
                        title: "v2".into(),
                        count: 2,
                    })
                },
            )
            .await
            .expect("fresh hit");
        assert_eq!(res1.data(), &initial);
        assert_eq!(res1.metadata().source(), ReadSource::MemoryCache);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        // Stale -> invoke fetcher and update cache
        std::thread::sleep(Duration::from_millis(20));
        let c2 = calls.clone();
        let res2 = cache
            .read_with_policy::<SamplePayload, &'static str, _, _>(
                &scope,
                "feed",
                CacheTier::ShortMemory(Duration::from_millis(5)),
                ReadPolicy::PreferFreshCache,
                || async move {
                    c2.fetch_add(1, Ordering::SeqCst);
                    Ok(SamplePayload {
                        title: "v2".into(),
                        count: 2,
                    })
                },
            )
            .await
            .expect("stale refresh");
        assert_eq!(res2.data().title, "v2");
        assert_eq!(res2.metadata().source(), ReadSource::Live);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let cached = cache
            .read_cached::<SamplePayload>(
                &scope,
                "feed",
                CacheTier::ShortMemory(Duration::from_secs(60)),
            )
            .expect("updated cache");
        assert_eq!(cached.data().title, "v2");
    }

    #[tokio::test]
    async fn refresh_always_calls_fetcher_and_preserves_cache_on_live_error() {
        let dir = TempCacheDir::new("refresh_err");
        let cache = ServiceCache::with_directory(dir.path());
        let scope = CacheScope::Account("bob".into());
        let tier = CacheTier::LongPersistent(Duration::from_secs(300));
        let original = SamplePayload {
            title: "Original".into(),
            count: 10,
        };
        cache.write_cached(&scope, "profile", tier, &original);

        // Live error preserves existing cache untouched
        let err = cache
            .read_with_policy::<SamplePayload, &'static str, _, _>(
                &scope,
                "profile",
                tier,
                ReadPolicy::Refresh,
                || async { Err("upstream timeout") },
            )
            .await
            .expect_err("Refresh must surface live error");
        assert_eq!(err, CacheReadError::Live("upstream timeout"));

        let still_cached = cache
            .read_cached::<SamplePayload>(&scope, "profile", tier)
            .expect("old cache must remain intact");
        assert_eq!(still_cached.data(), &original);

        // Successful Refresh overwrites even when fresh
        let updated = SamplePayload {
            title: "Updated".into(),
            count: 20,
        };
        let refreshed = cache
            .read_with_policy::<SamplePayload, &'static str, _, _>(
                &scope,
                "profile",
                tier,
                ReadPolicy::Refresh,
                || async { Ok(updated.clone()) },
            )
            .await
            .expect("Refresh should succeed");
        assert_eq!(refreshed.data(), &updated);
        assert_eq!(refreshed.metadata().source(), ReadSource::Live);

        // Verify persisted on disk as well
        let cold = ServiceCache::with_directory(dir.path());
        let persisted = cold
            .read_cached::<SamplePayload>(&scope, "profile", tier)
            .expect("updated entry persisted");
        assert_eq!(persisted.data(), &updated);
    }

    #[test]
    fn account_isolation_hashed_filenames_and_clear_account() {
        let dir = TempCacheDir::new("accounts");
        let cache = ServiceCache::with_directory(dir.path());
        let tier = CacheTier::MediumPersistent(Duration::from_secs(300));

        let alice = CacheScope::Account("secret_alice_2024".into());
        let bob = CacheScope::Account("secret_bob_2024".into());
        let public = CacheScope::Public;

        cache.write_cached(
            &alice,
            "balance",
            tier,
            &SamplePayload {
                title: "Alice".into(),
                count: 100,
            },
        );
        cache.write_cached(
            &bob,
            "balance",
            tier,
            &SamplePayload {
                title: "Bob".into(),
                count: 200,
            },
        );
        cache.write_cached(
            &public,
            "balance",
            tier,
            &SamplePayload {
                title: "Public".into(),
                count: 0,
            },
        );

        // Ensure raw usernames never appear in any directory or file path on disk.
        let disk_paths = collect_all_paths(&dir.path());
        assert!(!disk_paths.is_empty());
        for path in &disk_paths {
            let text = path.to_string_lossy();
            assert!(!text.contains("secret_alice_2024"), "raw username leaked: {text}");
            assert!(!text.contains("secret_bob_2024"), "raw username leaked: {text}");
        }

        // Verify isolation
        assert_eq!(
            cache.read_cached::<SamplePayload>(&alice, "balance", tier).unwrap().data().count,
            100
        );
        assert_eq!(
            cache.read_cached::<SamplePayload>(&bob, "balance", tier).unwrap().data().count,
            200
        );

        // Clear Alice's account only
        cache.clear_account("secret_alice_2024");

        assert!(cache.read_cached::<SamplePayload>(&alice, "balance", tier).is_none());
        assert_eq!(
            cache.read_cached::<SamplePayload>(&bob, "balance", tier).unwrap().data().count,
            200
        );
        assert_eq!(
            cache.read_cached::<SamplePayload>(&public, "balance", tier).unwrap().data().count,
            0
        );

        // Verify Alice is also cleared on disk via a fresh instance
        let cold = ServiceCache::with_directory(dir.path());
        assert!(cold.read_cached::<SamplePayload>(&alice, "balance", tier).is_none());
        assert!(cold.read_cached::<SamplePayload>(&bob, "balance", tier).is_some());
        assert!(cold.read_cached::<SamplePayload>(&public, "balance", tier).is_some());
    }

    #[test]
    fn invalidate_removes_single_key_from_l1_and_l2() {
        let dir = TempCacheDir::new("invalidate");
        let cache = ServiceCache::with_directory(dir.path());
        let scope = CacheScope::Account("user1".into());
        let tier = CacheTier::MediumPersistent(Duration::from_secs(300));

        let p1 = SamplePayload {
            title: "One".into(),
            count: 1,
        };
        let p2 = SamplePayload {
            title: "Two".into(),
            count: 2,
        };
        cache.write_cached(&scope, "learn:courses", tier, &p1);
        cache.write_cached(&scope, "learn:todos", tier, &p2);

        cache.invalidate(&scope, "learn:courses");

        assert!(cache.read_cached::<SamplePayload>(&scope, "learn:courses", tier).is_none());
        assert_eq!(
            cache.read_cached::<SamplePayload>(&scope, "learn:todos", tier).unwrap().data(),
            &p2
        );

        let cold = ServiceCache::with_directory(dir.path());
        assert!(cold.read_cached::<SamplePayload>(&scope, "learn:courses", tier).is_none());
        assert_eq!(
            cold.read_cached::<SamplePayload>(&scope, "learn:todos", tier).unwrap().data(),
            &p2
        );
    }

    #[test]
    fn invalidate_prefix_removes_matching_keys_only_in_target_scope() {
        let dir = TempCacheDir::new("invalidate_prefix");
        let cache = ServiceCache::with_directory(dir.path());
        let alice = CacheScope::Account("alice".into());
        let bob = CacheScope::Account("bob".into());
        let tier = CacheTier::MediumPersistent(Duration::from_secs(300));

        let p = SamplePayload {
            title: "Item".into(),
            count: 1,
        };
        cache.write_cached(&alice, "learn:2025:courses", tier, &p);
        cache.write_cached(&alice, "learn:2025:homework", tier, &p);
        cache.write_cached(&alice, "library:loans", tier, &p);
        cache.write_cached(&bob, "learn:2025:courses", tier, &p);

        cache.invalidate_prefix(&alice, "learn:2025:");

        assert!(cache.read_cached::<SamplePayload>(&alice, "learn:2025:courses", tier).is_none());
        assert!(cache.read_cached::<SamplePayload>(&alice, "learn:2025:homework", tier).is_none());
        assert!(cache.read_cached::<SamplePayload>(&alice, "library:loans", tier).is_some());
        assert!(cache.read_cached::<SamplePayload>(&bob, "learn:2025:courses", tier).is_some());

        // Verify disk matches L1
        let cold = ServiceCache::with_directory(dir.path());
        assert!(cold.read_cached::<SamplePayload>(&alice, "learn:2025:courses", tier).is_none());
        assert!(cold.read_cached::<SamplePayload>(&alice, "learn:2025:homework", tier).is_none());
        assert!(cold.read_cached::<SamplePayload>(&alice, "library:loans", tier).is_some());
        assert!(cold.read_cached::<SamplePayload>(&bob, "learn:2025:courses", tier).is_some());
    }

    #[test]
    fn clear_all_empties_every_scope_in_l1_and_l2() {
        let dir = TempCacheDir::new("clear_all");
        let cache = ServiceCache::with_directory(dir.path());
        let tier = CacheTier::LongPersistent(Duration::from_secs(300));

        let p = SamplePayload {
            title: "Data".into(),
            count: 1,
        };
        cache.write_cached(&CacheScope::Public, "bus", tier, &p);
        cache.write_cached(&CacheScope::Account("alice".into()), "card", tier, &p);

        cache.clear_all();

        assert!(cache.read_cached::<SamplePayload>(&CacheScope::Public, "bus", tier).is_none());
        assert!(
            cache
                .read_cached::<SamplePayload>(&CacheScope::Account("alice".into()), "card", tier)
                .is_none()
        );

        let cold = ServiceCache::with_directory(dir.path());
        assert!(cold.read_cached::<SamplePayload>(&CacheScope::Public, "bus", tier).is_none());
        assert!(
            cold.read_cached::<SamplePayload>(&CacheScope::Account("alice".into()), "card", tier)
                .is_none()
        );
    }

    #[test]
    fn read_cached_adopts_fresher_l2_write_from_another_handle_over_l1() {
        let dir = TempCacheDir::new("cross_handle_l2_sync");
        let handle_a = ServiceCache::with_directory(dir.path());
        let handle_b = ServiceCache::with_directory(dir.path());
        let scope = CacheScope::Account("alice".into());
        let tier = CacheTier::MediumPersistent(Duration::from_secs(300));

        let v1 = SamplePayload {
            title: "v1".into(),
            count: 1,
        };
        let v2 = SamplePayload {
            title: "v2".into(),
            count: 2,
        };

        // Handle A writes v1 into both L1 and L2.
        handle_a.write_cached(&scope, "courses", tier, &v1);
        let first_read = handle_a
            .read_cached::<SamplePayload>(&scope, "courses", tier)
            .expect("handle A should hit L1 for v1");
        assert_eq!(first_read.data(), &v1);
        assert_eq!(first_read.metadata().source(), ReadSource::MemoryCache);

        // Ensure strictly newer timestamp on L2 write from Handle B.
        std::thread::sleep(Duration::from_millis(5));
        handle_b.write_cached(&scope, "courses", tier, &v2);

        // Handle A must notice the newer L2 file and adopt v2 (updating its L1).
        let synced_read = handle_a
            .read_cached::<SamplePayload>(&scope, "courses", tier)
            .expect("handle A should adopt fresher v2 from L2");
        assert_eq!(synced_read.data(), &v2);
        assert_eq!(synced_read.metadata().source(), ReadSource::PersistentCache);

        // Subsequent read on Handle A hits L1 with v2 without re-reading L2.
        let cached_read = handle_a
            .read_cached::<SamplePayload>(&scope, "courses", tier)
            .expect("handle A should now serve v2 from L1");
        assert_eq!(cached_read.data(), &v2);
        assert_eq!(cached_read.metadata().source(), ReadSource::MemoryCache);
    }

    #[test]
    fn empty_collection_round_trips_through_l2_disk() {
        let dir = TempCacheDir::new("empty_vec");
        let scope = CacheScope::Account("student".into());
        let tier = CacheTier::MediumPersistent(Duration::from_secs(300));
        let empty: Vec<String> = Vec::new();

        let first = ServiceCache::with_directory(dir.path());
        first.write_cached(&scope, "learn:todos", tier, &empty);

        let second = ServiceCache::with_directory(dir.path());
        let hit = second
            .read_cached::<Vec<String>>(&scope, "learn:todos", tier)
            .expect("empty Vec must persist cleanly through L2");
        assert!(hit.data().is_empty());
        assert_eq!(hit.metadata().source(), ReadSource::PersistentCache);
    }

    #[tokio::test]
    async fn refresh_or_cached_falls_back_to_stale_cache_when_live_fetch_fails() {
        let dir = TempCacheDir::new("refresh_or_cached_fallback");
        let cache = ServiceCache::with_directory(dir.path());
        let scope = CacheScope::Account("student".into());
        let tier = CacheTier::MediumPersistent(Duration::from_secs(300));
        let seed = SamplePayload { title: "cached-v1".into(), count: 7 };

        cache.write_cached(&scope, "feed", tier, &seed);

        let result = cache
            .read_with_policy(
                &scope,
                "feed",
                tier,
                ReadPolicy::RefreshOrCached,
                || async { Err::<SamplePayload, &'static str>("upstream 503") },
            )
            .await
            .expect("RefreshOrCached must fall back to cached entry on live failure");
        assert_eq!(result.data(), &seed);
        assert_eq!(result.metadata().source(), ReadSource::MemoryCache);
        assert_eq!(result.metadata().freshness(), CacheFreshness::Stale);
        assert_eq!(
            result.metadata().refresh_failure(),
            Some(ErrorCode::ServiceUnavailable)
        );
    }

    #[tokio::test]
    async fn refresh_or_cached_returns_live_error_when_cache_empty() {
        let cache = ServiceCache::memory_only();
        let scope = CacheScope::Account("student".into());
        let tier = CacheTier::ShortMemory(Duration::from_secs(60));

        let err = cache
            .read_with_policy(
                &scope,
                "missing",
                tier,
                ReadPolicy::RefreshOrCached,
                || async { Err::<SamplePayload, &'static str>("network down") },
            )
            .await
            .unwrap_err();
        assert_eq!(err, CacheReadError::Live("network down"));
    }

    #[test]
    fn compute_freshness_tolerates_minor_ntp_skew_but_marks_far_future_stale() {
        let ttl = Duration::from_secs(60);
        let slight_future = Utc::now() + chrono::Duration::seconds(30);
        assert_eq!(compute_freshness(slight_future, ttl), CacheFreshness::Fresh);

        let far_future = Utc::now() + chrono::Duration::minutes(10);
        assert_eq!(compute_freshness(far_future, ttl), CacheFreshness::Stale);
    }
}
