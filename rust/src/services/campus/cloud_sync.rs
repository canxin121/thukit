//! Tsinghua Cloud Drive directory synchronization for `<AppDataRoot>/sync/`.
//!
//! Provides diff inspection ([`inspect_cloud_sync_diff`]), push/upload
//! ([`push_cloud_sync`]), and pull/download ([`pull_cloud_sync`]) against
//! [`CLOUD_SYNC_REMOTE_DIR`] (`/THUdo/sync`) inside a writable Seafile library.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt::Write as _,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::SystemTime,
};

use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::{
    StatusCode, Url,
    header::{AUTHORIZATION, HeaderValue},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    cloud_read::{CLOUD_BASE_URL, CloudAdapter, CloudAdapterError, CloudAuth, CloudDirEntry, CloudLibrary},
    cloud_write::{CloudWriteAdapter, CloudWriteError},
    telemetry::timing::{BoundedStreamError, stream_bounded_to_writer},
};

/// Remote root directory inside the target Tsinghua Cloud Drive library.
pub const CLOUD_SYNC_REMOTE_DIR: &str = "/THUdo/sync";

/// Maximum size of a single synchronized file (4 MiB).
const MAX_SYNC_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum number of diff preview lines per file.
const MAX_DIFF_LINES: usize = 40;
/// Maximum recursion depth when traversing directories.
const MAX_DIR_DEPTH: usize = 16;
/// Maximum number of files indexed from either local or remote tree.
const MAX_SYNC_FILES: usize = 2048;
/// Maximum character length for a single inline JSON value preview.
const MAX_VALUE_PREVIEW_CHARS: usize = 80;
/// Error message fragment recognized by callers to trigger Cloud SSO bootstrap and retry.
const UNAUTHORIZED_MSG: &str = "清华云盘会话未建立或已过期，请先完成清华云盘登录后重试";

/// Per-file synchronization status between local and remote sync directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloudSyncDiffStatus {
    Same,
    LocalOnly,
    RemoteOnly,
    Modified,
}

impl CloudSyncDiffStatus {
    /// Returns the snake_case wire representation of this diff status.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::LocalOnly => "local_only",
            Self::RemoteOnly => "remote_only",
            Self::Modified => "modified",
        }
    }
}

/// Diff metadata and human-readable preview for one relative path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudSyncFileDiff {
    pub relative_path: String,
    pub status: CloudSyncDiffStatus,
    pub local_size: Option<u64>,
    pub remote_size: Option<u64>,
    pub local_sha256: Option<String>,
    pub remote_sha256: Option<String>,
    pub local_mtime: Option<String>,
    pub remote_mtime: Option<String>,
    pub diff_lines: Vec<String>,
}

/// Full diff inspection report comparing `local_sync_dir` against `CLOUD_SYNC_REMOTE_DIR`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudSyncDiffReport {
    pub repo_id: String,
    pub repo_name: String,
    pub remote_root: String,
    pub files: Vec<CloudSyncFileDiff>,
}

/// Outcome of pushing or pulling a single file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudSyncTransferItem {
    pub relative_path: String,
    pub direction: String,
    pub bytes: u64,
    pub ok: bool,
    pub error: Option<String>,
}

/// Aggregated report for a push or pull batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudSyncTransferReport {
    pub repo_id: String,
    pub repo_name: String,
    pub remote_root: String,
    pub items: Vec<CloudSyncTransferItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LocalSyncFile {
    full_path: PathBuf,
    size: u64,
    mtime: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RemoteSyncFile {
    remote_path: String,
    size: Option<u64>,
    mtime: Option<String>,
}

/// Inspects differences between `local_sync_dir` and [`CLOUD_SYNC_REMOTE_DIR`] on Tsinghua Cloud Drive.
pub async fn inspect_cloud_sync_diff(
    read_adapter: &CloudAdapter,
    local_sync_dir: &Path,
    repo_id_override: Option<&str>,
) -> Result<CloudSyncDiffReport, String> {
    let library = resolve_target_library(read_adapter, repo_id_override).await?;
    let local_files = scan_local_sync_files(local_sync_dir)?;
    let remote_files = list_remote_sync_files(read_adapter, &library.id).await?;

    let mut all_paths = BTreeSet::new();
    for path in local_files.keys() {
        all_paths.insert(path.clone());
    }
    for path in remote_files.keys() {
        all_paths.insert(path.clone());
    }

    let mut files = Vec::with_capacity(all_paths.len());
    for relative_path in all_paths {
        let local_entry = local_files.get(&relative_path);
        let remote_entry = remote_files.get(&relative_path);

        let local_bytes = match local_entry {
            Some(entry) => Some(read_local_file_bounded(&entry.full_path)?),
            None => None,
        };
        let remote_bytes = match remote_entry {
            Some(entry) => {
                Some(download_remote_file_bytes(read_adapter, &library.id, &entry.remote_path).await?)
            }
            None => None,
        };

        let local_sha256 = local_bytes.as_deref().map(sha256_hex);
        let remote_sha256 = remote_bytes.as_deref().map(sha256_hex);
        let local_size = local_bytes
            .as_ref()
            .map(|b| b.len() as u64)
            .or_else(|| local_entry.map(|e| e.size));
        let remote_size = remote_bytes
            .as_ref()
            .map(|b| b.len() as u64)
            .or_else(|| remote_entry.and_then(|e| e.size));
        let local_mtime = local_entry.and_then(|e| e.mtime.clone());
        let remote_mtime = remote_entry.and_then(|e| e.mtime.clone());

        let (status, diff_lines) = match (local_bytes.as_deref(), remote_bytes.as_deref()) {
            (Some(l_bytes), Some(r_bytes)) => {
                if local_sha256 == remote_sha256 {
                    (CloudSyncDiffStatus::Same, Vec::new())
                } else {
                    let lines = compute_bytes_diff_lines(r_bytes, l_bytes);
                    (CloudSyncDiffStatus::Modified, lines)
                }
            }
            (Some(l_bytes), None) => (
                CloudSyncDiffStatus::LocalOnly,
                summarize_single_side_diff(l_bytes, '+'),
            ),
            (None, Some(r_bytes)) => (
                CloudSyncDiffStatus::RemoteOnly,
                summarize_single_side_diff(r_bytes, '-'),
            ),
            (None, None) => continue,
        };

        files.push(CloudSyncFileDiff {
            relative_path,
            status,
            local_size,
            remote_size,
            local_sha256,
            remote_sha256,
            local_mtime,
            remote_mtime,
            diff_lines,
        });
    }

    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    Ok(CloudSyncDiffReport {
        repo_id: library.id,
        repo_name: library.name,
        remote_root: CLOUD_SYNC_REMOTE_DIR.to_owned(),
        files,
    })
}

/// Uploads local files from `local_sync_dir` to [`CLOUD_SYNC_REMOTE_DIR`] on Tsinghua Cloud Drive.
pub async fn push_cloud_sync(
    read_adapter: &CloudAdapter,
    write_adapter: &CloudWriteAdapter,
    local_sync_dir: &Path,
    repo_id_override: Option<&str>,
    relative_paths: &[String],
) -> Result<CloudSyncTransferReport, String> {
    let library = resolve_target_library(read_adapter, repo_id_override).await?;

    let targets: Vec<String> = if relative_paths.is_empty() {
        scan_local_sync_files(local_sync_dir)?
            .into_keys()
            .collect()
    } else {
        let mut seen = HashSet::new();
        let mut validated = Vec::with_capacity(relative_paths.len());
        for raw in relative_paths {
            let clean = validate_relative_sync_path(raw)?;
            if seen.insert(clean.clone()) {
                validated.push(clean);
            }
        }
        validated
    };

    let mut dir_cache: HashMap<String, Vec<CloudDirEntry>> = HashMap::new();
    let mut resolved_dirs: HashMap<String, String> = HashMap::new();
    let mut items = Vec::with_capacity(targets.len());

    for rel_path in targets {
        let local_path = join_relative_path(local_sync_dir, &rel_path);
        let bytes = match read_local_file_bounded(&local_path) {
            Ok(b) => b,
            Err(err) => {
                items.push(CloudSyncTransferItem {
                    relative_path: rel_path,
                    direction: String::from("push"),
                    bytes: 0,
                    ok: false,
                    error: Some(err),
                });
                continue;
            }
        };

        let (remote_parent, filename) = split_remote_parent_and_name(&rel_path);
        let resolved_parent = match ensure_remote_dir_chain(
            read_adapter,
            write_adapter,
            &library.id,
            &remote_parent,
            &mut dir_cache,
            &mut resolved_dirs,
        )
        .await
        {
            Ok(path) => path,
            Err(EnsureDirError::Unauthorized) => return Err(UNAUTHORIZED_MSG.to_owned()),
            Err(EnsureDirError::Other(err)) => {
                items.push(CloudSyncTransferItem {
                    relative_path: rel_path,
                    direction: String::from("push"),
                    bytes: 0,
                    ok: false,
                    error: Some(err),
                });
                continue;
            }
        };

        let upload_link = match write_adapter
            .get_upload_link(&library.id, &resolved_parent)
            .await
        {
            Ok(link) => link,
            Err(CloudWriteError::Unauthorized) => return Err(UNAUTHORIZED_MSG.to_owned()),
            Err(err) => {
                items.push(CloudSyncTransferItem {
                    relative_path: rel_path,
                    direction: String::from("push"),
                    bytes: 0,
                    ok: false,
                    error: Some(format!("获取上传链接失败: {err}")),
                });
                continue;
            }
        };

        match write_adapter
            .upload_file_bytes(&upload_link, &resolved_parent, filename, &bytes, true)
            .await
        {
            Ok(_) => {
                items.push(CloudSyncTransferItem {
                    relative_path: rel_path,
                    direction: String::from("push"),
                    bytes: bytes.len() as u64,
                    ok: true,
                    error: None,
                });
            }
            Err(CloudWriteError::Unauthorized) => return Err(UNAUTHORIZED_MSG.to_owned()),
            Err(err) => {
                items.push(CloudSyncTransferItem {
                    relative_path: rel_path,
                    direction: String::from("push"),
                    bytes: 0,
                    ok: false,
                    error: Some(format!("上传文件失败: {err}")),
                });
            }
        }
    }

    Ok(CloudSyncTransferReport {
        repo_id: library.id,
        repo_name: library.name,
        remote_root: CLOUD_SYNC_REMOTE_DIR.to_owned(),
        items,
    })
}

/// Downloads remote files from [`CLOUD_SYNC_REMOTE_DIR`] into `local_sync_dir` atomically.
pub async fn pull_cloud_sync(
    read_adapter: &CloudAdapter,
    local_sync_dir: &Path,
    repo_id_override: Option<&str>,
    relative_paths: &[String],
) -> Result<CloudSyncTransferReport, String> {
    let library = resolve_target_library(read_adapter, repo_id_override).await?;
    let remote_files = list_remote_sync_files(read_adapter, &library.id).await?;

    let targets: Vec<String> = if relative_paths.is_empty() {
        remote_files.keys().cloned().collect()
    } else {
        let mut seen = HashSet::new();
        let mut validated = Vec::with_capacity(relative_paths.len());
        for raw in relative_paths {
            let clean = validate_relative_sync_path(raw)?;
            if seen.insert(clean.clone()) {
                validated.push(clean);
            }
        }
        validated
    };

    let mut items = Vec::with_capacity(targets.len());
    for rel_path in targets {
        let Some(remote_entry) = remote_files.get(&rel_path) else {
            items.push(CloudSyncTransferItem {
                relative_path: rel_path.clone(),
                direction: String::from("pull"),
                bytes: 0,
                ok: false,
                error: Some(format!("云盘同步目录中不存在文件: {rel_path}")),
            });
            continue;
        };

        let bytes = match download_remote_file_bytes(
            read_adapter,
            &library.id,
            &remote_entry.remote_path,
        )
        .await
        {
            Ok(b) => b,
            Err(err) => {
                if err.contains("清华云盘会话未建立或已过期") {
                    return Err(err);
                }
                items.push(CloudSyncTransferItem {
                    relative_path: rel_path,
                    direction: String::from("pull"),
                    bytes: 0,
                    ok: false,
                    error: Some(err),
                });
                continue;
            }
        };

        let target_path = join_relative_path(local_sync_dir, &rel_path);
        match write_file_atomically(&target_path, &bytes) {
            Ok(()) => {
                items.push(CloudSyncTransferItem {
                    relative_path: rel_path,
                    direction: String::from("pull"),
                    bytes: bytes.len() as u64,
                    ok: true,
                    error: None,
                });
            }
            Err(err) => {
                items.push(CloudSyncTransferItem {
                    relative_path: rel_path,
                    direction: String::from("pull"),
                    bytes: 0,
                    ok: false,
                    error: Some(err),
                });
            }
        }
    }

    Ok(CloudSyncTransferReport {
        repo_id: library.id,
        repo_name: library.name,
        remote_root: CLOUD_SYNC_REMOTE_DIR.to_owned(),
        items,
    })
}

async fn resolve_target_library(
    read_adapter: &CloudAdapter,
    repo_id_override: Option<&str>,
) -> Result<CloudLibrary, String> {
    let libraries = read_adapter
        .list_libraries()
        .await
        .map_err(map_read_error)?;

    if let Some(override_id) = repo_id_override.map(str::trim).filter(|s| !s.is_empty()) {
        return libraries
            .into_iter()
            .find(|lib| lib.id == override_id)
            .ok_or_else(|| format!("未找到指定的清华云盘资料库: {override_id}"));
    }

    if let Some(lib) = libraries
        .iter()
        .find(|lib| !lib.encrypted && lib.permission.contains('w'))
    {
        return Ok(lib.clone());
    }

    libraries
        .into_iter()
        .find(|lib| lib.permission.contains('w'))
        .ok_or_else(|| String::from("未找到可写的清华云盘资料库"))
}

fn map_read_error(err: CloudAdapterError) -> String {
    if err.is_unauthorized() {
        UNAUTHORIZED_MSG.to_owned()
    } else {
        format!("清华云盘请求失败: {err}")
    }
}

fn scan_local_sync_files(local_sync_dir: &Path) -> Result<BTreeMap<String, LocalSyncFile>, String> {
    let mut files = BTreeMap::new();
    if !local_sync_dir.exists() {
        return Ok(files);
    }
    let root_meta = fs::symlink_metadata(local_sync_dir)
        .map_err(|err| format!("读取本地同步目录失败: {err}"))?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(String::from("本地同步路径不是有效目录"));
    }

    let mut stack: Vec<(PathBuf, String, usize)> =
        vec![(local_sync_dir.to_path_buf(), String::new(), 0)];
    while let Some((dir_path, rel_prefix, depth)) = stack.pop() {
        if depth > MAX_DIR_DEPTH {
            continue;
        }
        let entries = fs::read_dir(&dir_path)
            .map_err(|err| format!("遍历本地同步目录 {} 失败: {err}", dir_path.display()))?;
        for entry_res in entries {
            let entry =
                entry_res.map_err(|err| format!("读取本地同步目录项失败: {err}"))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if should_skip_entry_name(&name) {
                continue;
            }
            let full_path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&full_path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }

            let relative_path = if rel_prefix.is_empty() {
                name
            } else {
                format!("{rel_prefix}/{name}")
            };

            if meta.is_dir() {
                stack.push((full_path, relative_path, depth + 1));
            } else if meta.is_file() {
                if is_temp_sync_filename(&relative_path) {
                    continue;
                }
                let size = meta.len();
                if size > MAX_SYNC_FILE_BYTES as u64 {
                    continue;
                }
                if files.len() >= MAX_SYNC_FILES {
                    break;
                }
                let mtime = meta.modified().ok().map(system_time_to_rfc3339);
                files.insert(
                    relative_path,
                    LocalSyncFile {
                        full_path,
                        size,
                        mtime,
                    },
                );
            }
        }
    }

    Ok(files)
}

async fn list_remote_sync_files(
    read_adapter: &CloudAdapter,
    repo_id: &str,
) -> Result<BTreeMap<String, RemoteSyncFile>, String> {
    let Some(resolved_root) =
        resolve_existing_remote_dir_chain(read_adapter, repo_id, CLOUD_SYNC_REMOTE_DIR).await?
    else {
        return Ok(BTreeMap::new());
    };
    let mut files = BTreeMap::new();
    let mut stack: Vec<(String, String, usize)> = vec![(resolved_root.clone(), String::new(), 0)];

    while let Some((remote_dir, rel_prefix, depth)) = stack.pop() {
        if depth > MAX_DIR_DEPTH {
            continue;
        }
        let entries = match read_adapter.list_directory(repo_id, &remote_dir).await {
            Ok(list) => list,
            Err(CloudAdapterError::NotFound { .. }) => {
                if remote_dir == resolved_root {
                    return Ok(BTreeMap::new());
                }
                continue;
            }
            Err(err) => return Err(map_read_error(err)),
        };

        for entry in entries {
            let name = entry.name.trim();
            if should_skip_entry_name(name) || name.contains('/') || name.contains('\\') {
                continue;
            }
            let relative_path = if rel_prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{rel_prefix}/{name}")
            };
            let remote_path = format!("{}/{}", remote_dir.trim_end_matches('/'), name);

            if entry.entry_type == "dir" {
                stack.push((remote_path, relative_path, depth + 1));
            } else if entry.entry_type == "file" {
                if is_temp_sync_filename(&relative_path) {
                    continue;
                }
                if entry.size.is_some_and(|s| s > MAX_SYNC_FILE_BYTES as u64) {
                    continue;
                }
                if files.len() >= MAX_SYNC_FILES {
                    break;
                }
                files.insert(
                    relative_path,
                    RemoteSyncFile {
                        remote_path,
                        size: entry.size,
                        mtime: unix_ts_to_rfc3339(entry.mtime),
                    },
                );
            }
        }
    }

    Ok(files)
}

async fn download_remote_file_bytes(
    read_adapter: &CloudAdapter,
    repo_id: &str,
    remote_path: &str,
) -> Result<Vec<u8>, String> {
    let link = read_adapter
        .file_download_link(repo_id, remote_path, true)
        .await
        .map_err(map_read_error)?;
    let parsed_url = Url::parse(&link)
        .map_err(|err| format!("云盘下载链接无效: {err}"))?;
    verify_cloud_download_url(&parsed_url)?;

    let mut request = read_adapter.transport().client().get(parsed_url);
    match read_adapter.auth() {
        CloudAuth::Token(tok) => {
            let cleaned = tok.trim();
            if !cleaned.is_empty() {
                if let Ok(val) = HeaderValue::from_str(&format!("Token {cleaned}")) {
                    request = request.header(AUTHORIZATION, val);
                }
            }
        }
        CloudAuth::Bearer(tok) => {
            let cleaned = tok.trim();
            if !cleaned.is_empty() {
                if let Ok(val) = HeaderValue::from_str(&format!("Bearer {cleaned}")) {
                    request = request.header(AUTHORIZATION, val);
                }
            }
        }
        CloudAuth::Anonymous | CloudAuth::SessionCookie => {}
    }

    let response = read_adapter
        .transport()
        .send(request)
        .await
        .map_err(|err| format!("下载云盘文件 {remote_path} 失败: {err}"))?;
    let status = response.status();
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(UNAUTHORIZED_MSG.to_owned());
    }
    if !status.is_success() {
        return Err(format!("下载云盘文件 {remote_path} 失败: HTTP {status}"));
    }

    let mut buf = Vec::new();
    stream_bounded_to_writer(response, &mut buf, MAX_SYNC_FILE_BYTES)
        .await
        .map_err(|err| match err {
            BoundedStreamError::TooLarge => {
                format!("云盘文件 {remote_path} 超过 4 MiB 同步大小限制")
            }
            BoundedStreamError::Request(e) => format!("读取云盘文件 {remote_path} 失败: {e}"),
            BoundedStreamError::Io(e) => format!("缓冲云盘文件 {remote_path} 失败: {e}"),
        })?;
    Ok(buf)
}

fn verify_cloud_download_url(url: &Url) -> Result<(), String> {
    let expected = Url::parse(CLOUD_BASE_URL)
        .map_err(|err| format!("云盘基地址无效: {err}"))?;
    if url.scheme() != "https" || url.host_str() != expected.host_str() {
        return Err(format!(
            "拒绝非法的云盘下载主机: {}",
            url.host_str().unwrap_or("<none>")
        ));
    }
    Ok(())
}

#[derive(Debug)]
enum EnsureDirError {
    Unauthorized,
    Other(String),
}

fn find_matching_dir_name(entries: &[CloudDirEntry], target_segment: &str) -> Option<String> {
    let needle = target_segment.trim();
    if needle.is_empty() {
        return None;
    }
    let mut ci_match: Option<String> = None;
    for entry in entries {
        if entry.entry_type != "dir" {
            continue;
        }
        let candidate = entry.name.trim();
        if candidate == needle {
            return Some(candidate.to_owned());
        }
        if ci_match.is_none() && candidate.eq_ignore_ascii_case(needle) {
            ci_match = Some(candidate.to_owned());
        }
    }
    ci_match
}

async fn resolve_existing_remote_dir_chain(
    read_adapter: &CloudAdapter,
    repo_id: &str,
    remote_dir: &str,
) -> Result<Option<String>, String> {
    let trimmed = remote_dir.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok(Some(String::from("/")));
    }
    let mut current = String::new();
    for segment in trimmed.split('/').filter(|s| !s.trim().is_empty()) {
        let parent = if current.is_empty() {
            "/"
        } else {
            current.as_str()
        };
        let entries = match read_adapter.list_directory(repo_id, parent).await {
            Ok(list) => list,
            Err(CloudAdapterError::NotFound { .. }) => return Ok(None),
            Err(err) => return Err(map_read_error(err)),
        };
        let Some(existing_name) = find_matching_dir_name(&entries, segment) else {
            return Ok(None);
        };
        current.push('/');
        current.push_str(&existing_name);
    }
    Ok(Some(current))
}

async fn list_parent_dir_cached<'a>(
    read_adapter: &CloudAdapter,
    repo_id: &str,
    parent_dir: &str,
    dir_cache: &'a mut HashMap<String, Vec<CloudDirEntry>>,
) -> Result<&'a Vec<CloudDirEntry>, EnsureDirError> {
    if !dir_cache.contains_key(parent_dir) {
        let entries = match read_adapter.list_directory(repo_id, parent_dir).await {
            Ok(list) => list,
            Err(CloudAdapterError::NotFound { .. }) => Vec::new(),
            Err(CloudAdapterError::Unauthorized) => return Err(EnsureDirError::Unauthorized),
            Err(err) => return Err(EnsureDirError::Other(map_read_error(err))),
        };
        dir_cache.insert(parent_dir.to_owned(), entries);
    }
    Ok(dir_cache
        .get(parent_dir)
        .expect("parent_dir inserted into cache"))
}

/// Ensures every directory segment in `remote_dir` exists without triggering
/// Seafile's auto-rename (`THUdo (1)`, `THUdo (2)`, `sync (1)`).
///
/// Seafile Pro 11 treats `POST /api2/repos/{repo_id}/dir/?p=/THUdo` with
/// `operation=mkdir` as auto-renaming when the directory already exists, so
/// each segment must be checked via `list_directory` first and reused
/// (exact or case-insensitive trimmed match) before calling `create_dir`.
async fn ensure_remote_dir_chain(
    read_adapter: &CloudAdapter,
    write_adapter: &CloudWriteAdapter,
    repo_id: &str,
    remote_dir: &str,
    dir_cache: &mut HashMap<String, Vec<CloudDirEntry>>,
    resolved_dirs: &mut HashMap<String, String>,
) -> Result<String, EnsureDirError> {
    let trimmed = remote_dir.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok(String::from("/"));
    }

    let mut canonical_key = String::new();
    let mut resolved_path = String::new();

    for raw_segment in trimmed.split('/') {
        let segment = raw_segment.trim();
        if segment.is_empty() {
            continue;
        }
        canonical_key.push('/');
        canonical_key.push_str(&segment.to_ascii_lowercase());

        if let Some(cached_path) = resolved_dirs.get(&canonical_key) {
            resolved_path = cached_path.clone();
            continue;
        }

        let parent_dir = if resolved_path.is_empty() {
            String::from("/")
        } else {
            resolved_path.clone()
        };

        let existing_name = {
            let entries =
                list_parent_dir_cached(read_adapter, repo_id, &parent_dir, dir_cache).await?;
            find_matching_dir_name(entries, segment)
        };

        if let Some(matched) = existing_name {
            resolved_path.push('/');
            resolved_path.push_str(&matched);
            resolved_dirs.insert(canonical_key.clone(), resolved_path.clone());
            continue;
        }

        let candidate = format!("{resolved_path}/{segment}");
        match write_adapter.create_dir(repo_id, &candidate).await {
            Ok(_) => {
                if let Some(entries) = dir_cache.get_mut(&parent_dir) {
                    entries.push(CloudDirEntry {
                        id: String::new(),
                        name: segment.to_owned(),
                        entry_type: String::from("dir"),
                        size: None,
                        mtime: 0,
                        permission: None,
                        modifier_email: None,
                        modifier_name: None,
                        parent_dir: Some(parent_dir.clone()),
                    });
                }
                resolved_path = candidate;
                resolved_dirs.insert(canonical_key.clone(), resolved_path.clone());
            }
            Err(CloudWriteError::Unauthorized) => return Err(EnsureDirError::Unauthorized),
            Err(CloudWriteError::HttpStatus { status, detail })
                if is_dir_already_exists_status(status, detail.as_deref()) =>
            {
                // Concurrent create race: refresh parent listing so we reuse the
                // exact remote casing if another client just created it.
                dir_cache.remove(&parent_dir);
                let matched = list_parent_dir_cached(read_adapter, repo_id, &parent_dir, dir_cache)
                    .await
                    .ok()
                    .and_then(|entries| find_matching_dir_name(entries, segment));
                resolved_path = match matched {
                    Some(name) => format!("{resolved_path}/{name}"),
                    None => candidate,
                };
                resolved_dirs.insert(canonical_key.clone(), resolved_path.clone());
            }
            Err(err) => {
                return Err(EnsureDirError::Other(format!(
                    "创建云盘目录 {candidate} 失败: {err}"
                )));
            }
        }
    }

    Ok(resolved_path)
}

fn is_dir_already_exists_status(status: StatusCode, detail: Option<&str>) -> bool {
    if matches!(status, StatusCode::BAD_REQUEST | StatusCode::CONFLICT) || status.as_u16() == 440 {
        return true;
    }
    detail
        .map(|d| d.to_ascii_lowercase().contains("already exist"))
        .unwrap_or(false)
}

fn validate_relative_sync_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(String::from("同步路径不能为空"));
    }
    if trimmed.bytes().any(|b| b == b'\0' || b.is_ascii_control()) {
        return Err(String::from("同步路径不能包含控制字符"));
    }
    if trimmed.starts_with('/') || trimmed.ends_with('/') {
        return Err(String::from("同步路径必须为相对路径且不能以 '/' 开头或结尾"));
    }
    if trimmed.contains('\\') {
        return Err(String::from("同步路径不能包含反斜杠 '\\'"));
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(String::from("同步路径不能包含盘符前缀"));
    }

    let mut segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() {
            return Err(String::from("同步路径不能包含空路径段"));
        }
        if seg == "." || seg == ".." {
            return Err(String::from("同步路径不能包含 '.' 或 '..'"));
        }
        segments.push(seg);
    }

    Ok(segments.join("/"))
}

fn join_relative_path(base: &Path, relative_path: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for seg in relative_path.split('/') {
        path.push(seg);
    }
    path
}

fn split_remote_parent_and_name(relative_path: &str) -> (String, &str) {
    match relative_path.rsplit_once('/') {
        Some((parent, name)) => (
            format!("{}/{}", CLOUD_SYNC_REMOTE_DIR.trim_end_matches('/'), parent),
            name,
        ),
        None => (CLOUD_SYNC_REMOTE_DIR.to_owned(), relative_path),
    }
}

fn read_local_file_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|err| format!("读取本地文件 {} 失败: {err}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("本地路径 {} 不是常规文件", path.display()));
    }
    if meta.len() > MAX_SYNC_FILE_BYTES as u64 {
        return Err(format!("本地文件 {} 超过 4 MiB 同步大小限制", path.display()));
    }
    let bytes =
        fs::read(path).map_err(|err| format!("读取本地文件内容 {} 失败: {err}", path.display()))?;
    if bytes.len() > MAX_SYNC_FILE_BYTES {
        return Err(format!("本地文件 {} 超过 4 MiB 同步大小限制", path.display()));
    }
    Ok(bytes)
}

fn write_file_atomically(target_path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target_path
        .parent()
        .ok_or_else(|| format!("目标路径 {} 缺少父目录", target_path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|err| format!("创建本地目录 {} 失败: {err}", parent.display()))?;

    let file_name = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sync");
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4().simple()));

    let write_result = (|| -> Result<(), std::io::Error> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("写入临时文件 {} 失败: {err}", tmp_path.display()));
    }

    if let Err(rename_err) = fs::rename(&tmp_path, target_path) {
        #[cfg(windows)]
        {
            if target_path.exists() {
                let _ = fs::remove_file(target_path);
                if fs::rename(&tmp_path, target_path).is_ok() {
                    return Ok(());
                }
            }
        }
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "原子替换本地文件 {} 失败: {rename_err}",
            target_path.display()
        ));
    }

    Ok(())
}

fn should_skip_entry_name(name: &str) -> bool {
    name.is_empty() || name.starts_with('.') || name == "." || name == ".."
}

fn is_temp_sync_filename(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".tmp") || lower.ends_with(".part")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let mut hex = String::with_capacity(digest.as_ref().len() * 2);
    for byte in digest.as_ref() {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn system_time_to_rfc3339(time: SystemTime) -> String {
    DateTime::<Utc>::from(time).to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn unix_ts_to_rfc3339(ts: i64) -> Option<String> {
    if ts <= 0 {
        return None;
    }
    DateTime::from_timestamp(ts, 0).map(|dt| dt.to_rfc3339_opts(SecondsFormat::Secs, true))
}

fn compute_bytes_diff_lines(remote_bytes: &[u8], local_bytes: &[u8]) -> Vec<String> {
    if let (Ok(remote_json), Ok(local_json)) = (
        serde_json::from_slice::<Value>(remote_bytes),
        serde_json::from_slice::<Value>(local_bytes),
    ) {
        let lines = compute_json_diff_lines(&remote_json, &local_json);
        if !lines.is_empty() {
            return lines;
        }
        return vec![format!(
            "~ formatting changed ({} bytes -> {} bytes)",
            remote_bytes.len(),
            local_bytes.len()
        )];
    }

    compute_text_diff_lines(remote_bytes, local_bytes)
}

/// Computes a human-readable structural diff comparing `remote` -> `local`, capped at 40 lines.
pub fn compute_json_diff_lines(remote: &Value, local: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    diff_json_values("", remote, local, &mut lines);
    lines
}

fn diff_json_values(path: &str, remote: &Value, local: &Value, lines: &mut Vec<String>) {
    if remote == local || lines.len() >= MAX_DIFF_LINES {
        return;
    }

    match (remote, local) {
        (Value::Object(r_map), Value::Object(l_map)) => {
            let mut keys = BTreeSet::new();
            for k in r_map.keys() {
                keys.insert(k.as_str());
            }
            for k in l_map.keys() {
                keys.insert(k.as_str());
            }

            for key in keys {
                if lines.len() >= MAX_DIFF_LINES {
                    break;
                }
                let child_path = if path.is_empty() {
                    key.to_owned()
                } else {
                    format!("{path}.{key}")
                };
                match (r_map.get(key), l_map.get(key)) {
                    (None, Some(lv)) => {
                        lines.push(format!("+ {child_path}: {}", preview_json_value(lv)));
                    }
                    (Some(rv), None) => {
                        lines.push(format!("- {child_path}: {}", preview_json_value(rv)));
                    }
                    (Some(rv), Some(lv)) => {
                        diff_json_values(&child_path, rv, lv, lines);
                    }
                    (None, None) => {}
                }
            }
        }
        (Value::Array(r_arr), Value::Array(l_arr)) => {
            let max_len = r_arr.len().max(l_arr.len());
            for i in 0..max_len {
                if lines.len() >= MAX_DIFF_LINES {
                    break;
                }
                let elem_path = if path.is_empty() {
                    format!("[{i}]")
                } else {
                    format!("{path}[{i}]")
                };
                match (r_arr.get(i), l_arr.get(i)) {
                    (None, Some(lv)) => {
                        lines.push(format!("+ {elem_path}: {}", preview_json_value(lv)));
                    }
                    (Some(rv), None) => {
                        lines.push(format!("- {elem_path}: {}", preview_json_value(rv)));
                    }
                    (Some(rv), Some(lv)) if rv != lv => {
                        diff_json_values(&elem_path, rv, lv, lines);
                    }
                    _ => {}
                }
            }
        }
        (rv, lv) => {
            let label = if path.is_empty() { "<root>" } else { path };
            lines.push(format!(
                "~ {label}: {} -> {}",
                preview_json_value(rv),
                preview_json_value(lv)
            ));
        }
    }
}

fn summarize_single_side_diff(bytes: &[u8], prefix: char) -> Vec<String> {
    if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
        let mut lines = Vec::new();
        match val {
            Value::Object(map) => {
                if map.is_empty() {
                    lines.push(format!("{prefix} {{}}"));
                } else {
                    let sorted: BTreeMap<&str, &Value> =
                        map.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    for (key, value) in sorted {
                        if lines.len() >= MAX_DIFF_LINES {
                            break;
                        }
                        lines.push(format!("{prefix} {key}: {}", preview_json_value(value)));
                    }
                }
            }
            Value::Array(arr) => {
                if arr.is_empty() {
                    lines.push(format!("{prefix} []"));
                } else {
                    for (idx, value) in arr.iter().enumerate() {
                        if lines.len() >= MAX_DIFF_LINES {
                            break;
                        }
                        lines.push(format!("{prefix} [{idx}]: {}", preview_json_value(value)));
                    }
                }
            }
            other => {
                lines.push(format!("{prefix} {}", preview_json_value(&other)));
            }
        }
        return lines;
    }

    vec![format!("{prefix} ({} bytes)", bytes.len())]
}

fn compute_text_diff_lines(remote_bytes: &[u8], local_bytes: &[u8]) -> Vec<String> {
    let (Ok(remote_text), Ok(local_text)) = (
        std::str::from_utf8(remote_bytes),
        std::str::from_utf8(local_bytes),
    ) else {
        return vec![format!(
            "~ binary ({} bytes -> {} bytes)",
            remote_bytes.len(),
            local_bytes.len()
        )];
    };

    let r_lines: Vec<&str> = remote_text.lines().collect();
    let l_lines: Vec<&str> = local_text.lines().collect();
    let max_len = r_lines.len().max(l_lines.len());
    let mut diff = Vec::new();

    for i in 0..max_len {
        if diff.len() >= MAX_DIFF_LINES {
            break;
        }
        match (r_lines.get(i), l_lines.get(i)) {
            (Some(r), Some(l)) if r == l => {}
            (Some(r), Some(l)) => {
                diff.push(format!("- {}", truncate_str(r, MAX_VALUE_PREVIEW_CHARS)));
                if diff.len() < MAX_DIFF_LINES {
                    diff.push(format!("+ {}", truncate_str(l, MAX_VALUE_PREVIEW_CHARS)));
                }
            }
            (Some(r), None) => {
                diff.push(format!("- {}", truncate_str(r, MAX_VALUE_PREVIEW_CHARS)));
            }
            (None, Some(l)) => {
                diff.push(format!("+ {}", truncate_str(l, MAX_VALUE_PREVIEW_CHARS)));
            }
            (None, None) => {}
        }
    }

    if diff.is_empty() {
        diff.push(format!(
            "~ content changed ({} bytes -> {} bytes)",
            remote_bytes.len(),
            local_bytes.len()
        ));
    }

    diff
}

fn preview_json_value(value: &Value) -> String {
    let raw = match value {
        Value::Null => String::from("null"),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\"")),
        Value::Array(arr) => {
            let compact = serde_json::to_string(arr).unwrap_or_default();
            if compact.chars().count() <= MAX_VALUE_PREVIEW_CHARS {
                compact
            } else {
                format!("[{} items]", arr.len())
            }
        }
        Value::Object(obj) => {
            let compact = serde_json::to_string(obj).unwrap_or_default();
            if compact.chars().count() <= MAX_VALUE_PREVIEW_CHARS {
                compact
            } else {
                format!("{{{} keys}}", obj.len())
            }
        }
    };
    truncate_str(&raw, MAX_VALUE_PREVIEW_CHARS)
}

fn truncate_str(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "thukit-cloud-sync-{tag}-{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn diff_status_as_str_matches_contract() {
        assert_eq!(CloudSyncDiffStatus::Same.as_str(), "same");
        assert_eq!(CloudSyncDiffStatus::LocalOnly.as_str(), "local_only");
        assert_eq!(CloudSyncDiffStatus::RemoteOnly.as_str(), "remote_only");
        assert_eq!(CloudSyncDiffStatus::Modified.as_str(), "modified");
    }

    #[test]
    fn compute_json_diff_lines_detects_added_removed_modified_and_caps_at_40() {
        let remote = json!({
            "theme": "light",
            "removed_key": 1,
            "nested": {
                "a": "old",
                "keep": true
            },
            "items": ["x", "y"]
        });
        let local = json!({
            "theme": "dark",
            "added_key": 2,
            "nested": {
                "a": "new",
                "keep": true
            },
            "items": ["x", "z", "w"]
        });

        let lines = compute_json_diff_lines(&remote, &local);
        assert!(lines.iter().any(|l| l == "+ added_key: 2"));
        assert!(lines.iter().any(|l| l == "- removed_key: 1"));
        assert!(lines.iter().any(|l| l == "~ theme: \"light\" -> \"dark\""));
        assert!(lines.iter().any(|l| l == "~ nested.a: \"old\" -> \"new\""));
        assert!(lines.iter().any(|l| l == "~ items[1]: \"y\" -> \"z\""));
        assert!(lines.iter().any(|l| l == "+ items[2]: \"w\""));
        assert!(!lines.iter().any(|l| l.contains("keep")));

        // Verify 40-line cap on large object diffs.
        let mut big_remote = serde_json::Map::new();
        let mut big_local = serde_json::Map::new();
        for i in 0..80 {
            big_remote.insert(format!("k{i:02}"), json!(i));
            big_local.insert(format!("k{i:02}"), json!(i + 1));
        }
        let capped = compute_json_diff_lines(&Value::Object(big_remote), &Value::Object(big_local));
        assert_eq!(capped.len(), MAX_DIFF_LINES);
    }

    #[test]
    fn validate_relative_sync_path_accepts_clean_and_rejects_unsafe() {
        assert_eq!(
            validate_relative_sync_path("campus/todos.json").unwrap(),
            "campus/todos.json"
        );
        assert_eq!(
            validate_relative_sync_path("  settings.json  ").unwrap(),
            "settings.json"
        );

        assert!(validate_relative_sync_path("").is_err());
        assert!(validate_relative_sync_path("   ").is_err());
        assert!(validate_relative_sync_path("/etc/passwd").is_err());
        assert!(validate_relative_sync_path("campus/").is_err());
        assert!(validate_relative_sync_path("../escape.json").is_err());
        assert!(validate_relative_sync_path("campus/../escape.json").is_err());
        assert!(validate_relative_sync_path("campus/./file.json").is_err());
        assert!(validate_relative_sync_path("campus//file.json").is_err());
        assert!(validate_relative_sync_path("campus\\file.json").is_err());
        assert!(validate_relative_sync_path("C:file.json").is_err());
        assert!(validate_relative_sync_path("bad\nname.json").is_err());
        assert!(validate_relative_sync_path("bad\0name.json").is_err());
    }

    #[test]
    fn scan_local_sync_files_walks_recursively_and_skips_hidden_temp_and_oversized() {
        let root = temp_test_dir("scan");
        fs::create_dir_all(root.join("campus")).unwrap();
        fs::create_dir_all(root.join(".hidden_dir")).unwrap();

        fs::write(root.join("settings.json"), b"{\"a\":1}").unwrap();
        fs::write(root.join("campus/todos.json"), b"[]").unwrap();
        fs::write(root.join(".secret"), b"ignore").unwrap();
        fs::write(root.join(".hidden_dir/inside.json"), b"{}").unwrap();
        fs::write(root.join("campus/draft.tmp"), b"temp").unwrap();
        fs::write(root.join("campus/download.part"), b"part").unwrap();
        fs::write(root.join("huge.bin"), vec![0u8; MAX_SYNC_FILE_BYTES + 1]).unwrap();

        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(
                root.join("settings.json"),
                root.join("link.json"),
            );
        }

        let scanned = scan_local_sync_files(&root).expect("scan should succeed");
        let keys: Vec<&str> = scanned.keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["campus/todos.json", "settings.json"]);
        assert_eq!(scanned["settings.json"].size, 7);
        assert!(scanned["settings.json"].mtime.is_some());

        let missing = root.join("does_not_exist");
        let empty = scan_local_sync_files(&missing).expect("missing dir should be empty");
        assert!(empty.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn write_file_atomically_creates_parents_and_replaces_existing() {
        let root = temp_test_dir("atomic");
        let target = root.join("nested/sub/todos.json");

        write_file_atomically(&target, b"{\"v\":1}").expect("first atomic write");
        assert_eq!(fs::read(&target).unwrap(), b"{\"v\":1}");

        write_file_atomically(&target, b"{\"v\":2}").expect("overwrite atomic write");
        assert_eq!(fs::read(&target).unwrap(), b"{\"v\":2}");

        // Ensure no leftover .tmp files exist in the target parent directory.
        let leftover_tmps: Vec<_> = fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftover_tmps.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn find_matching_dir_name_reuses_exact_or_case_insensitive_and_ignores_suffixed_duplicates() {
        let dir = |name: &str| CloudDirEntry {
            id: String::new(),
            name: name.to_owned(),
            entry_type: String::from("dir"),
            size: None,
            mtime: 0,
            permission: None,
            modifier_email: None,
            modifier_name: None,
            parent_dir: None,
        };
        let file = |name: &str| CloudDirEntry {
            id: String::new(),
            name: name.to_owned(),
            entry_type: String::from("file"),
            size: Some(12),
            mtime: 0,
            permission: None,
            modifier_email: None,
            modifier_name: None,
            parent_dir: None,
        };

        let entries = vec![
            file("THUdo"),
            dir("THUdo (1)"),
            dir("THUdo (2)"),
            dir(" thudo "),
        ];
        assert_eq!(
            find_matching_dir_name(&entries, "THUdo").as_deref(),
            Some("thudo")
        );

        let entries_with_exact = vec![dir("thudo"), dir("THUdo"), dir("THUdo (1)")];
        assert_eq!(
            find_matching_dir_name(&entries_with_exact, "THUdo").as_deref(),
            Some("THUdo")
        );

        let only_dupes = vec![dir("THUdo (1)"), dir("THUdo (2)"), file("thudo")];
        assert_eq!(find_matching_dir_name(&only_dupes, "THUdo"), None);
    }

    #[tokio::test]
    async fn ensure_remote_dir_chain_reuses_existing_dirs_without_calling_mkdir() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local_addr");
        let mkdir_calls = Arc::new(AtomicUsize::new(0));
        let mkdir_calls_srv = Arc::clone(&mkdir_calls);

        let server = tokio::spawn(async move {
            for _ in 0..8 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let (status, body) = if first_line.starts_with("POST ") {
                    mkdir_calls_srv.fetch_add(1, Ordering::SeqCst);
                    ("201 Created", r#""success""#)
                } else if first_line.contains("p=%2Fthudo%2Fsync") || first_line.contains("p=/thudo/sync") {
                    ("200 OK", r#"[]"#)
                } else if first_line.contains("p=%2Fthudo") || first_line.contains("p=/thudo") {
                    (
                        "200 OK",
                        r#"[{"type":"dir","name":"sync"},{"type":"dir","name":"sync (1)"}]"#,
                    )
                } else {
                    (
                        "200 OK",
                        r#"[{"type":"dir","name":"thudo"},{"type":"dir","name":"THUdo (1)"}]"#,
                    )
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let base_url = format!("http://{addr}");
        let transport = crate::transport::CampusHttpTransport::new("thukit-test")
            .expect("transport");
        let read_adapter = CloudAdapter::with_transport(
            transport.clone(),
            &base_url,
            CloudAuth::Token(String::from("test-token")),
        )
        .expect("read_adapter");
        let write_adapter = CloudWriteAdapter::with_transport(
            transport,
            &base_url,
            CloudAuth::Token(String::from("test-token")),
        )
        .expect("write_adapter");

        let mut dir_cache = HashMap::new();
        let mut resolved_dirs = HashMap::new();

        // Both /thudo and /thudo/sync already exist -> zero mkdir calls!
        let resolved1 = ensure_remote_dir_chain(
            &read_adapter,
            &write_adapter,
            "repo-1",
            "/THUdo/sync",
            &mut dir_cache,
            &mut resolved_dirs,
        )
        .await
        .expect("first ensure");
        assert_eq!(resolved1, "/thudo/sync");
        assert_eq!(mkdir_calls.load(Ordering::SeqCst), 0);

        // Nested subdir only creates the missing leaf, reusing /thudo/sync!
        let resolved2 = ensure_remote_dir_chain(
            &read_adapter,
            &write_adapter,
            "repo-1",
            "/THUdo/sync/notes",
            &mut dir_cache,
            &mut resolved_dirs,
        )
        .await
        .expect("second ensure");
        assert_eq!(resolved2, "/thudo/sync/notes");
        assert_eq!(mkdir_calls.load(Ordering::SeqCst), 1);

        // Calling again for the same nested subdir uses cache -> still 1 mkdir!
        let resolved3 = ensure_remote_dir_chain(
            &read_adapter,
            &write_adapter,
            "repo-1",
            "/THUdo/sync/notes",
            &mut dir_cache,
            &mut resolved_dirs,
        )
        .await
        .expect("third ensure");
        assert_eq!(resolved3, "/thudo/sync/notes");
        assert_eq!(mkdir_calls.load(Ordering::SeqCst), 1);

        server.abort();
    }
}
