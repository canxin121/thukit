//! Client-owned local connection-profile storage.
//!
//! Persistence is explicit and independent from Auth/session persistence.
//! Rust writes readable JSON files under the host-selected app data directory.
//! Unix directories and files use owner-only permissions; the data is not
//! encrypted and no operating-system credential service is used.

use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use fs2::FileExt;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    error::{Error, ErrorCode, Service},
    network::{
        NetworkAccessMethod, NetworkProfileId, NetworkProfileStoragePolicy, StoredNetworkProfile,
    },
};

const SCHEMA: u32 = 1;
const MAX_PROFILES: usize = 256;
const MAX_STORE_BYTES: usize = 2 * 1024 * 1024;
const DATA_FILE: &str = "profiles-v1.json";
const LOCK_FILE: &str = "profiles.lock";
const PRIVATE_DIR: &str = "thukit-network-profiles";

pub(crate) struct NetworkProfileStore {
    pub(crate) profiles: HashMap<NetworkProfileId, StoredNetworkProfile>,
    generation: u64,
    backend: Option<JsonDirectoryStore>,
}

impl NetworkProfileStore {
    pub(crate) fn open(policy: NetworkProfileStoragePolicy) -> Result<Self, Error> {
        match policy {
            NetworkProfileStoragePolicy::MemoryOnly => Ok(Self {
                profiles: HashMap::new(),
                generation: 0,
                backend: None,
            }),
            NetworkProfileStoragePolicy::JsonDirectory { root, namespace } => {
                let backend = JsonDirectoryStore::open(root, namespace)?;
                let (generation, profiles) = backend.load()?;
                Ok(Self {
                    profiles,
                    generation,
                    backend: Some(backend),
                })
            }
        }
    }

    pub(crate) fn commit(
        &mut self,
        profiles: HashMap<NetworkProfileId, StoredNetworkProfile>,
    ) -> Result<(), Error> {
        if profiles.len() > MAX_PROFILES {
            return Err(storage_error());
        }
        let generation = self.generation.checked_add(1).ok_or_else(storage_error)?;
        if let Some(backend) = &self.backend {
            backend.persist(generation, &profiles)?;
        }
        self.profiles = profiles;
        self.generation = generation;
        Ok(())
    }
}

struct JsonDirectoryStore {
    directory: PathBuf,
    namespace: String,
    _lock: File,
}

impl JsonDirectoryStore {
    fn open(root: PathBuf, namespace: String) -> Result<Self, Error> {
        if !root.is_absolute() || !valid_namespace(&namespace) {
            return Err(Error::new(Service::Network, ErrorCode::InvalidInput));
        }
        ensure_private_directory(&root)?;
        let app_root = root.join(PRIVATE_DIR);
        ensure_private_directory(&app_root)?;
        let namespace_hash = BASE64.encode(digest(&SHA256, namespace.as_bytes()).as_ref());
        let directory = app_root.join(namespace_hash);
        ensure_private_directory(&directory)?;

        let lock_path = directory.join(LOCK_FILE);
        reject_symlink(&lock_path)?;
        let mut lock_options = OpenOptions::new();
        lock_options.create(true).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            lock_options.mode(0o600);
        }
        let lock = lock_options.open(&lock_path).map_err(|_| storage_error())?;
        set_private_file_permissions(&lock_path)?;
        lock.try_lock_exclusive().map_err(|_| storage_error())?;

        Ok(Self {
            directory,
            namespace,
            _lock: lock,
        })
    }

    fn load(&self) -> Result<(u64, HashMap<NetworkProfileId, StoredNetworkProfile>), Error> {
        let path = self.directory.join(DATA_FILE);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((0, HashMap::new()));
            }
            Err(_) => return Err(storage_error()),
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(storage_error());
            }
            Ok(_) => {}
        }
        verify_private_file(&path)?;
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|file| {
                file.take((MAX_STORE_BYTES + 1) as u64)
                    .read_to_end(&mut bytes)
            })
            .map_err(|_| storage_error())?;
        if bytes.is_empty() || bytes.len() > MAX_STORE_BYTES {
            return Err(storage_error());
        }
        let payload: StorePayload = serde_json::from_slice(&bytes).map_err(|_| storage_error())?;
        if payload.schema != SCHEMA
            || payload.namespace != self.namespace
            || payload.profiles.len() > MAX_PROFILES
        {
            return Err(storage_error());
        }
        let mut profiles = HashMap::with_capacity(payload.profiles.len());
        for record in payload.profiles {
            let id = NetworkProfileId::parse(&record.id).map_err(|_| storage_error())?;
            let label = record.label.trim();
            let username = record.username.trim();
            if !valid_profile_text(label, 80)
                || !valid_profile_text(username, 128)
                || record.revision == 0
            {
                return Err(storage_error());
            }
            let method =
                NetworkAccessMethod::from_storage_name(&record.method).ok_or_else(storage_error)?;
            let password = record.password.map(|secret| secret.0);
            if profiles
                .insert(
                    id,
                    StoredNetworkProfile {
                        id,
                        label: label.to_owned(),
                        username: username.to_owned(),
                        method,
                        password,
                        revision: record.revision,
                    },
                )
                .is_some()
            {
                return Err(storage_error());
            }
        }
        Ok((payload.generation, profiles))
    }

    fn persist(
        &self,
        generation: u64,
        profiles: &HashMap<NetworkProfileId, StoredNetworkProfile>,
    ) -> Result<(), Error> {
        if profiles.len() > MAX_PROFILES {
            return Err(storage_error());
        }
        let mut records = profiles.values().collect::<Vec<_>>();
        records.sort_by_key(|profile| profile.id.as_str());
        let payload = PersistedStorePayload {
            schema: SCHEMA,
            namespace: &self.namespace,
            generation,
            profiles: records
                .into_iter()
                .map(|profile| PersistedProfile {
                    id: profile.id.as_str(),
                    label: &profile.label,
                    username: &profile.username,
                    method: profile.method.storage_name(),
                    password: profile.password.as_ref().map(|value| value.as_str()),
                    revision: profile.revision,
                })
                .collect(),
        };
        let mut bytes =
            Zeroizing::new(serde_json::to_vec_pretty(&payload).map_err(|_| storage_error())?);
        if bytes.is_empty() || bytes.len() > MAX_STORE_BYTES {
            return Err(storage_error());
        }
        atomic_write(&self.directory, &self.directory.join(DATA_FILE), &bytes)?;
        bytes.zeroize();
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StorePayload {
    schema: u32,
    namespace: String,
    generation: u64,
    profiles: Vec<StoredProfileRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredProfileRecord {
    id: String,
    label: String,
    username: String,
    method: String,
    password: Option<StoredSecret>,
    revision: u64,
}

struct StoredSecret(Zeroizing<String>);

impl<'de> Deserialize<'de> for StoredSecret {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        if value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) {
            return Err(serde::de::Error::custom("invalid secret field"));
        }
        Ok(Self(Zeroizing::new(value)))
    }
}

#[derive(Serialize)]
struct PersistedStorePayload<'a> {
    schema: u32,
    namespace: &'a str,
    generation: u64,
    profiles: Vec<PersistedProfile<'a>>,
}

#[derive(Serialize)]
struct PersistedProfile<'a> {
    id: String,
    label: &'a str,
    username: &'a str,
    method: &'static str,
    password: Option<&'a str>,
    revision: u64,
}

fn valid_namespace(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
}

fn valid_profile_text(value: &str, max_bytes: usize) -> bool {
    !value.is_empty() && value.len() <= max_bytes && value.chars().all(|ch| !ch.is_control())
}

fn storage_error() -> Error {
    Error::new(Service::Network, ErrorCode::StorageUnavailable)
}

fn ensure_private_directory(path: &Path) -> Result<(), Error> {
    fs::create_dir_all(path).map_err(|_| storage_error())?;
    let metadata = fs::symlink_metadata(path).map_err(|_| storage_error())?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(storage_error());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| storage_error())?;
    }
    Ok(())
}

fn set_private_file_permissions(path: &Path) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|_| storage_error())?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn verify_private_file(path: &Path) -> Result<(), Error> {
    let metadata = fs::symlink_metadata(path).map_err(|_| storage_error())?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(storage_error());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o777 != 0o600 {
            return Err(storage_error());
        }
    }
    Ok(())
}

fn reject_symlink(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(storage_error())
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(storage_error()),
    }
}

fn atomic_write(directory: &Path, target: &Path, bytes: &[u8]) -> Result<(), Error> {
    reject_symlink(target)?;
    let temporary = directory.join(format!("profiles-{}.tmp", uuid::Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut file = options.open(&temporary).map_err(|_| storage_error())?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| storage_error())?;
        set_private_file_permissions(&temporary)?;

        #[cfg(windows)]
        {
            let backup = target.with_extension("json.bak");
            reject_symlink(&backup)?;
            if backup.exists() {
                if target.exists() {
                    fs::remove_file(&backup).map_err(|_| storage_error())?;
                } else {
                    fs::rename(&backup, target).map_err(|_| storage_error())?;
                }
            }
            if target.exists() {
                fs::rename(target, &backup).map_err(|_| storage_error())?;
            }
            if fs::rename(&temporary, target).is_err() {
                if backup.exists() {
                    let _ = fs::rename(&backup, target);
                }
                return Err(storage_error());
            }
            if backup.exists() {
                fs::remove_file(&backup).map_err(|_| storage_error())?;
            }
        }
        #[cfg(not(windows))]
        fs::rename(&temporary, target).map_err(|_| storage_error())?;

        set_private_file_permissions(target)?;
        if let Ok(directory) = File::open(directory) {
            let _ = directory.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::NetworkAccessMethod;
    use zeroize::Zeroizing;

    fn sample_profile(id: NetworkProfileId, label: &str, revision: u64) -> StoredNetworkProfile {
        StoredNetworkProfile {
            id,
            label: label.to_owned(),
            username: "sample-user".to_owned(),
            method: NetworkAccessMethod::Portal,
            password: Some(Zeroizing::new("sample-secret".to_owned())),
            revision,
        }
    }

    #[test]
    fn memory_only_store_crud_and_generation_increment() {
        let mut store = NetworkProfileStore::open(NetworkProfileStoragePolicy::MemoryOnly)
            .expect("open memory store");
        assert!(store.profiles.is_empty());
        assert_eq!(store.generation, 0);

        let mut next = HashMap::new();
        let id = NetworkProfileId::new();
        next.insert(id.clone(), sample_profile(id.clone(), "Dorm Auth4", 1));
        store.commit(next).expect("create profile");
        assert_eq!(store.generation, 1);
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(store.profiles[&id].label, "Dorm Auth4");

        let mut updated = store.profiles.clone();
        updated.insert(id.clone(), sample_profile(id.clone(), "Dorm Auth4 Updated", 2));
        store.commit(updated).expect("update profile");
        assert_eq!(store.generation, 2);
        assert_eq!(store.profiles[&id].label, "Dorm Auth4 Updated");

        store.commit(HashMap::new()).expect("delete profile");
        assert_eq!(store.generation, 3);
        assert!(store.profiles.is_empty());
    }

    #[test]
    fn json_directory_store_persists_and_reloads_crud() {
        let root = std::env::temp_dir().join(format!("thukit_net_prof_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("mkdir");
        {
            let mut store = NetworkProfileStore::open(NetworkProfileStoragePolicy::JsonDirectory {
                root: root.clone(),
                namespace: "unit-test-ns".to_owned(),
            })
            .expect("open json store");
            let mut map = HashMap::new();
            let id = NetworkProfileId::new();
            map.insert(id.clone(), sample_profile(id.clone(), "Campus WiFi", 1));
            store.commit(map).expect("persist profile");
            assert_eq!(store.generation, 1);
        }
        {
            let mut reopened =
                NetworkProfileStore::open(NetworkProfileStoragePolicy::JsonDirectory {
                    root: root.clone(),
                    namespace: "unit-test-ns".to_owned(),
                })
                .expect("reopen json store");
            assert_eq!(reopened.generation, 1);
            assert_eq!(reopened.profiles.len(), 1);
            reopened.commit(HashMap::new()).expect("delete persisted profile");
            assert!(reopened.profiles.is_empty());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
