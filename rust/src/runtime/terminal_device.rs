//! Terminal-only, non-secret device identity. Never stores a login session.
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Derives a deterministic 32-character lowercase hex device fingerprint from a
/// caller-supplied seed using domain-separated SHA-256
/// (`"thudo-device-v1:" + seed.trim()`), truncated to 128 bits (first 16 bytes).
/// Never leaks raw caller or platform IDs.
pub(super) fn derive_stable_fingerprint(seed: &str) -> String {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    ctx.update(b"thudo-device-v1:");
    ctx.update(seed.trim().as_bytes());
    let digest = ctx.finish();
    encode_hex_lower(&digest.as_ref()[..16])
}

/// Fail before login if the device identity cannot be retained. Silently
/// generating another fingerprint would cause repeated MFA/device entries.
pub(super) fn resolve(cache: &Path) -> Result<String, String> {
    resolve_inner(cache).map_err(|_| "terminal_device_metadata_unavailable".to_owned())
}

/// Resolves the device marker used by a persisted application runtime.
///
/// Older THYou builds created this non-secret marker with the process umask,
/// which commonly resulted in `0644` on macOS.  The current runtime requires
/// owner-only permissions because the marker is sent as part of the trusted
/// device protocol.  Migrate only that known legacy shape in the already
/// private application directory; all other unsafe shapes remain fail-closed.
pub(super) fn resolve_persistent(cache: &Path) -> Result<String, String> {
    resolve_inner_with_legacy_permission_migration(cache)
        .map_err(|_| "terminal_device_metadata_unavailable".to_owned())
}

/// Resolves the device marker under `persistence_root` (`data_root`), optionally
/// deriving it from a caller-injected `external_seed`.
///
/// When `external_seed` is `Some(s)` with `!s.trim().is_empty()`, derives the
/// deterministic 32-char lowercase hex fingerprint via
/// [`derive_stable_fingerprint`], atomically syncs it to
/// `persistence_root/.thudo-device-fingerprint` (`0600`, no-op if already
/// matching), and returns it. Otherwise falls back to Rust's own data-directory
/// `.thudo-device-fingerprint` file (migrating from `legacy_cache_path` if
/// present).
pub(super) fn resolve_persistent_in_root_with_seed(
    persistence_root: &Path,
    legacy_cache_path: &Path,
    external_seed: Option<&str>,
) -> Result<String, String> {
    resolve_persistent_in_root_with_seed_inner(persistence_root, legacy_cache_path, external_seed)
        .map_err(|_| "terminal_device_metadata_unavailable".to_owned())
}

fn resolve_persistent_in_root_with_seed_inner(
    persistence_root: &Path,
    legacy_cache_path: &Path,
    external_seed: Option<&str>,
) -> io::Result<String> {
    if let Some(seed) = external_seed.map(str::trim).filter(|s| !s.is_empty()) {
        let fingerprint = derive_stable_fingerprint(seed);
        sync_device_fingerprint_in_dir(persistence_root, &fingerprint)?;
        return Ok(fingerprint);
    }
    resolve_in_root_with_migration(persistence_root, legacy_cache_path)
}

fn sync_device_fingerprint_in_dir(dir: &Path, fingerprint: &str) -> io::Result<()> {
    if !dir.is_absolute() {
        return Err(io::Error::other("absolute_device_path_required"));
    }
    crate::telemetry::private_dir(dir)?;
    let path = dir.join(super::DEVICE_FINGERPRINT_FILE);
    match fs::symlink_metadata(&path) {
        Ok(meta) => {
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Err(io::Error::other("unsafe_device_file"));
            }
            if let Ok(existing) = read_validated_device_file(&path, true) {
                if existing == fingerprint {
                    return Ok(());
                }
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }

    let tmp = dir.join(format!(
        "{}.{}.tmp",
        super::DEVICE_FINGERPRINT_FILE,
        uuid::Uuid::new_v4().simple()
    ));
    let write_result = (|| -> io::Result<()> {
        let mut file = crate::telemetry::new_private_file(&tmp)?;
        file.write_all(fingerprint.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, &path)
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_result
}

fn resolve_inner(cache: &Path) -> io::Result<String> {
    resolve_inner_with_policy(cache, false)
}

fn resolve_inner_with_legacy_permission_migration(cache: &Path) -> io::Result<String> {
    resolve_inner_with_policy(cache, true)
}

fn resolve_in_root_with_migration(
    persistence_root: &Path,
    legacy_cache_path: &Path,
) -> io::Result<String> {
    if !persistence_root.is_absolute() {
        return Err(io::Error::other("absolute_device_path_required"));
    }
    crate::telemetry::private_dir(persistence_root)?;
    let target_path = persistence_root.join(super::DEVICE_FINGERPRINT_FILE);
    if !target_path.exists() {
        if let Some(legacy_parent) = legacy_cache_path.parent() {
            if legacy_parent != persistence_root {
                let legacy_path = legacy_parent.join(super::DEVICE_FINGERPRINT_FILE);
                if legacy_path.exists() {
                    if let Ok(migrated) = read_validated_device_file(&legacy_path, true) {
                        match crate::telemetry::new_private_file(&target_path) {
                            Ok(mut file) => {
                                file.write_all(migrated.as_bytes())?;
                                file.sync_all()?;
                                tracing::info!(
                                    target: "thukit::storage",
                                    event = "device_fingerprint_migrated_to_persistence_root"
                                );
                                return Ok(migrated);
                            }
                            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                            Err(error) => return Err(error),
                        }
                    }
                }
            }
        }
    }
    resolve_in_dir(persistence_root, true)
}

fn resolve_inner_with_policy(cache: &Path, migrate_legacy_permissions: bool) -> io::Result<String> {
    if !cache.is_absolute() {
        return Err(io::Error::other("absolute_device_path_required"));
    }
    let parent = cache
        .parent()
        .ok_or_else(|| io::Error::other("device_parent_missing"))?;
    resolve_in_dir(parent, migrate_legacy_permissions)
}

fn resolve_in_dir(parent: &Path, migrate_legacy_permissions: bool) -> io::Result<String> {
    crate::telemetry::private_dir(parent)?;
    let path = parent.join(super::DEVICE_FINGERPRINT_FILE);
    match crate::telemetry::new_private_file(&path) {
        Ok(mut file) => {
            let fingerprint = uuid::Uuid::new_v4().simple().to_string();
            file.write_all(fingerprint.as_bytes())?;
            file.sync_all()?;
            Ok(fingerprint)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            read_validated_device_file(&path, migrate_legacy_permissions)
        }
        Err(error) => Err(error),
    }
}

fn read_validated_device_file(
    path: &Path,
    migrate_legacy_permissions: bool,
) -> io::Result<String> {
    let before = fs::symlink_metadata(path)?;
    if !before.is_file() || before.file_type().is_symlink() || before.len() > 128 {
        return Err(io::Error::other("unsafe_device_file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if before.nlink() != 1 {
            return Err(io::Error::other("unsafe_device_permissions"));
        }

        let mode = before.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            // `resolve_fingerprint` in pre-vault THYou releases used
            // `fs::write`, so a normal macOS umask left this exact
            // marker at 0644.  Do not accept arbitrary broad modes:
            // only the one legacy mode is eligible for in-place
            // tightening, and only after the file is validated below.
            if !migrate_legacy_permissions || mode != 0o644 {
                return Err(io::Error::other("unsafe_device_permissions"));
            }
            let legacy = fs::File::open(path)?;
            let opened = legacy.metadata()?;
            if before.dev() != opened.dev() || before.ino() != opened.ino() {
                return Err(io::Error::other("device_file_changed"));
            }
            let mut value = String::new();
            legacy.take(128).read_to_string(&mut value)?;
            if !super::is_device_fingerprint(value.trim()) {
                return Err(io::Error::other("invalid_device_identity"));
            }
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            let migrated = fs::symlink_metadata(path)?;
            if migrated.file_type().is_symlink()
                || !migrated.is_file()
                || migrated.nlink() != 1
                || migrated.permissions().mode() & 0o777 != 0o600
                || migrated.dev() != before.dev()
                || migrated.ino() != before.ino()
            {
                return Err(io::Error::other("device_file_changed"));
            }
            tracing::info!(
                target: "thukit::storage",
                event = "legacy_device_marker_permissions_migrated"
            );
        }
    }
    let file = fs::File::open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata()?;
        if before.dev() != opened.dev() || before.ino() != opened.ino() {
            return Err(io::Error::other("device_file_changed"));
        }
    }
    let mut value = String::new();
    file.take(128).read_to_string(&mut value)?;
    let value = value.trim();
    if value.len() != 32 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(io::Error::other("invalid_device_identity"));
    }
    Ok(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_stable_fingerprint_is_deterministic_domain_separated_and_hex() {
        let seed = "desktop:550e8400-e29b-41d4-a716-446655440000";
        let fp1 = derive_stable_fingerprint(seed);
        let fp2 = derive_stable_fingerprint(&format!("  {seed}\n"));

        assert_eq!(fp1, fp2);
        assert_eq!(fp1.len(), 32);
        assert!(
            fp1.bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "fingerprint must be 32 lowercase hex chars: {fp1}"
        );
        assert_ne!(fp1, seed);
        assert_ne!(fp1, derive_stable_fingerprint("ios:550e8400-e29b-41d4-a716-446655440000"));
        assert_ne!(
            fp1,
            derive_stable_fingerprint("android:550e8400-e29b-41d4-a716-446655440000")
        );

        // Domain separation: must differ from raw un-prefixed SHA-256 of seed.
        let raw_digest = ring::digest::digest(&ring::digest::SHA256, seed.as_bytes());
        let raw_hex = encode_hex_lower(&raw_digest.as_ref()[..16]);
        assert_ne!(fp1, raw_hex);
    }

    #[test]
    fn external_seed_persists_deterministically_across_fresh_roots() {
        let seed = "host-keychain-device-id-550e8400-e29b-41d4-a716-446655440000";
        let expected = derive_stable_fingerprint(seed);

        let base = std::env::temp_dir().join(format!("thukit-fp-stable-{}", uuid::Uuid::new_v4()));
        let root_a = base.join("install_a");
        let root_b = base.join("install_b");
        let cache_a = root_a.join("cache.json");
        let cache_b = root_b.join("cache.json");

        let fp_a = resolve_persistent_in_root_with_seed(&root_a, &cache_a, Some(seed))
            .expect("first fresh install should resolve deterministic fingerprint");
        let fp_b = resolve_persistent_in_root_with_seed(&root_b, &cache_b, Some(seed))
            .expect("second fresh install should resolve deterministic fingerprint");

        assert_eq!(fp_a, expected);
        assert_eq!(fp_b, expected);

        let file_a = root_a.join(super::super::DEVICE_FINGERPRINT_FILE);
        let file_b = root_b.join(super::super::DEVICE_FINGERPRINT_FILE);
        assert_eq!(fs::read_to_string(&file_a).unwrap().trim(), expected);
        assert_eq!(fs::read_to_string(&file_b).unwrap().trim(), expected);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for p in [&file_a, &file_b] {
                let mode = fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "fingerprint marker must have 0600 permissions");
            }
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn sync_replaces_stale_fingerprint_and_is_noop_when_matching() {
        let seed = "host-keystore-seed-sync-test";
        let expected = derive_stable_fingerprint(seed);

        let base = std::env::temp_dir().join(format!("thukit-fp-sync-{}", uuid::Uuid::new_v4()));
        let root = base.join("data");
        crate::telemetry::private_dir(&root).unwrap();
        let marker = root.join(super::super::DEVICE_FINGERPRINT_FILE);
        let stale = "abcdef0123456789abcdef0123456789";
        assert_ne!(stale, expected);
        {
            let mut f = crate::telemetry::new_private_file(&marker).unwrap();
            f.write_all(stale.as_bytes()).unwrap();
            f.sync_all().unwrap();
        }

        let cache = root.join("cache.json");
        let resolved = resolve_persistent_in_root_with_seed(&root, &cache, Some(seed)).unwrap();
        assert_eq!(resolved, expected);
        assert_eq!(fs::read_to_string(&marker).unwrap().trim(), expected);

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let ino_before = fs::symlink_metadata(&marker).unwrap().ino();
            let resolved_again =
                resolve_persistent_in_root_with_seed(&root, &cache, Some(seed)).unwrap();
            let ino_after = fs::symlink_metadata(&marker).unwrap().ino();
            assert_eq!(resolved_again, expected);
            assert_eq!(
                ino_before, ino_after,
                "matching fingerprint file should be a no-op without rewriting"
            );
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn none_or_blank_seed_falls_back_to_data_dir_file_and_migrates_legacy() {
        let base =
            std::env::temp_dir().join(format!("thukit-fp-fallback-{}", uuid::Uuid::new_v4()));
        let root = base.join("data");
        let cache = root.join("cache.json");

        let fp1 = resolve_persistent_in_root_with_seed(&root, &cache, None).unwrap();
        assert_eq!(fp1.len(), 32);
        assert!(fp1.bytes().all(|b| b.is_ascii_hexdigit()));

        let fp2 = resolve_persistent_in_root_with_seed(&root, &cache, Some("   ")).unwrap();
        assert_eq!(fp1, fp2);

        // Legacy cache directory migration when no external seed is provided.
        let legacy_dir = base.join("legacy_cache");
        let migrated_root = base.join("migrated_data");
        crate::telemetry::private_dir(&legacy_dir).unwrap();
        let legacy_fp = "0123456789abcdef0123456789abcdef";
        let legacy_marker = legacy_dir.join(super::super::DEVICE_FINGERPRINT_FILE);
        {
            let mut f = crate::telemetry::new_private_file(&legacy_marker).unwrap();
            f.write_all(legacy_fp.as_bytes()).unwrap();
            f.sync_all().unwrap();
        }
        let legacy_cache_file = legacy_dir.join("cache.json");
        let fp_migrated =
            resolve_persistent_in_root_with_seed(&migrated_root, &legacy_cache_file, None)
                .unwrap();
        assert_eq!(fp_migrated, legacy_fp);
        assert_eq!(
            fs::read_to_string(migrated_root.join(super::super::DEVICE_FINGERPRINT_FILE))
                .unwrap()
                .trim(),
            legacy_fp
        );

        let _ = fs::remove_dir_all(&base);
    }
}
