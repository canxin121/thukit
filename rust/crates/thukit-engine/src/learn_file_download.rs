//! Bounded, read-only Learn file downloads. The URL and upstream file ID are
//! never returned to Flutter or accepted from it.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use reqwest::{
    StatusCode,
    header::{CONTENT_TYPE, LOCATION},
};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    learn_client::LearnClient,
    protocol::{CourseRole, ServiceId},
    session::BoundCsrfToken,
    telemetry::timing::{BoundedStreamError, stream_bounded_to_writer},
    transport::CampusHttpTransport,
};

const STUDENT_PATH: &str = "/b/wlxt/kj/wlkc_kjxxb/student/downloadFile";
const TEACHER_PATH: &str = "/b/wlxt/kj/wlkc_kjxxb/teacher/downloadFile";
const MAX_BYTES: usize = 512 * 1024 * 1024;

#[derive(Debug, Error)]
pub(crate) enum LearnFileDownloadError {
    #[error("Learn file session expired")]
    Session,
    #[error("Learn file download target was not allowed")]
    Route,
    #[error("Learn file download network failed")]
    Network,
    #[error("Learn file download HTTP status {0}")]
    Http(u16),
    #[error("Learn file exceeded the bounded download limit")]
    TooLarge,
    #[error("Learn file download returned an unverified body")]
    Content,
    #[error("Learn file target already exists")]
    Exists,
    #[error("Learn file destination could not be written")]
    Storage,
}

pub(crate) async fn probe_download(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    raw_file_id: &str,
) -> Result<usize, LearnFileDownloadError> {
    fetch_to_writer(learn, transport, csrf, raw_file_id, &mut io::sink()).await
}

pub(crate) async fn save_download(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    raw_file_id: &str,
    output_path: &str,
) -> Result<usize, LearnFileDownloadError> {
    let destination = checked_destination(output_path)?;
    if destination.symlink_metadata().is_ok() {
        return Err(LearnFileDownloadError::Exists);
    }
    let temporary = destination
        .parent()
        .ok_or(LearnFileDownloadError::Storage)?
        .join(format!(".thyou-download-{}.part", Uuid::new_v4()));
    let guard = TemporaryFile {
        path: temporary.clone(),
    };
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temporary)
        .map_err(|_| LearnFileDownloadError::Storage)?;
    let bytes = fetch_to_writer(learn, transport, csrf, raw_file_id, &mut file).await?;
    file.sync_all()
        .map_err(|_| LearnFileDownloadError::Storage)?;
    drop(file);
    fs::hard_link(&temporary, &destination).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            LearnFileDownloadError::Exists
        } else {
            LearnFileDownloadError::Storage
        }
    })?;
    drop(guard);
    Ok(bytes)
}

async fn fetch_to_writer<W: Write>(
    learn: &LearnClient,
    transport: &CampusHttpTransport,
    csrf: &BoundCsrfToken,
    raw_file_id: &str,
    writer: &mut W,
) -> Result<usize, LearnFileDownloadError> {
    if csrf.service() != ServiceId::Learn
        || raw_file_id.is_empty()
        || raw_file_id.len() > 256
        || raw_file_id.chars().any(char::is_control)
    {
        return Err(LearnFileDownloadError::Route);
    }
    let path = match learn.config().role() {
        CourseRole::Student => STUDENT_PATH,
        CourseRole::Teacher => TEACHER_PATH,
    };
    let mut url = learn
        .resolve_endpoint(path)
        .map_err(|_| LearnFileDownloadError::Route)?;
    url.query_pairs_mut()
        .append_pair("sfgk", "0")
        .append_pair("wjid", raw_file_id)
        .append_pair("_csrf", csrf.as_csrf_token().as_str());
    let request = transport
        .client()
        .get(url.clone())
        .build()
        .map_err(|_| LearnFileDownloadError::Route)?;
    let response = transport
        .execute_once(transport.client(), request)
        .await
        .map_err(|_| LearnFileDownloadError::Network)?;
    let status = response.status();
    if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err(LearnFileDownloadError::Session);
    }
    if response.url() != &url
        || response.headers().contains_key(LOCATION)
        || status.is_redirection()
    {
        return Err(LearnFileDownloadError::Route);
    }
    if status != StatusCode::OK {
        return Err(LearnFileDownloadError::Http(status.as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_BYTES as u64)
    {
        return Err(LearnFileDownloadError::TooLarge);
    }
    if response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            let mime = value.to_ascii_lowercase();
            mime.starts_with("text/html") || mime.starts_with("application/json")
        })
    {
        return Err(LearnFileDownloadError::Session);
    }
    let receipt = stream_bounded_to_writer(response, writer, MAX_BYTES)
        .await
        .map_err(|error| match error {
            BoundedStreamError::Request(_) => LearnFileDownloadError::Network,
            BoundedStreamError::TooLarge => LearnFileDownloadError::TooLarge,
            BoundedStreamError::Io(_) => LearnFileDownloadError::Storage,
        })?;
    let prefix = receipt
        .prefix
        .strip_prefix(&[0xef, 0xbb, 0xbf])
        .unwrap_or(&receipt.prefix);
    let prefix = prefix
        .iter()
        .copied()
        .skip_while(u8::is_ascii_whitespace)
        .collect::<Vec<_>>();
    if receipt.bytes_written == 0
        || prefix.starts_with(b"<")
        || prefix.starts_with(b"{")
        || prefix.starts_with(b"[")
    {
        return Err(LearnFileDownloadError::Content);
    }
    Ok(receipt.bytes_written)
}

pub(crate) fn checked_destination(output_path: &str) -> Result<PathBuf, LearnFileDownloadError> {
    if output_path.is_empty() || output_path.chars().any(char::is_control) {
        return Err(LearnFileDownloadError::Route);
    }
    let path = Path::new(output_path);
    if !path.is_absolute() {
        return Err(LearnFileDownloadError::Route);
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(LearnFileDownloadError::Route)?;
    if name.is_empty() || name == "." || name == ".." || name.len() > 255 {
        return Err(LearnFileDownloadError::Route);
    }
    let parent = path.parent().ok_or(LearnFileDownloadError::Route)?;
    let canonical = parent
        .canonicalize()
        .map_err(|_| LearnFileDownloadError::Storage)?;
    if !canonical.is_dir() {
        return Err(LearnFileDownloadError::Storage);
    }
    Ok(canonical.join(name))
}

struct TemporaryFile {
    path: PathBuf,
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
