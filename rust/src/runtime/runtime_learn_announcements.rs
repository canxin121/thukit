//! Short-lived, account- and cookie-jar-bound opaque selector state and runtime
//! execution helpers for Learn (网络学堂) announcements.
//!
//! Mirrors [`super::learn_homework_runtime`]: raw attachment download URLs,
//! upstream `wjid`s, inline image URLs, cookies, and `_csrf` tokens stay inside
//! this Rust runtime and never cross the FRB boundary. Flutter receives only
//! random UUID selectors that remain valid until TTL expiry (300 s) or explicit
//! `clear()` on logout / account switch / Learn session expiry.
//!
//! # Wiring into `api/runtime.rs`
//!
//! 1. Declare the submodule alongside `learn_homework_runtime`:
//!    ```ignore
//!    #[path = "runtime_learn_announcements.rs"]
//!    mod learn_announcements_runtime;
//!    ```
//! 2. Add the state field on `CampusRuntime`:
//!    ```ignore
//!    learn_announcements: learn_announcements_runtime::AnnouncementRuntimeState,
//!    ```
//!    Initialize with `learn_announcements_runtime::AnnouncementRuntimeState::default()`,
//!    and call `self.learn_announcements.clear()` whenever `self.learn_homework.clear()`
//!    or `self.invalidate_learn_session()` / logout / account switch runs.
//! 3. Expose FRB methods on `CampusRuntime` delegating to:
//!    - `learn_announcements_runtime::execute_detail(self, &course_id, &announcement_id, fallback_body_html, fallback_attachment_name)`
//!      -> register each `detail.parsed_body.images` via
//!      `self.learn_announcements.register_image(&user, self.identity.transport(), img)`
//!      and optional `detail.attachment` via
//!      `self.learn_announcements.register_attachment(&user, self.identity.transport(), course_id, announcement_id, attachment)`.
//!    - `learn_announcements_runtime::prove_session_for_selector(self)` +
//!      `self.learn_announcements.take_or_get_image(&user, self.identity.transport(), &selector)` +
//!      `learn_announcements_runtime::execute_image(self, source)`
//!    - `learn_announcements_runtime::prove_session_for_selector(self)` +
//!      `self.learn_announcements.get_attachment(&user, self.identity.transport(), &selector)` +
//!      `learn_announcements_runtime::execute_attachment_download(self, &attachment, &output_path)`
//!    - `learn_announcements_runtime::execute_set_favorite(self, &announcement_id, favorited)`

use std::time::Instant;

use super::*;
use crate::{
    learn_announcements::{
        AnnouncementImageSource, LearnAnnouncementAttachment, LearnAnnouncementDetail,
        LearnAnnouncementError, LearnAnnouncementImage, download_announcement_attachment,
        fetch_announcement_detail, fetch_announcement_image,
    },
    learn_file_download::{LearnFileDownloadError, checked_destination},
    learn_write::{LearnWriteAdapter, LearnWriteError},
    transport::CampusHttpTransport,
};

const SELECTOR_TTL: Duration = Duration::from_secs(300);
const MAX_IMAGE_SELECTORS: usize = 256;
const MAX_ATTACHMENT_SELECTORS: usize = 64;
const MAX_ID_CHARS: usize = 256;

/// Opaque selector lookup errors inside the Runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) enum AnnouncementSelectorError {
    InvalidSelector,
    SessionMismatch,
    MissingOrExpired,
}

#[derive(Clone)]
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
struct StoredAnnouncementImage {
    source: AnnouncementImageSource,
    created_at: Instant,
}

/// Verified attachment record retained in Rust behind an opaque UUID selector.
#[derive(Clone)]
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) struct StoredAnnouncementAttachment {
    pub(super) download_url: Url,
    pub(super) name: String,
    pub(super) suggested_filename: String,
    pub(super) size: Option<String>,
    pub(super) course_id: String,
    pub(super) announcement_id: String,
    pub(super) created_at: Instant,
}

impl fmt::Debug for StoredAnnouncementAttachment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredAnnouncementAttachment")
            .field("origin", &self.download_url.origin().ascii_serialization())
            .field("name", &self.name)
            .field("suggested_filename", &self.suggested_filename)
            .field("size", &self.size)
            .field("course_id", &self.course_id)
            .field("announcement_id", &self.announcement_id)
            .finish()
    }
}

/// Account- and cookie-jar-bound selector registry for announcement inline
/// images and attachment downloads.
///
/// Selectors are intentionally kept reusable until TTL expiry (300 s) or
/// [`Self::clear`] so Flutter widget rebuilds, image zoom views, and retried
/// save dialogs work seamlessly without re-fetching `beforeViewXs`.
#[derive(Default)]
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) struct AnnouncementRuntimeState {
    owner: Option<UserIdentity>,
    transport: Option<CampusHttpTransport>,
    images: HashMap<String, StoredAnnouncementImage>,
    attachments: HashMap<String, StoredAnnouncementAttachment>,
}

impl AnnouncementRuntimeState {
    /// Drops all stored image and attachment selectors and resets session
    /// binding. Call on logout, account switch, course-list refresh, or Learn
    /// session invalidation.
    pub(super) fn clear(&mut self) {
        self.owner = None;
        self.transport = None;
        self.images.clear();
        self.attachments.clear();
    }

    /// Binds selector ownership to the proven account and Cookie jar. Any
    /// change in account or `CampusCookieStore` identity immediately purges all
    /// previously issued selectors.
    pub(super) fn bind(&mut self, user: &UserIdentity, transport: &CampusHttpTransport) {
        let same_binding = self.owner.as_ref() == Some(user)
            && self
                .transport
                .as_ref()
                .is_some_and(|old| Arc::ptr_eq(old.cookie_jar(), transport.cookie_jar()));
        if !same_binding {
            *self = Self {
                owner: Some(user.clone()),
                transport: Some(transport.clone()),
                ..Self::default()
            };
        }
    }

    fn matches_binding(&self, user: &UserIdentity, transport: &CampusHttpTransport) -> bool {
        self.owner.as_ref() == Some(user)
            && self
                .transport
                .as_ref()
                .is_some_and(|old| Arc::ptr_eq(old.cookie_jar(), transport.cookie_jar()))
    }

    fn prune_expired(&mut self) {
        self.images
            .retain(|_, entry| entry.created_at.elapsed() < SELECTOR_TTL);
        self.attachments
            .retain(|_, entry| entry.created_at.elapsed() < SELECTOR_TTL);
    }

    /// Registers one inline image source under a fresh random UUID selector.
    pub(super) fn register_image(
        &mut self,
        user: &UserIdentity,
        transport: &CampusHttpTransport,
        source: AnnouncementImageSource,
    ) -> String {
        self.bind(user, transport);
        self.prune_expired();
        while self.images.len() >= MAX_IMAGE_SELECTORS {
            let Some(oldest_key) = self
                .images
                .iter()
                .min_by_key(|(_, entry)| entry.created_at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.images.remove(&oldest_key);
        }
        let selector = Uuid::new_v4().to_string();
        self.images.insert(
            selector.clone(),
            StoredAnnouncementImage {
                source,
                created_at: Instant::now(),
            },
        );
        selector
    }

    /// Resolves one inline image source by opaque selector for the bound
    /// account and Cookie jar. Does not consume the selector so repeated loads
    /// (widget rebuild / zoom) succeed until the 300 s TTL or `clear()`.
    pub(super) fn take_or_get_image(
        &self,
        user: &UserIdentity,
        transport: &CampusHttpTransport,
        selector: &str,
    ) -> Result<AnnouncementImageSource, AnnouncementSelectorError> {
        if Uuid::parse_str(selector).is_err() {
            return Err(AnnouncementSelectorError::InvalidSelector);
        }
        if !self.matches_binding(user, transport) {
            return Err(AnnouncementSelectorError::SessionMismatch);
        }
        let Some(entry) = self.images.get(selector) else {
            return Err(AnnouncementSelectorError::MissingOrExpired);
        };
        if entry.created_at.elapsed() >= SELECTOR_TTL {
            return Err(AnnouncementSelectorError::MissingOrExpired);
        }
        Ok(entry.source.clone())
    }

    /// Registers one validated announcement attachment under a fresh random
    /// UUID selector.
    pub(super) fn register_attachment(
        &mut self,
        user: &UserIdentity,
        transport: &CampusHttpTransport,
        course_id: String,
        announcement_id: String,
        attachment: LearnAnnouncementAttachment,
    ) -> String {
        self.bind(user, transport);
        self.prune_expired();
        while self.attachments.len() >= MAX_ATTACHMENT_SELECTORS {
            let Some(oldest_key) = self
                .attachments
                .iter()
                .min_by_key(|(_, entry)| entry.created_at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.attachments.remove(&oldest_key);
        }
        let selector = Uuid::new_v4().to_string();
        self.attachments.insert(
            selector.clone(),
            StoredAnnouncementAttachment {
                download_url: attachment.download_url,
                name: attachment.name,
                suggested_filename: attachment.suggested_filename,
                size: attachment.size,
                course_id,
                announcement_id,
                created_at: Instant::now(),
            },
        );
        selector
    }

    /// Resolves one announcement attachment by opaque selector for the bound
    /// account and Cookie jar. Kept alive for save-dialog retries until the
    /// 300 s TTL or `clear()`.
    pub(super) fn get_attachment(
        &self,
        user: &UserIdentity,
        transport: &CampusHttpTransport,
        selector: &str,
    ) -> Result<StoredAnnouncementAttachment, AnnouncementSelectorError> {
        if Uuid::parse_str(selector).is_err() {
            return Err(AnnouncementSelectorError::InvalidSelector);
        }
        if !self.matches_binding(user, transport) {
            return Err(AnnouncementSelectorError::SessionMismatch);
        }
        let Some(entry) = self.attachments.get(selector) else {
            return Err(AnnouncementSelectorError::MissingOrExpired);
        };
        if entry.created_at.elapsed() >= SELECTOR_TTL {
            return Err(AnnouncementSelectorError::MissingOrExpired);
        }
        Ok(entry.clone())
    }
}

/// Proves the live Identity + Learn session and returns the bound account so
/// the caller can verify selector ownership against `AnnouncementRuntimeState`.
pub(super) async fn prove_session_for_selector(
    runtime: &mut CampusRuntime,
) -> Result<UserIdentity, String> {
    let (user, _source) = learn_homework_runtime::prove_source(runtime).await?;
    Ok(user)
}

/// Executes a live, exclusive announcement detail fetch (`beforeViewXs` /
/// `beforeViewJs`), marking the announcement read on the server and returning
/// the bound account + parsed detail.
pub(super) async fn execute_detail(
    runtime: &mut CampusRuntime,
    course_id: &str,
    announcement_id: &str,
    fallback_body_html: Option<&str>,
    fallback_attachment_name: Option<&str>,
) -> Result<(UserIdentity, LearnAnnouncementDetail), String> {
    runtime.allow_live_operation()?;
    let course_id = course_id.trim();
    if course_id.is_empty() || course_id.len() > MAX_ID_CHARS || course_id.chars().any(char::is_control)
    {
        return runtime.fail("网络学堂课程 ID 无效");
    }
    let announcement_id = announcement_id.trim();
    if announcement_id.is_empty()
        || announcement_id.len() > MAX_ID_CHARS
        || announcement_id.chars().any(char::is_control)
    {
        return runtime.fail("网络学堂公告 ID 无效");
    }

    let (user, source) = learn_homework_runtime::prove_source(runtime).await?;
    if !runtime
        .learn_course_ids
        .iter()
        .any(|known| known == course_id)
    {
        if !runtime.learn_course_ids.is_empty() {
            return runtime.fail("网络学堂课程不在当前真实课程列表中");
        }
        let courses = runtime.load_learn_courses().await?;
        if courses.status != "ready"
            || !courses
                .courses
                .iter()
                .any(|course| course.course_id == course_id)
        {
            return runtime.fail("网络学堂课程不在当前真实课程列表中");
        }
    }

    let Some(csrf) = runtime.coordinator.bound_csrf(ServiceId::Learn) else {
        return runtime.fail("学习平台 CSRF 未确认");
    };

    let detail = fetch_announcement_detail(
        source.learn(),
        source.registrar().transport(),
        &csrf,
        course_id,
        announcement_id,
        fallback_body_html,
        fallback_attachment_name,
    )
    .await
    .map_err(|error| map_announcement_error(runtime, error))?;

    verify_post_operation_session(runtime, &user)?;
    runtime.last_error = None;
    runtime.persist_resume_state_after_live_read(&user, "learn");
    Ok((user, detail))
}

/// Resolves one inline announcement image to verified raster bytes.
///
/// `InlineBytes` (already validated `data:image/...` payloads) are returned
/// directly without network I/O; `AuthenticatedUrl` payloads are fetched via
/// `CampusHttpTransport` with the bound Learn CSRF token.
pub(super) async fn execute_image(
    runtime: &mut CampusRuntime,
    source: AnnouncementImageSource,
) -> Result<LearnAnnouncementImage, String> {
    match source {
        AnnouncementImageSource::InlineBytes { mime_type, bytes } => {
            Ok(LearnAnnouncementImage { mime_type, bytes })
        }
        AnnouncementImageSource::AuthenticatedUrl { url } => {
            let (user, live_source) = learn_homework_runtime::prove_source(runtime).await?;
            let Some(csrf) = runtime.coordinator.bound_csrf(ServiceId::Learn) else {
                return runtime.fail("学习平台 CSRF 未确认");
            };
            let image = fetch_announcement_image(
                &url,
                &live_source.learn().config().base_url,
                &csrf,
                live_source.registrar().transport(),
            )
            .await
            .map_err(|error| map_announcement_error(runtime, error))?;
            verify_post_operation_session(runtime, &user)?;
            runtime.last_error = None;
            runtime.persist_resume_state_after_live_read(&user, "learn");
            Ok(image)
        }
    }
}

/// Streams a previously registered announcement attachment atomically to the
/// caller-chosen `output_path`.
pub(super) async fn execute_attachment_download(
    runtime: &mut CampusRuntime,
    attachment: &StoredAnnouncementAttachment,
    output_path: &str,
) -> Result<u64, String> {
    runtime.allow_live_operation()?;
    let destination = checked_destination(output_path).map_err(|error| match error {
        LearnFileDownloadError::Exists => {
            fixed_error(runtime, "目标文件已存在，请另选保存位置")
        }
        LearnFileDownloadError::Storage => {
            fixed_error(runtime, "所选保存位置无法写入，请重新选择")
        }
        _ => fixed_error(runtime, "网络学堂公告附件保存路径无效，请重新选择"),
    })?;
    if destination.symlink_metadata().is_ok() {
        return runtime.fail("目标文件已存在，请另选保存位置");
    }

    let (user, live_source) = learn_homework_runtime::prove_source(runtime).await?;
    let Some(csrf) = runtime.coordinator.bound_csrf(ServiceId::Learn) else {
        return runtime.fail("学习平台 CSRF 未确认");
    };

    let bytes = download_announcement_attachment(
        &attachment.download_url,
        &live_source.learn().config().base_url,
        &csrf,
        live_source.registrar().transport(),
        &attachment.suggested_filename,
        Path::new(output_path),
    )
    .await
    .map_err(|error| map_announcement_error(runtime, error))?;

    verify_post_operation_session(runtime, &user)?;
    runtime.last_error = None;
    runtime.persist_resume_state_after_live_read(&user, "learn");
    Ok(bytes)
}

/// Favorites or unfavorites one Learn announcement (student-only) via
/// `LearnWriteAdapter::set_announcement_favorite`.
pub(super) async fn execute_set_favorite(
    runtime: &mut CampusRuntime,
    announcement_id: &str,
    favorited: bool,
) -> Result<bool, String> {
    runtime.allow_live_operation()?;
    let announcement_id = announcement_id.trim();
    if announcement_id.is_empty()
        || announcement_id.len() > MAX_ID_CHARS
        || announcement_id.chars().any(char::is_control)
    {
        return runtime.fail("网络学堂公告 ID 无效");
    }

    let (user, live_source) = learn_homework_runtime::prove_source(runtime).await?;
    let Some(csrf) = runtime.coordinator.bound_csrf(ServiceId::Learn) else {
        return runtime.fail("学习平台 CSRF 未确认");
    };

    let adapter = LearnWriteAdapter::new(
        live_source.learn().clone(),
        live_source.registrar().transport().clone(),
    );
    let confirmed = adapter
        .set_announcement_favorite(&csrf, announcement_id, favorited)
        .await
        .map_err(|error| map_favorite_write_error(runtime, error))?;

    verify_post_operation_session(runtime, &user)?;
    runtime.last_error = None;
    runtime.persist_resume_state_after_live_read(&user, "learn");
    Ok(confirmed)
}

pub(super) fn map_selector_error(
    runtime: &mut CampusRuntime,
    error: AnnouncementSelectorError,
    kind: &'static str,
) -> String {
    let message = match (error, kind) {
        (AnnouncementSelectorError::InvalidSelector, "image") => {
            "公告图片选择无效，请重新打开公告详情"
        }
        (AnnouncementSelectorError::InvalidSelector, _) => {
            "公告附件选择无效，请重新打开公告详情"
        }
        (AnnouncementSelectorError::SessionMismatch, _) => {
            "网络学堂账号会话已变更，请重新打开公告详情"
        }
        (AnnouncementSelectorError::MissingOrExpired, "image") => {
            "公告图片链接已过期，请重新打开公告详情"
        }
        (AnnouncementSelectorError::MissingOrExpired, _) => {
            "公告附件链接已过期，请重新打开公告详情"
        }
    };
    fixed_error(runtime, message)
}

pub(super) fn map_announcement_error(
    runtime: &mut CampusRuntime,
    error: LearnAnnouncementError,
) -> String {
    match error {
        LearnAnnouncementError::SessionExpired
        | LearnAnnouncementError::LearnClient(
            crate::learn_client::LearnClientError::SessionExpired,
        ) => {
            runtime.invalidate_learn_session();
            fixed_error(runtime, "学习平台服务会话已过期，请重新建立")
        }
        LearnAnnouncementError::EmptyCourseId | LearnAnnouncementError::InvalidCourseId => {
            fixed_error(runtime, "网络学堂课程 ID 无效")
        }
        LearnAnnouncementError::EmptyAnnouncementId
        | LearnAnnouncementError::InvalidAnnouncementId => {
            fixed_error(runtime, "网络学堂公告 ID 无效")
        }
        LearnAnnouncementError::MissingCsrf
        | LearnAnnouncementError::ForeignCsrf
        | LearnAnnouncementError::InvalidCsrfParameter => {
            fixed_error(runtime, "学习平台 CSRF 未确认，请重新建立会话")
        }
        LearnAnnouncementError::InvalidRoute(_) | LearnAnnouncementError::RoleMismatch { .. } => {
            fixed_error(runtime, "网络学堂公告来源路径未确认，已停止读取")
        }
        LearnAnnouncementError::LearnClient(_) => {
            fixed_error(runtime, "网络学堂公告响应来源未确认，已停止读取")
        }
        LearnAnnouncementError::Transport(_) => {
            fixed_error(runtime, "网络学堂公告网络连接失败，请稍后重试")
        }
        LearnAnnouncementError::HttpStatus { .. } => {
            fixed_error(runtime, "网络学堂公告请求失败，请稍后重试")
        }
        LearnAnnouncementError::ResponseTooLarge
        | LearnAnnouncementError::InvalidDetail
        | LearnAnnouncementError::ConflictingRecords
        | LearnAnnouncementError::Parse(_) => {
            fixed_error(runtime, "网络学堂公告数据格式未确认，请稍后重试")
        }
        LearnAnnouncementError::ImageTooLarge => {
            fixed_error(runtime, "公告内嵌图片超过 12 MB 大小上限")
        }
        LearnAnnouncementError::InvalidImage => {
            fixed_error(runtime, "公告内嵌图片内容未确认，无法显示")
        }
        LearnAnnouncementError::AttachmentTooLarge => {
            fixed_error(runtime, "公告附件超过 512 MB 下载上限")
        }
        LearnAnnouncementError::InvalidAttachmentContent => {
            fixed_error(runtime, "网络学堂公告附件返回内容未确认，已停止保存")
        }
        LearnAnnouncementError::DestinationExists => {
            fixed_error(runtime, "目标文件已存在，请另选保存位置")
        }
        LearnAnnouncementError::Storage => {
            fixed_error(runtime, "所选保存位置无法写入，请重新选择")
        }
    }
}

pub(super) fn map_favorite_write_error(
    runtime: &mut CampusRuntime,
    error: LearnWriteError,
) -> String {
    match error {
        LearnWriteError::SessionExpired => {
            runtime.invalidate_learn_session();
            fixed_error(runtime, "学习平台服务会话已过期，请重新建立")
        }
        LearnWriteError::UnsupportedRole => {
            fixed_error(runtime, "仅学生角色支持收藏或取消收藏课程公告")
        }
        LearnWriteError::InvalidCsrf => {
            fixed_error(runtime, "学习平台 CSRF 未确认，请重新建立会话")
        }
        LearnWriteError::InvalidInput { .. } => {
            fixed_error(runtime, "网络学堂公告参数无效")
        }
        LearnWriteError::RouteRejected => {
            fixed_error(runtime, "网络学堂公告收藏来源路径未确认，已停止操作")
        }
        LearnWriteError::Network => {
            fixed_error(runtime, "网络学堂公告收藏网络连接失败，请稍后重试")
        }
        LearnWriteError::HttpStatus(_) => {
            fixed_error(runtime, "网络学堂公告收藏请求失败，请稍后重试")
        }
        LearnWriteError::ServiceRejected { .. } => {
            fixed_error(runtime, "网络学堂拒绝了本次公告收藏操作")
        }
        LearnWriteError::Unconfirmed => {
            fixed_error(runtime, "网络学堂公告收藏结果未确认，请刷新后查看")
        }
    }
}

fn verify_post_operation_session(
    runtime: &mut CampusRuntime,
    user: &UserIdentity,
) -> Result<(), String> {
    runtime.allow_live_operation()?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Learn)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Learn)
            .user
            .as_ref()
            != Some(user)
    {
        return runtime.fail("网络学堂账号会话未确认，请重新登录");
    }
    Ok(())
}

fn fixed_error(runtime: &mut CampusRuntime, message: &'static str) -> String {
    runtime.last_error = Some(message.to_owned());
    message.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_user(name: &str) -> UserIdentity {
        UserIdentity {
            username: name.to_owned(),
            display_name: None,
        }
    }

    fn test_attachment() -> LearnAnnouncementAttachment {
        LearnAnnouncementAttachment {
            download_url: Url::parse(
                "https://learn.tsinghua.edu.cn/b/wlxt/kcgg/wlkc_ggb/student/downloadFile?wjid=1",
            )
            .expect("url"),
            name: "提纲.pdf".to_owned(),
            suggested_filename: "提纲.pdf".to_owned(),
            size: Some("120 KB".to_owned()),
        }
    }

    #[test]
    fn announcement_runtime_state_binds_account_and_cookie_jar_and_reuses_selectors() {
        let mut state = AnnouncementRuntimeState::default();
        let alice = test_user("alice");
        let bob = test_user("bob");
        let jar1 = CampusHttpTransport::new("THYou/test").expect("jar1");
        let jar2 = CampusHttpTransport::new("THYou/test").expect("jar2");

        let img_source = AnnouncementImageSource::InlineBytes {
            mime_type: "image/png".to_owned(),
            bytes: vec![1, 2, 3],
        };
        let img_sel = state.register_image(&alice, &jar1, img_source.clone());
        let att_sel = state.register_attachment(
            &alice,
            &jar1,
            "c-1".to_owned(),
            "g-1".to_owned(),
            test_attachment(),
        );

        // Reusable across widget rebuilds / zoom / save-dialog cancel.
        assert_eq!(
            state.take_or_get_image(&alice, &jar1, &img_sel),
            Ok(img_source.clone())
        );
        assert_eq!(
            state.take_or_get_image(&alice, &jar1, &img_sel),
            Ok(img_source)
        );
        assert_eq!(
            state
                .get_attachment(&alice, &jar1, &att_sel)
                .expect("att 1")
                .name,
            "提纲.pdf"
        );
        assert_eq!(
            state
                .get_attachment(&alice, &jar1, &att_sel)
                .expect("att 2")
                .suggested_filename,
            "提纲.pdf"
        );

        // Non-UUID rejected immediately.
        assert_eq!(
            state.take_or_get_image(&alice, &jar1, "not-a-uuid"),
            Err(AnnouncementSelectorError::InvalidSelector)
        );
        assert_eq!(
            state.get_attachment(&alice, &jar1, "not-a-uuid").unwrap_err(),
            AnnouncementSelectorError::InvalidSelector
        );

        // Account switch and Cookie jar replacement are rejected.
        assert_eq!(
            state.take_or_get_image(&bob, &jar1, &img_sel),
            Err(AnnouncementSelectorError::SessionMismatch)
        );
        assert_eq!(
            state.take_or_get_image(&alice, &jar2, &img_sel),
            Err(AnnouncementSelectorError::SessionMismatch)
        );
        assert_eq!(
            state.get_attachment(&alice, &jar2, &att_sel).unwrap_err(),
            AnnouncementSelectorError::SessionMismatch
        );

        // Expired TTL entry is rejected.
        if let Some(entry) = state.images.get_mut(&img_sel) {
            entry.created_at = Instant::now() - SELECTOR_TTL - Duration::from_secs(1);
        }
        assert_eq!(
            state.take_or_get_image(&alice, &jar1, &img_sel),
            Err(AnnouncementSelectorError::MissingOrExpired)
        );

        // Clear invalidates everything.
        state.clear();
        assert_eq!(
            state.get_attachment(&alice, &jar1, &att_sel).unwrap_err(),
            AnnouncementSelectorError::SessionMismatch
        );
    }

    #[test]
    fn announcement_runtime_state_caps_image_and_attachment_entries() {
        let mut state = AnnouncementRuntimeState::default();
        let alice = test_user("alice");
        let jar = CampusHttpTransport::new("THYou/test").expect("jar");

        for i in 0..(MAX_IMAGE_SELECTORS + 20) {
            let _ = state.register_image(
                &alice,
                &jar,
                AnnouncementImageSource::InlineBytes {
                    mime_type: "image/png".to_owned(),
                    bytes: vec![i as u8],
                },
            );
        }
        assert_eq!(state.images.len(), MAX_IMAGE_SELECTORS);

        for i in 0..(MAX_ATTACHMENT_SELECTORS + 10) {
            let _ = state.register_attachment(
                &alice,
                &jar,
                "c-1".to_owned(),
                format!("g-{i}"),
                test_attachment(),
            );
        }
        assert_eq!(state.attachments.len(), MAX_ATTACHMENT_SELECTORS);
    }
}
