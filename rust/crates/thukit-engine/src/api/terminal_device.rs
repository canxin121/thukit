//! Terminal-only, non-secret device identity. Never stores a login session.
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

#[cfg(test)]
thread_local! {
    static TEST_DISABLE_PLATFORM_SEED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) struct DisablePlatformSeedGuard(bool);

#[cfg(test)]
impl DisablePlatformSeedGuard {
    pub(super) fn new() -> Self {
        let prev = TEST_DISABLE_PLATFORM_SEED.with(|flag| flag.replace(true));
        Self(prev)
    }
}

#[cfg(test)]
impl Drop for DisablePlatformSeedGuard {
    fn drop(&mut self) {
        TEST_DISABLE_PLATFORM_SEED.with(|flag| flag.set(self.0));
    }
}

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
/// platform seed using domain-separated SHA-256 (`"thudo-device-v1:" + seed.trim()`),
/// truncated to 128 bits (first 16 bytes). Never leaks raw hardware or OS IDs.
pub(super) fn derive_stable_fingerprint(seed: &str) -> String {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    ctx.update(b"thudo-device-v1:");
    ctx.update(seed.trim().as_bytes());
    let digest = ctx.finish();
    encode_hex_lower(&digest.as_ref()[..16])
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn platform_stable_seed() -> Option<String> {
    let uid = machine_uid::get().ok()?;
    let trimmed = uid.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(format!("desktop:{trimmed}"))
    }
}

#[cfg(target_os = "ios")]
fn platform_stable_seed() -> Option<String> {
    use security_framework::access_control::{ProtectionMode, SecAccessControl};
    use security_framework::passwords::{
        PasswordOptions, generic_password, set_generic_password_options,
    };

    const IOS_KEYCHAIN_SERVICE: &str = "io.github.canxin121.thukit.device-identity";
    const IOS_KEYCHAIN_ACCOUNT: &str = "device-fingerprint-v1";

    let mut read_opts =
        PasswordOptions::new_generic_password(IOS_KEYCHAIN_SERVICE, IOS_KEYCHAIN_ACCOUNT);
    read_opts.set_access_synchronized(Some(false));
    if let Ok(bytes) = generic_password(read_opts) {
        if let Ok(existing) = String::from_utf8(bytes) {
            let trimmed = existing.trim();
            if super::is_device_fingerprint(trimmed) {
                return Some(format!("ios:{trimmed}"));
            }
        }
    }

    let generated = uuid::Uuid::new_v4().simple().to_string();
    let mut write_opts =
        PasswordOptions::new_generic_password(IOS_KEYCHAIN_SERVICE, IOS_KEYCHAIN_ACCOUNT);
    write_opts.set_access_synchronized(Some(false));
    if let Ok(acl) = SecAccessControl::create_with_protection(
        Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
        0,
    ) {
        write_opts.set_access_control(acl);
    }
    if set_generic_password_options(generated.as_bytes(), write_opts).is_ok() {
        Some(format!("ios:{generated}"))
    } else {
        None
    }
}

#[cfg(target_os = "android")]
fn platform_stable_seed() -> Option<String> {
    use std::ffi::c_void;

    #[repr(C)]
    struct AMediaDrmByteArray {
        ptr: *const u8,
        length: usize,
    }

    type CreateByUuidFn = unsafe extern "C" fn(uuid: *const u8) -> *mut c_void;
    type GetPropertyByteArrayFn = unsafe extern "C" fn(
        drm: *mut c_void,
        property_name: *const libc::c_char,
        property_value: *mut AMediaDrmByteArray,
    ) -> i32;
    type ReleaseFn = unsafe extern "C" fn(drm: *mut c_void);

    // Widevine DRM scheme UUID (edef8ba9-79d6-4ace-a3c8-27dcd51d21ed)
    const WIDEVINE_UUID: [u8; 16] = [
        0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21,
        0xed,
    ];
    const MAX_DEVICE_UNIQUE_ID_BYTES: usize = 4096;

    unsafe {
        let handle = libc::dlopen(c"libmediandk.so".as_ptr(), libc::RTLD_LAZY);
        if handle.is_null() {
            return None;
        }

        let result = (|| -> Option<String> {
            let create_sym = libc::dlsym(handle, c"AMediaDrm_createByUUID".as_ptr());
            let get_prop_sym = libc::dlsym(handle, c"AMediaDrm_getPropertyByteArray".as_ptr());
            let release_sym = libc::dlsym(handle, c"AMediaDrm_release".as_ptr());
            if create_sym.is_null() || get_prop_sym.is_null() || release_sym.is_null() {
                return None;
            }

            let create_by_uuid: CreateByUuidFn = std::mem::transmute(create_sym);
            let get_property_byte_array: GetPropertyByteArrayFn = std::mem::transmute(get_prop_sym);
            let release: ReleaseFn = std::mem::transmute(release_sym);

            let drm = create_by_uuid(WIDEVINE_UUID.as_ptr());
            if drm.is_null() {
                return None;
            }

            let mut prop = AMediaDrmByteArray {
                ptr: std::ptr::null(),
                length: 0,
            };
            let status = get_property_byte_array(drm, c"deviceUniqueId".as_ptr(), &mut prop);
            let seed = if status == 0
                && !prop.ptr.is_null()
                && prop.length > 0
                && prop.length <= MAX_DEVICE_UNIQUE_ID_BYTES
            {
                let bytes = std::slice::from_raw_parts(prop.ptr, prop.length);
                Some(format!("android:{}", encode_hex_lower(bytes)))
            } else {
                None
            };

            release(drm);
            seed
        })();

        libc::dlclose(handle);
        result
    }
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "ios",
    target_os = "android",
)))]
fn platform_stable_seed() -> Option<String> {
    None
}

fn platform_stable_seed_effective() -> Option<String> {
    #[cfg(test)]
    if TEST_DISABLE_PLATFORM_SEED.with(|flag| flag.get()) {
        return None;
    }
    platform_stable_seed()
}

/// Fail before login if the device identity cannot be retained. Silently
/// generating another fingerprint would cause repeated MFA/device entries.
pub(super) fn resolve(cache: &Path) -> Result<String, String> {
    resolve_with_platform(cache).map_err(|_| "terminal_device_metadata_unavailable".to_owned())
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

/// Resolves the device marker under `persistence_root` (`data_root`).
///
/// Prefers the deterministic cross-reinstall platform identity (Desktop machine
/// UID, iOS Keychain, Android Widevine `deviceUniqueId`) and syncs it to
/// `persistence_root/.thudo-device-fingerprint` (`0600`). When no platform
/// provider is available, falls back to migrating or creating the local marker
/// file under `persistence_root`.
pub(super) fn resolve_persistent_in_root(
    persistence_root: &Path,
    legacy_cache_path: &Path,
) -> Result<String, String> {
    resolve_persistent_in_root_inner(persistence_root, legacy_cache_path)
        .map_err(|_| "terminal_device_metadata_unavailable".to_owned())
}

fn resolve_with_platform(cache: &Path) -> io::Result<String> {
    if !cache.is_absolute() {
        return Err(io::Error::other("absolute_device_path_required"));
    }
    let parent = cache
        .parent()
        .ok_or_else(|| io::Error::other("device_parent_missing"))?;
    if let Some(seed) = platform_stable_seed_effective() {
        let fingerprint = derive_stable_fingerprint(&seed);
        sync_device_fingerprint_in_dir(parent, &fingerprint)?;
        return Ok(fingerprint);
    }
    resolve_inner(cache)
}

fn resolve_persistent_in_root_inner(
    persistence_root: &Path,
    legacy_cache_path: &Path,
) -> io::Result<String> {
    if let Some(seed) = platform_stable_seed_effective() {
        let fingerprint = derive_stable_fingerprint(&seed);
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
    fn platform_stable_fingerprint_persists_across_fresh_roots() {
        let Some(seed) = platform_stable_seed() else {
            // Skip on environments without a platform machine ID (e.g. minimal containers).
            return;
        };
        let expected = derive_stable_fingerprint(&seed);

        let base = std::env::temp_dir().join(format!("thukit-fp-stable-{}", uuid::Uuid::new_v4()));
        let root_a = base.join("install_a");
        let root_b = base.join("install_b");
        let cli_dir = base.join("cli");
        let cache_a = root_a.join("cache.json");
        let cache_b = root_b.join("cache.json");
        let cli_cache = cli_dir.join("cache.json");

        let fp_a = resolve_persistent_in_root(&root_a, &cache_a)
            .expect("first fresh install should resolve deterministic fingerprint");
        let fp_b = resolve_persistent_in_root(&root_b, &cache_b)
            .expect("second fresh install should resolve deterministic fingerprint");
        let fp_cli = resolve(&cli_cache).expect("CLI resolve should match deterministic fingerprint");

        assert_eq!(fp_a, expected);
        assert_eq!(fp_b, expected);
        assert_eq!(fp_cli, expected);

        let file_a = root_a.join(super::super::DEVICE_FINGERPRINT_FILE);
        let file_b = root_b.join(super::super::DEVICE_FINGERPRINT_FILE);
        let file_cli = cli_dir.join(super::super::DEVICE_FINGERPRINT_FILE);
        assert_eq!(fs::read_to_string(&file_a).unwrap().trim(), expected);
        assert_eq!(fs::read_to_string(&file_b).unwrap().trim(), expected);
        assert_eq!(fs::read_to_string(&file_cli).unwrap().trim(), expected);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for p in [&file_a, &file_b, &file_cli] {
                let mode = fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "fingerprint marker must have 0600 permissions");
            }
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn sync_replaces_stale_fingerprint_and_is_noop_when_matching() {
        let Some(seed) = platform_stable_seed() else {
            return;
        };
        let expected = derive_stable_fingerprint(&seed);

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
        let resolved = resolve_persistent_in_root(&root, &cache).unwrap();
        assert_eq!(resolved, expected);
        assert_eq!(fs::read_to_string(&marker).unwrap().trim(), expected);

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let ino_before = fs::symlink_metadata(&marker).unwrap().ino();
            let resolved_again = resolve_persistent_in_root(&root, &cache).unwrap();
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
    fn fallback_generates_and_persists_random_uuid_when_platform_seed_unavailable() {
        let _guard = DisablePlatformSeedGuard::new();
        let base =
            std::env::temp_dir().join(format!("thukit-fp-fallback-{}", uuid::Uuid::new_v4()));
        let root = base.join("data");
        let cache = root.join("cache.json");

        let fp1 = resolve_persistent_in_root(&root, &cache).unwrap();
        assert_eq!(fp1.len(), 32);
        assert!(fp1.bytes().all(|b| b.is_ascii_hexdigit()));

        let fp2 = resolve_persistent_in_root(&root, &cache).unwrap();
        assert_eq!(fp1, fp2);

        let _ = fs::remove_dir_all(&base);
    }
}
