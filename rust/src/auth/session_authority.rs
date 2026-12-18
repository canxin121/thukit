//! Durable, root-scoped revocation. This file contains no account or secret.
//! Lock order is authority -> session/vault. Never hold a session/vault lock
//! while acquiring this lock. A captured lease may be checked, never refreshed
//! by a response writer; only a new explicit login creates a new generation.
use super::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, RwLock},
    time::{Duration as StdDuration, Instant},
};

const AUTHORITY_FILE: &str = "campus-auth-authority-v1.json";
const AUTHORITY_LOCK: &str = "campus-auth-authority-v1.lock";
const LEGACY_GENERATION: &str = "legacy-v1";
const AUTHORITY_LOCK_BUDGET: StdDuration = StdDuration::from_millis(400);
const AUTHORITY_LOCK_INITIAL_BACKOFF: StdDuration = StdDuration::from_millis(5);
const AUTHORITY_LOCK_MAX_BACKOFF: StdDuration = StdDuration::from_millis(40);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Authority {
    schema: u32,
    generation: String,
    revoked: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SessionLease {
    root: PathBuf,
    generation: String,
}

impl fmt::Debug for SessionLease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionLease([private authority])")
    }
}

fn canonical_authority_lock_key(root: &Path) -> PathBuf {
    fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

fn authority_process_rwlock(root: &Path) -> Arc<RwLock<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<RwLock<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = canonical_authority_lock_key(root);
    let mut guard = map.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard
        .entry(key)
        .or_insert_with(|| Arc::new(RwLock::new(())))
        .clone()
}

fn try_lock_file_with_retry(file: &File, shared: bool) -> Result<(), String> {
    let deadline = Instant::now() + AUTHORITY_LOCK_BUDGET;
    let mut backoff = AUTHORITY_LOCK_INITIAL_BACKOFF;
    loop {
        let attempt = if shared {
            fs2::FileExt::try_lock_shared(file)
        } else {
            fs2::FileExt::try_lock_exclusive(file)
        };
        if attempt.is_ok() {
            return Ok(());
        }
        let now = Instant::now();
        if now >= deadline {
            return Err("session authority busy".to_owned());
        }
        let remaining = deadline.saturating_duration_since(now);
        std::thread::sleep(backoff.min(remaining));
        backoff = (backoff * 2).min(AUTHORITY_LOCK_MAX_BACKOFF);
    }
}

fn with_lock_mode<T>(
    root: &Path,
    shared: bool,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    ensure_private_directory(root)?;
    let inproc = authority_process_rwlock(root);
    let _read_guard;
    let _write_guard;
    if shared {
        _read_guard = Some(inproc.read().unwrap_or_else(|poisoned| poisoned.into_inner()));
        _write_guard = None;
    } else {
        _read_guard = None;
        _write_guard = Some(
            inproc
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
    }
    let path = root.join(AUTHORITY_LOCK);
    reject_symlink(&path)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(&path)
        .map_err(|_| "session authority unavailable".to_owned())?;
    private_file_permissions(&path)?;
    // Coordinate in-process readers/writers via RwLock and absorb brief
    // cross-process fsync windows with bounded backoff without freezing UI.
    try_lock_file_with_retry(&file, shared)?;
    let result = action();
    let unlock = file.unlock();
    if result.is_ok() && unlock.is_err() {
        return Err("session authority unavailable".to_owned());
    }
    result
}

fn with_lock<T>(root: &Path, action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    with_lock_mode(root, false, action)
}

fn with_shared_lock<T>(
    root: &Path,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    with_lock_mode(root, true, action)
}

fn read_unlocked(root: &Path) -> Result<Authority, String> {
    let path = root.join(AUTHORITY_FILE);
    reject_symlink(&path)?;
    match fs::metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Ok(Authority {
                schema: 1,
                generation: LEGACY_GENERATION.to_owned(),
                revoked: false,
            });
        }
        Err(_) => return Err("session authority unavailable".to_owned()),
        Ok(m) if m.len() > 1024 || m.len() == 0 => {
            return Err("session authority invalid".to_owned());
        }
        Ok(_) => {}
    }
    private_file_permissions(&path)?;
    let value: Authority = serde_json::from_slice(
        &fs::read(path).map_err(|_| "session authority unavailable".to_owned())?,
    )
    .map_err(|_| "session authority invalid".to_owned())?;
    if value.schema != 1
        || (value.generation != LEGACY_GENERATION
            && uuid::Uuid::parse_str(&value.generation).is_err())
    {
        return Err("session authority invalid".to_owned());
    }
    Ok(value)
}

fn write_unlocked(root: &Path, value: &Authority) -> Result<(), String> {
    let destination = root.join(AUTHORITY_FILE);
    reject_symlink(&destination)?;
    let temporary = root.join(format!(".auth-authority-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = private_writer(&temporary)?;
        let bytes =
            serde_json::to_vec(value).map_err(|_| "session authority invalid".to_owned())?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| "session authority unavailable".to_owned())?;
        drop(file);
        commit_file(&temporary, &destination)?;
        #[cfg(unix)]
        File::open(root)
            .and_then(|f| f.sync_all())
            .map_err(|_| "session authority unavailable".to_owned())?;
        Ok(())
    })();
    let _ = fs::remove_file(temporary);
    result
}

impl SessionLease {
    pub(crate) fn belongs_to(&self, root: &Path) -> bool {
        self.root == root
    }

    pub(crate) fn current(root: &Path) -> Result<Option<Self>, String> {
        with_shared_lock(root, || {
            let state = read_unlocked(root)?;
            Ok((!state.revoked).then(|| Self {
                root: root.to_owned(),
                generation: state.generation,
            }))
        })
    }

    pub(crate) fn check_current(&self) -> Result<bool, String> {
        with_shared_lock(&self.root, || {
            let state = read_unlocked(&self.root)?;
            Ok(!state.revoked && state.generation == self.generation)
        })
    }

    pub(crate) fn is_current(&self) -> bool {
        self.check_current().unwrap_or(false)
    }

    pub(crate) fn with_current<T>(
        &self,
        action: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        with_lock(&self.root, || {
            let state = read_unlocked(&self.root)?;
            if state.revoked || state.generation != self.generation {
                return Err("session authority revoked".to_owned());
            }
            action()
        })
    }
}

/// Read both files under the same generation and session lock. A tombstone
/// suppresses all pre-logout metadata, even if physical deletion previously
/// failed. Metadata alone is still never live authentication proof.
pub(crate) fn load_authorized_state(
    root: &Path,
) -> Result<
    (
        Option<SessionLease>,
        Option<ResumeSnapshot>,
        Option<ResumeAccountMetadata>,
    ),
    String,
> {
    with_lock(root, || {
        let state = read_unlocked(root)?;
        if state.revoked {
            return Ok((None, None, None));
        }
        let lease = SessionLease {
            root: root.to_owned(),
            generation: state.generation,
        };
        with_session_store_lock(root, || {
            let metadata = load_account_metadata_at_unlocked(&root.join(ACCOUNT_METADATA_FILE))?;
            let snapshot = load_at_unlocked(&root.join(SESSION_FILE))?;
            Ok((Some(lease), snapshot, metadata))
        })
    })
}

/// Open only an explicit user login. Publish a tombstone first; failed cleanup
/// cannot accidentally make old files current under the new generation.
/// Same-account recovery metadata may survive a failed fresh login, but an
/// account switch must not restore the previous account's locator.
pub(crate) fn begin_explicit_authority(
    root: &Path,
    username: &str,
) -> Result<SessionLease, String> {
    begin_explicit_authority_with_opt_in(root, username, true)
}

pub(crate) fn begin_explicit_authority_with_opt_in(
    root: &Path,
    username: &str,
    remember_credentials: bool,
) -> Result<SessionLease, String> {
    with_lock(root, || {
        let previous = read_unlocked(root)?;
        let mut state = Authority {
            schema: 1,
            generation: uuid::Uuid::new_v4().to_string(),
            revoked: true,
        };
        write_unlocked(root, &state)?;
        with_session_store_lock(root, || {
            clear_at_unlocked(&root.join(SESSION_FILE))?;
            let metadata = load_account_metadata_at_unlocked(&root.join(ACCOUNT_METADATA_FILE))?;
            if previous.revoked || metadata.as_ref().is_some_and(|m| m.username != username) {
                clear_at_unlocked(&root.join(ACCOUNT_METADATA_FILE))?;
            } else if !remember_credentials {
                if let Some(metadata) = metadata {
                    save_account_metadata_at_unlocked(
                        &root.join(ACCOUNT_METADATA_FILE),
                        &metadata.with_credentials_saved(false),
                    )?;
                }
            }
            Ok(())
        })?;
        state.revoked = false;
        write_unlocked(root, &state)?;
        Ok(SessionLease {
            root: root.to_owned(),
            generation: state.generation,
        })
    })
}

/// Revoke before deletion. A stale runtime must not delete the newer account's
/// files. Return cleanup errors even when logical revocation succeeded.
pub(crate) fn revoke_authority(
    root: &Path,
    lease: Option<&SessionLease>,
    username: Option<&str>,
) -> Result<(), String> {
    with_lock(root, || {
        let state = read_unlocked(root)?;
        // An already-signed-out runtime owns no authority to revoke a later
        // login in another window. Never treat absence of a lease as a wildcard.
        if lease.is_none() && !state.revoked {
            return Ok(());
        }
        if let Some(lease) = lease {
            if !lease.belongs_to(root) || (!state.revoked && state.generation != lease.generation) {
                return Ok(()); // A newer explicit login already superseded us.
            }
        }
        write_unlocked(
            root,
            &Authority {
                schema: 1,
                generation: uuid::Uuid::new_v4().to_string(),
                revoked: true,
            },
        )?;
        let credential_result = username
            .map(|name| crate::credential_store::clear_at_root(root, name))
            .transpose();
        let session_result = clear_at_root(root);
        if credential_result.is_err() || session_result.is_err() {
            return Err("session revocation cleanup incomplete".to_owned());
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    };
    use std::thread;

    #[test]
    fn concurrent_check_current_succeeds_without_busy_errors() {
        let root =
            std::env::temp_dir().join(format!("thukit-auth-conc-read-{}", uuid::Uuid::new_v4()));
        let lease = begin_explicit_authority(&root, "2020000001").expect("begin authority");
        let threads = 12usize;
        let iterations = 40usize;
        let barrier = Arc::new(Barrier::new(threads));
        let mut handles = Vec::with_capacity(threads);

        for _ in 0..threads {
            let lease = lease.clone();
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                for _ in 0..iterations {
                    assert_eq!(lease.check_current(), Ok(true));
                }
            }));
        }
        for handle in handles {
            handle.join().expect("reader thread should succeed");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn interleaved_write_and_read_checks_never_fail() {
        let root =
            std::env::temp_dir().join(format!("thukit-auth-rw-interleave-{}", uuid::Uuid::new_v4()));
        let lease = begin_explicit_authority(&root, "2020000001").expect("begin authority");
        let done = Arc::new(AtomicBool::new(false));
        let barrier = Arc::new(Barrier::new(5));

        let writer_lease = lease.clone();
        let writer_root = root.clone();
        let writer_done = Arc::clone(&done);
        let writer_barrier = Arc::clone(&barrier);
        let writer = thread::spawn(move || {
            writer_barrier.wait();
            for i in 0..25u32 {
                let cookies = format!(r#"[{{"i":{i}}}]"#);
                let snapshot = ResumeSnapshot::new("2020000001", cookies.as_bytes())
                    .expect("valid snapshot")
                    .with_device_fingerprint("0123456789abcdef0123456789abcdef")
                    .expect("valid device fingerprint");
                let res = writer_lease.with_current(|| save_at_root(&writer_root, &snapshot));
                assert!(res.is_ok(), "writer iteration {i} failed: {res:?}");
            }
            writer_done.store(true, Ordering::Release);
        });

        let mut readers = Vec::new();
        for _ in 0..4 {
            let reader_lease = lease.clone();
            let reader_done = Arc::clone(&done);
            let reader_barrier = Arc::clone(&barrier);
            readers.push(thread::spawn(move || {
                reader_barrier.wait();
                let mut checks = 0usize;
                while !reader_done.load(Ordering::Acquire) || checks < 20 {
                    assert_eq!(reader_lease.check_current(), Ok(true));
                    checks += 1;
                }
            }));
        }

        writer.join().expect("writer thread should succeed");
        for reader in readers {
            reader.join().expect("reader thread should succeed");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn external_exclusive_lock_times_out_within_bounded_budget() {
        let root =
            std::env::temp_dir().join(format!("thukit-auth-ext-lock-{}", uuid::Uuid::new_v4()));
        let lease = begin_explicit_authority(&root, "2020000001").expect("begin authority");
        let lock_path = root.join(AUTHORITY_LOCK);
        let holder = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(&lock_path)
            .expect("open lock file");
        holder
            .lock_exclusive()
            .expect("acquire external exclusive lock");

        let started = Instant::now();
        let write_err = with_lock(&root, || Ok(()));
        let elapsed = started.elapsed();

        let _ = holder.unlock();
        drop(holder);

        assert_eq!(write_err, Err("session authority busy".to_owned()));
        assert!(
            elapsed >= StdDuration::from_millis(350),
            "expected bounded retry wait, got {elapsed:?}"
        );
        assert!(
            elapsed < StdDuration::from_millis(1500),
            "expected bounded timeout without hanging, got {elapsed:?}"
        );
        // Once external lock is released, normal reads succeed immediately.
        assert_eq!(lease.check_current(), Ok(true));
        let _ = fs::remove_dir_all(&root);
    }
}
