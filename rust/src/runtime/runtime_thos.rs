//! THOS target proof and short-lived presentation snapshot, owned by the one
//! application Runtime. No credentials, tickets or response bodies are cached.

use super::*;
use crate::{
    api::thos::{
        ThosCollectedServicesDto, ThosCourseScoreDto, ThosFilterMetadataDto, ThosPhaseStepsDto,
        ThosServiceReminderDto, ThosServicesDto, ThosTaskHistoryDto, ThosTaskListDto,
    },
    auth::AccountAuthState,
    error::{Error, ErrorCode, Service},
    read::{CacheFreshness, ReadMetadata, ReadResult, ReadSource},
    service_hall::PendingTasks,
    thos::{ThosClient, ThosError, ThosListKind},
};

#[derive(Default)]
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) struct ThosRuntimeState {
    owner: Option<UserIdentity>,
    transport: Option<crate::transport::CampusHttpTransport>,
    handoff_attempted: bool,
    snapshot: Option<(std::time::Instant, ReadResult<PendingTasks>)>,
    services_snapshot: Option<(std::time::Instant, ThosServicesDto)>,
    task_lists: HashMap<String, (std::time::Instant, ThosTaskListDto)>,
    phase_selectors: HashMap<String, String>,
    phase_steps: HashMap<String, (std::time::Instant, ThosPhaseStepsDto)>,
}

#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
impl ThosRuntimeState {
    fn bind(&mut self, user: &UserIdentity, transport: &crate::transport::CampusHttpTransport) {
        if self.owner.as_ref() != Some(user)
            || self
                .transport
                .as_ref()
                .is_none_or(|old| !Arc::ptr_eq(old.cookie_jar(), transport.cookie_jar()))
        {
            *self = Self {
                owner: Some(user.clone()),
                transport: Some(transport.clone()),
                ..Self::default()
            };
        }
    }

    pub(super) fn invalidate_snapshot(&mut self) {
        self.snapshot = None;
        self.services_snapshot = None;
        self.task_lists.clear();
        self.phase_selectors.clear();
        self.phase_steps.clear();
        // A failed/consumed handoff remains consumed until the login boundary.
    }

    pub(super) fn reset_handoff_gate(&mut self) {
        self.handoff_attempted = false;
    }
}

pub(super) fn cached(runtime: &CampusRuntime) -> Option<ReadResult<PendingTasks>> {
    if !cache_context_matches(runtime) {
        return None;
    }
    let (at, value) = runtime.thos.snapshot.as_ref()?;
    (at.elapsed() < Duration::from_secs(60)).then(|| value.clone())
}

fn cache_context_matches(runtime: &CampusRuntime) -> bool {
    let Some(user) = runtime
        .coordinator
        .registry()
        .snapshot_for(ServiceId::Identity)
        .user
    else {
        return false;
    };
    let Some(info) = runtime.info_adapter.as_ref() else {
        return false;
    };
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Info)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(&user)
        || runtime.thos.owner.as_ref() != Some(&user)
    {
        return false;
    }
    let transport = runtime.identity.transport();
    Arc::ptr_eq(info.transport().cookie_jar(), transport.cookie_jar())
        && runtime
            .thos
            .transport
            .as_ref()
            .is_some_and(|cached| Arc::ptr_eq(cached.cookie_jar(), transport.cookie_jar()))
}

pub(super) fn cached_services(runtime: &CampusRuntime) -> Option<ThosServicesDto> {
    if !cache_context_matches(runtime) {
        return None;
    }
    let (at, value) = runtime.thos.services_snapshot.as_ref()?;
    if at.elapsed() >= Duration::from_secs(60) || !value.complete {
        return None;
    }
    let mut value = value.clone();
    value.source = "cache".into();
    Some(value)
}

pub(super) fn cached_task_list(runtime: &CampusRuntime, kind: &str) -> Option<ThosTaskListDto> {
    let kind = ThosListKind::parse(kind).ok()?;
    if !cache_context_matches(runtime) {
        return None;
    }
    let (at, value) = runtime.thos.task_lists.get(kind.key())?;
    if at.elapsed() >= Duration::from_secs(60) || !value.complete {
        return None;
    }
    let mut value = value.clone();
    value.source = "cache".into();
    Some(value)
}

pub(super) fn task_list_cache_is_fresh(runtime: &CampusRuntime, kind: &str) -> bool {
    let Ok(kind) = ThosListKind::parse(kind) else {
        return false;
    };
    cache_context_matches(runtime)
        && runtime
            .thos
            .task_lists
            .get(kind.key())
            .is_some_and(|(at, value)| at.elapsed() < Duration::from_secs(60) && value.complete)
}

pub(super) fn cached_phase_steps(
    runtime: &CampusRuntime,
    task_id: &str,
) -> Option<ThosPhaseStepsDto> {
    if !cache_context_matches(runtime)
        || !runtime
            .thos
            .task_lists
            .get(ThosListKind::Phases.key())
            .is_some_and(|(at, list)| at.elapsed() < Duration::from_secs(60) && list.complete)
        || !runtime.thos.phase_selectors.contains_key(task_id)
    {
        return None;
    }
    let (at, value) = runtime.thos.phase_steps.get(task_id)?;
    if at.elapsed() >= Duration::from_secs(60) {
        return None;
    }
    let mut value = value.clone();
    value.source = "cache".into();
    Some(value)
}

#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) async fn read(
    runtime: &mut CampusRuntime,
    force_refresh: bool,
) -> Result<ReadResult<PendingTasks>, Error> {
    runtime
        .allow_live_operation()
        .map_err(|_| service_hall_error(ErrorCode::InteractionInProgress))?;
    let user = runtime
        .ensure_identity_user_for_live_read()
        .await
        .map_err(|_| {
            service_hall_error(identity_error_code(
                runtime.auth_status().identity().state(),
            ))
        })?;
    runtime
        .ensure_info_reader_session(&user)
        .await
        .map_err(|_| {
            service_hall_error(if runtime.has_pending_service_second_factor_for(None) {
                ErrorCode::InteractionRequired
            } else {
                ErrorCode::ServiceUnavailable
            })
        })?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Info)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(&user)
    {
        return Err(service_hall_error(ErrorCode::ContextMismatch));
    }
    let info = runtime
        .info_adapter
        .as_ref()
        .ok_or_else(|| service_hall_error(ErrorCode::SessionRequired))?;
    let transport = runtime.identity.transport().clone();
    if !Arc::ptr_eq(info.transport().cookie_jar(), transport.cookie_jar()) {
        return Err(service_hall_error(ErrorCode::ContextMismatch));
    }
    runtime.thos.bind(&user, &transport);
    if !force_refresh {
        if let Some((at, value)) = &runtime.thos.snapshot {
            if at.elapsed() < Duration::from_secs(60) {
                return Ok(ReadResult::new(
                    value.data().clone(),
                    ReadMetadata::new(
                        ReadSource::MemoryCache,
                        CacheFreshness::Fresh,
                        value.metadata().observed_at(),
                        value.metadata().coverage(),
                        None,
                    ),
                ));
            }
        }
    }
    // A failed refresh must not leave a previously live-looking memory result.
    runtime.thos.invalidate_snapshot();
    runtime.local_read_hub.invalidate_thos_snapshots();
    if force_refresh {
        runtime.thos.reset_handoff_gate();
    }
    let client = ThosClient::new(&info.config().webvpn_base_url, transport)
        .map_err(|_| service_hall_error(ErrorCode::InvalidResponse))?;
    let counts = match client.counts().await {
        Ok(counts) => counts,
        Err(ThosError::Session) if !runtime.thos.handoff_attempted => {
            // Mark before await: cancellation or an ambiguous response cannot
            // be replayed by a second widget or automatic refresh.
            runtime.thos.handoff_attempted = true;
            info.additional_roaming(crate::thos::ROAM_ID)
                .await
                .map_err(|_| service_hall_error(ErrorCode::OutcomeUnconfirmed))?;
            client.counts().await.map_err(map_thos_error)?
        }
        Err(error) => return Err(map_thos_error(error)),
    };
    // Counts are the target application's business proof. INFO proof alone
    // never authorizes a fabricated empty THOS result.
    let pending = client.pending(counts).await.map_err(map_thos_error)?;
    runtime
        .allow_live_operation()
        .map_err(|_| service_hall_error(ErrorCode::InteractionInProgress))?;
    let result = ReadResult::new(
        pending.clone(),
        ReadMetadata::new(
            ReadSource::Live,
            CacheFreshness::NotApplicable,
            Utc::now(),
            pending.coverage(),
            None,
        ),
    );
    if pending.is_complete() {
        runtime.thos.snapshot = Some((std::time::Instant::now(), result.clone()));
        runtime.local_read_hub.record_thos_pending(&user.username, result.clone());
    }
    runtime.persist_resume_state_after_live_read(&user, "info");
    Ok(result)
}

#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) async fn search_services(
    runtime: &mut CampusRuntime,
    filter: &crate::thos::ThosServiceFilter,
    force_refresh: bool,
) -> Result<ThosServicesDto, String> {
    if !filter.has_server_filter() {
        let services = read_services(runtime, force_refresh).await?;
        return crate::thos::filter_thos_services(&services, filter);
    }
    // Validate filter before touching live session.
    let _ = crate::thos::build_services_page_params(1, filter)?;
    runtime.allow_live_operation()?;
    let user = runtime
        .ensure_identity_user_for_live_read()
        .await
        .map_err(|_| "请先完成统一认证后检索网上服务大厅服务目录".to_owned())?;
    runtime
        .ensure_info_reader_session(&user)
        .await
        .map_err(|_| "网上服务大厅所需的门户会话未建立，请重试".to_owned())?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Info)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(&user)
    {
        return Err("网上服务大厅账号会话未确认，请重新登录".into());
    }
    let info = runtime
        .info_adapter
        .as_ref()
        .ok_or("网上服务大厅缺少门户会话")?;
    let transport = runtime.identity.transport().clone();
    if !Arc::ptr_eq(info.transport().cookie_jar(), transport.cookie_jar()) {
        return Err("网上服务大厅账号会话未确认，请重新登录".into());
    }
    runtime.thos.bind(&user, &transport);
    let client = ThosClient::new(&info.config().webvpn_base_url, transport)
        .map_err(|e| e.message().to_owned())?;
    let _counts = match client.counts().await {
        Ok(counts) => counts,
        Err(ThosError::Session) if !runtime.thos.handoff_attempted => {
            runtime.thos.handoff_attempted = true;
            info.additional_roaming(crate::thos::ROAM_ID)
                .await
                .map_err(|_| "网上服务大厅会话续接未确认，请重新建立登录会话".to_owned())?;
            client.counts().await.map_err(|e| e.message().to_owned())?
        }
        Err(error) => return Err(error.message().into()),
    };
    let result = client.services_filtered(filter).await.map_err(|error| {
        if error == ThosError::Response {
            "网上服务大厅服务目录数据格式未确认，请稍后重试".to_owned()
        } else {
            error.message().to_owned()
        }
    })?;
    runtime.allow_live_operation()?;
    runtime.persist_resume_state_after_live_read(&user, "info");
    Ok(result)
}

fn identity_error_code(state: AccountAuthState) -> ErrorCode {
    match state {
        AccountAuthState::SignedOut => ErrorCode::SessionRequired,
        AccountAuthState::Expired | AccountAuthState::RestoredUnverified => {
            ErrorCode::SessionExpired
        }
        AccountAuthState::NeedsInteraction => ErrorCode::InteractionRequired,
        AccountAuthState::Authenticating => ErrorCode::InteractionInProgress,
        AccountAuthState::Authenticated => ErrorCode::ServiceUnavailable,
    }
}

fn map_thos_error(error: ThosError) -> Error {
    let code = match error {
        ThosError::Session => ErrorCode::SessionExpired,
        ThosError::Network => ErrorCode::NetworkUnavailable,
        ThosError::Http | ThosError::Business => ErrorCode::ServiceUnavailable,
        // A refused redirect may arrive as a well-formed response, so it must
        // not be reported as an unconfirmed payload format.
        ThosError::Route => ErrorCode::RedirectRefused,
        ThosError::Response => ErrorCode::InvalidResponse,
        ThosError::InvalidInput => ErrorCode::InvalidInput,
    };
    service_hall_error(code)
}

fn service_hall_error(code: ErrorCode) -> Error {
    Error::new(Service::ServiceHall, code)
}

#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) async fn read_services(
    runtime: &mut CampusRuntime,
    force_refresh: bool,
) -> Result<ThosServicesDto, String> {
    runtime.allow_live_operation()?;
    let user = runtime
        .ensure_identity_user_for_live_read()
        .await
        .map_err(|_| "请先完成统一认证后读取网上服务大厅服务目录".to_owned())?;
    runtime
        .ensure_info_reader_session(&user)
        .await
        .map_err(|_| "网上服务大厅所需的门户会话未建立，请重试".to_owned())?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Info)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(&user)
    {
        return Err("网上服务大厅账号会话未确认，请重新登录".into());
    }
    let info = runtime
        .info_adapter
        .as_ref()
        .ok_or("网上服务大厅缺少门户会话")?;
    let transport = runtime.identity.transport().clone();
    if !Arc::ptr_eq(info.transport().cookie_jar(), transport.cookie_jar()) {
        return Err("网上服务大厅账号会话未确认，请重新登录".into());
    }
    runtime.thos.bind(&user, &transport);
    if !force_refresh {
        if let Some((at, value)) = &runtime.thos.services_snapshot {
            if at.elapsed() < Duration::from_secs(60) {
                let mut value = value.clone();
                value.source = "cache".into();
                return Ok(value);
            }
        }
    }
    runtime.thos.services_snapshot = None;
    runtime.local_read_hub.invalidate_thos_snapshots();
    if force_refresh {
        runtime.thos.reset_handoff_gate();
    }
    let client = ThosClient::new(&info.config().webvpn_base_url, transport)
        .map_err(|e| e.message().to_owned())?;
    let _counts = match client.counts().await {
        Ok(counts) => counts,
        Err(ThosError::Session) if !runtime.thos.handoff_attempted => {
            runtime.thos.handoff_attempted = true;
            info.additional_roaming(crate::thos::ROAM_ID)
                .await
                .map_err(|_| "网上服务大厅会话续接未确认，请重新建立登录会话".to_owned())?;
            client.counts().await.map_err(|e| e.message().to_owned())?
        }
        Err(error) => return Err(error.message().into()),
    };
    let result = client.services().await.map_err(|error| {
        if error == ThosError::Response {
            "网上服务大厅服务目录数据格式未确认，请稍后重试".to_owned()
        } else {
            error.message().to_owned()
        }
    })?;
    runtime.allow_live_operation()?;
    if result.complete {
        runtime.thos.services_snapshot = Some((std::time::Instant::now(), result.clone()));
        runtime.local_read_hub.record_thos_services(&user.username, result.clone());
    }
    runtime.persist_resume_state_after_live_read(&user, "info");
    Ok(result)
}

#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) async fn read_task_list(
    runtime: &mut CampusRuntime,
    kind: String,
    force_refresh: bool,
) -> Result<ThosTaskListDto, String> {
    let kind = ThosListKind::parse(&kind)
        .map_err(|_| "网上服务大厅事项类别未确认，已停止读取".to_owned())?;
    runtime.allow_live_operation()?;
    let user = runtime
        .ensure_identity_user_for_live_read()
        .await
        .map_err(|_| "请先完成统一认证后读取网上服务大厅事项".to_owned())?;
    runtime
        .ensure_info_reader_session(&user)
        .await
        .map_err(|_| "网上服务大厅所需的门户会话未建立，请重试".to_owned())?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Info)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(&user)
    {
        return Err("网上服务大厅账号会话未确认，请重新登录".into());
    }
    let info = runtime
        .info_adapter
        .as_ref()
        .ok_or("网上服务大厅缺少门户会话")?;
    let transport = runtime.identity.transport().clone();
    if !Arc::ptr_eq(info.transport().cookie_jar(), transport.cookie_jar()) {
        return Err("网上服务大厅账号会话未确认，请重新登录".into());
    }
    runtime.thos.bind(&user, &transport);
    if !force_refresh {
        if let Some((at, value)) = runtime.thos.task_lists.get(kind.key()) {
            if at.elapsed() < Duration::from_secs(60) {
                let mut value = value.clone();
                value.source = "cache".into();
                return Ok(value);
            }
        }
    }
    runtime.thos.task_lists.remove(kind.key());
    if kind == ThosListKind::Phases {
        runtime.thos.phase_selectors.clear();
        runtime.thos.phase_steps.clear();
    }
    if force_refresh {
        runtime.thos.reset_handoff_gate();
    }
    let client = ThosClient::new(&info.config().webvpn_base_url, transport)
        .map_err(|error| error.message().to_owned())?;
    let _counts = match client.counts().await {
        Ok(counts) => counts,
        Err(ThosError::Session) if !runtime.thos.handoff_attempted => {
            runtime.thos.handoff_attempted = true;
            info.additional_roaming(crate::thos::ROAM_ID)
                .await
                .map_err(|_| "网上服务大厅会话续接未确认，请重新建立登录会话".to_owned())?;
            client
                .counts()
                .await
                .map_err(|error| error.message().to_owned())?
        }
        Err(error) => return Err(error.message().into()),
    };
    let read = client
        .task_list_with_selectors(kind)
        .await
        .map_err(|error| {
            if error == ThosError::Response {
                "网上服务大厅事项数据格式未确认，请稍后重试".to_owned()
            } else {
                error.message().to_owned()
            }
        })?;
    let result = read.dto;
    runtime.allow_live_operation()?;
    if result.complete {
        if kind == ThosListKind::Phases {
            runtime.thos.phase_selectors = read.phase_selectors;
        }
        runtime.thos.task_lists.insert(
            kind.key().into(),
            (std::time::Instant::now(), result.clone()),
        );
    }
    runtime.persist_resume_state_after_live_read(&user, "info");
    Ok(result)
}

#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) async fn read_phase_steps(
    runtime: &mut CampusRuntime,
    task_id: String,
    force_refresh: bool,
) -> Result<ThosPhaseStepsDto, String> {
    runtime.allow_live_operation()?;
    let user = runtime.ensure_identity_user_for_live_read().await?;
    runtime.ensure_info_reader_session(&user).await?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Info)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(&user)
    {
        return Err("网上服务大厅阶段步骤账号会话未确认".into());
    }
    let info = runtime
        .info_adapter
        .as_ref()
        .ok_or("网上服务大厅缺少门户会话")?;
    let transport = runtime.identity.transport().clone();
    if !Arc::ptr_eq(info.transport().cookie_jar(), transport.cookie_jar()) {
        return Err("网上服务大厅阶段步骤账号会话未确认".into());
    }
    runtime.thos.bind(&user, &transport);
    let list_ready = runtime
        .thos
        .task_lists
        .get(ThosListKind::Phases.key())
        .is_some_and(|(at, list)| at.elapsed() < Duration::from_secs(60) && list.complete);
    let aggregate_id = if list_ready {
        runtime.thos.phase_selectors.get(&task_id).cloned()
    } else {
        None
    }
    .ok_or("请先刷新完整的阶段性事项列表，再读取步骤")?;
    if !force_refresh {
        if let Some((at, value)) = runtime.thos.phase_steps.get(&task_id) {
            if at.elapsed() < Duration::from_secs(60) {
                let mut cached = value.clone();
                cached.source = "cache".into();
                return Ok(cached);
            }
        }
    }
    runtime.thos.phase_steps.remove(&task_id);
    if force_refresh {
        runtime.thos.reset_handoff_gate();
    }
    let client = ThosClient::new(&info.config().webvpn_base_url, transport)
        .map_err(|error| error.message().to_owned())?;
    match client.counts().await {
        Ok(_) => {}
        Err(ThosError::Session) if !runtime.thos.handoff_attempted => {
            runtime.thos.handoff_attempted = true;
            info.additional_roaming(crate::thos::ROAM_ID)
                .await
                .map_err(|_| "网上服务大厅会话续接未确认，请重新建立登录会话".to_owned())?;
            client
                .counts()
                .await
                .map_err(|error| error.message().to_owned())?;
        }
        Err(error) => return Err(error.message().into()),
    }
    let steps = client.phase_steps(&aggregate_id).await.map_err(|error| {
        if error == ThosError::Response {
            "网上服务大厅阶段步骤数据格式未确认，请稍后重试".to_owned()
        } else {
            error.message().to_owned()
        }
    })?;
    runtime.allow_live_operation()?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Info)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(&user)
    {
        return Err("网上服务大厅阶段步骤账号会话未确认".into());
    }
    let result = ThosPhaseStepsDto {
        task_id: task_id.clone(),
        steps,
        generated_at: Utc::now().to_rfc3339(),
        source: "live".into(),
        status: "ready".into(),
    };
    runtime
        .thos
        .phase_steps
        .insert(task_id, (std::time::Instant::now(), result.clone()));
    runtime.persist_resume_state_after_live_read(&user, "info");
    Ok(result)
}

/// Translates one course-score failure into a credential-free reason code.
///
/// Session-level failures are reported through [`course_score_reason`]'s own
/// transport arm, so both the local-argument and the transport errors land on
/// the same small set of codes.
fn course_score_reason(error: ThosError) -> &'static str {
    match error {
        ThosError::InvalidInput => "course_score_input",
        ThosError::Session => "course_score_auth_required",
        ThosError::Network => "course_score_network",
        ThosError::Route => "course_score_route",
        ThosError::Response => "course_score_response",
        ThosError::Http | ThosError::Business => "course_score_http",
    }
}

/// Translates one local course-score refusal into the same reason codes.
fn course_score_argument_reason(error: crate::course_score::CourseScoreError) -> &'static str {
    use crate::course_score::CourseScoreError;
    match error {
        CourseScoreError::InvalidInput => "course_score_input",
        CourseScoreError::NotAStudentId => "course_score_auth_required",
        CourseScoreError::Response => "course_score_response",
        CourseScoreError::Transport(error) => course_score_reason(error),
    }
}

/// Looks up one course result by the caller's course number.
///
/// The account's own student id is the service's other query parameter.  It is
/// read here from the proven identity and handed straight to the request body,
/// so it is never a caller argument, a result field, or a log field.
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
pub(super) async fn read_course_score(
    runtime: &mut CampusRuntime,
    course_id: &str,
) -> Result<ThosCourseScoreDto, String> {
    runtime.allow_live_operation()?;
    // The course number is the caller's own argument, so it is validated
    // before any session work: an invalid value must not cost a handoff, and
    // its free text must never reach the service.
    if let Err(error) = crate::course_score::course_id_for_request(course_id) {
        let reason = course_score_argument_reason(error);
        runtime.last_course_score_failure_code = Some(reason);
        return Err(runtime.record_business_failure("course_score", "course_score_lookup", reason));
    }
    let user = runtime.ensure_identity_user_for_live_read().await?;
    runtime.ensure_info_reader_session(&user).await?;
    if !runtime.service_session_is_proven(ServiceId::Identity)
        || !runtime.service_session_is_proven(ServiceId::Info)
        || runtime
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Info)
            .user
            .as_ref()
            != Some(&user)
    {
        return Err("课程成绩查询账号会话未确认，请重新登录".into());
    }
    // The student id the query needs comes from this bound account, never from
    // the caller.  When logged in via an English username alias, resolve the
    // authoritative numeric student id from the INFO profile first.
    let student_id = runtime.resolve_student_id_for_user(&user).await?;
    let info = runtime
        .info_adapter
        .as_ref()
        .ok_or("课程成绩查询缺少门户会话")?;
    let transport = runtime.identity.transport().clone();
    if !Arc::ptr_eq(info.transport().cookie_jar(), transport.cookie_jar()) {
        return Err("课程成绩查询账号会话未确认，请重新登录".into());
    }
    runtime.thos.bind(&user, &transport);
    let webvpn_base_url = info.config().webvpn_base_url.clone();
    let client = ThosClient::new(&webvpn_base_url, transport.clone())
        .map_err(|error| error.message().to_owned())?;

    // Helper: roam ROAM_ID, refreshing the INFO session once if roaming fails.
    async fn re_roam_thos(runtime: &mut CampusRuntime, user: &UserIdentity) -> Result<(), String> {
        let first_roam = if let Some(info) = runtime.info_adapter.as_ref() {
            info.additional_roaming(crate::thos::ROAM_ID).await.is_ok()
        } else {
            false
        };
        if first_roam {
            return Ok(());
        }
        runtime.invalidate_service_session(ServiceId::Info);
        runtime.ensure_info_reader_session(user).await?;
        let info = runtime
            .info_adapter
            .as_ref()
            .ok_or("课程成绩查询缺少门户会话")?;
        info.additional_roaming(crate::thos::ROAM_ID)
            .await
            .map_err(|_| "网上服务大厅会话续接未确认，请重新建立登录会话".to_owned())?;
        Ok(())
    }

    match client.counts().await {
        Ok(_) => {}
        Err(ThosError::Session) => {
            runtime.thos.handoff_attempted = true;
            re_roam_thos(runtime, &user).await?;
            client
                .counts()
                .await
                .map_err(|error| error.message().to_owned())?;
        }
        Err(error) => return Err(error.message().into()),
    }

    let score = match client.course_score(course_id, &student_id).await {
        Ok(score) => score,
        Err(ThosError::Session) => {
            runtime.thos.handoff_attempted = true;
            re_roam_thos(runtime, &user).await?;
            match client.course_score(course_id, &student_id).await {
                Ok(score) => score,
                Err(error) => {
                    let reason = course_score_reason(error);
                    runtime.last_course_score_failure_code = Some(reason);
                    return Err(runtime.record_business_failure(
                        "course_score",
                        "course_score_lookup",
                        reason,
                    ));
                }
            }
        }
        Err(error) => {
            let reason = course_score_reason(error);
            runtime.last_course_score_failure_code = Some(reason);
            return Err(runtime.record_business_failure(
                "course_score",
                "course_score_lookup",
                reason,
            ));
        }
    };
    runtime.allow_live_operation()?;
    runtime.last_course_score_failure_code = None;
    runtime.persist_resume_state_after_live_read(&user, "info");
    Ok(ThosCourseScoreDto {
        name: score.name().to_owned(),
        credit: score.credit(),
        grade: score.grade().to_owned(),
        empty: score.is_empty(),
        generated_at: Utc::now().to_rfc3339(),
        source: "live".into(),
        status: "ready".into(),
    })
}

async fn ensure_thos_client(runtime: &mut CampusRuntime) -> Result<(UserIdentity, ThosClient), Error> {
    let user = runtime
        .coordinator
        .registry()
        .snapshot_for(ServiceId::Identity)
        .user
        .filter(|_| runtime.service_session_is_proven(ServiceId::Identity))
        .ok_or_else(|| service_hall_error(ErrorCode::SessionExpired))?;
    runtime
        .ensure_info_reader_session(&user)
        .await
        .map_err(|_| {
            service_hall_error(if runtime.has_pending_service_second_factor_for(None) {
                ErrorCode::InteractionRequired
            } else {
                ErrorCode::SessionExpired
            })
        })?;
    let info = runtime
        .info_adapter
        .as_ref()
        .ok_or_else(|| service_hall_error(ErrorCode::SessionExpired))?;
    let transport = runtime.identity.transport().clone();
    if !Arc::ptr_eq(info.transport().cookie_jar(), transport.cookie_jar()) {
        return Err(service_hall_error(ErrorCode::ContextMismatch));
    }
    runtime.thos.bind(&user, &transport);
    let webvpn_base_url = info.config().webvpn_base_url.clone();
    let client = ThosClient::new(&webvpn_base_url, transport).map_err(map_thos_error)?;
    Ok((user, client))
}

async fn re_roam_thos_session(runtime: &mut CampusRuntime, user: &UserIdentity) -> Result<(), Error> {
    let first_roam = if let Some(info) = runtime.info_adapter.as_ref() {
        info.additional_roaming(crate::thos::ROAM_ID).await.is_ok()
    } else {
        false
    };
    if first_roam {
        return Ok(());
    }
    runtime.invalidate_service_session(ServiceId::Info);
    runtime
        .ensure_info_reader_session(user)
        .await
        .map_err(|_| service_hall_error(ErrorCode::SessionExpired))?;
    let info = runtime
        .info_adapter
        .as_ref()
        .ok_or_else(|| service_hall_error(ErrorCode::SessionExpired))?;
    info.additional_roaming(crate::thos::ROAM_ID)
        .await
        .map_err(|_| service_hall_error(ErrorCode::SessionExpired))?;
    Ok(())
}

async fn run_thos_op<T, F, Fut>(
    runtime: &mut CampusRuntime,
    invalidate_on_success: bool,
    op: F,
) -> Result<T, Error>
where
    F: Fn(ThosClient) -> Fut,
    Fut: std::future::Future<Output = Result<T, ThosError>>,
{
    runtime
        .allow_live_operation()
        .map_err(|_| service_hall_error(ErrorCode::ContextMismatch))?;
    let (user, client) = ensure_thos_client(runtime).await?;
    let result = match op(client.clone()).await {
        Ok(value) => value,
        Err(ThosError::Session) => {
            runtime.thos.handoff_attempted = true;
            re_roam_thos_session(runtime, &user).await?;
            op(client).await.map_err(map_thos_error)?
        }
        Err(error) => return Err(map_thos_error(error)),
    };
    if invalidate_on_success {
        runtime.thos.invalidate_snapshot();
        runtime.local_read_hub.invalidate_thos_snapshots();
    }
    runtime.persist_resume_state_after_live_read(&user, "info");
    Ok(result)
}

pub(super) async fn task_history(
    runtime: &mut CampusRuntime,
    proc_inst_id: String,
) -> Result<ThosTaskHistoryDto, Error> {
    run_thos_op(runtime, false, move |client| {
        let id = proc_inst_id.clone();
        async move { client.task_history(&id).await }
    })
    .await
}

pub(super) async fn collected_services(
    runtime: &mut CampusRuntime,
) -> Result<ThosCollectedServicesDto, Error> {
    run_thos_op(runtime, false, |client| async move {
        client.collected_services().await
    })
    .await
}

pub(super) async fn filter_metadata(
    runtime: &mut CampusRuntime,
) -> Result<ThosFilterMetadataDto, Error> {
    run_thos_op(runtime, false, |client| async move {
        client.filter_metadata().await
    })
    .await
}

pub(super) async fn service_reminder(
    runtime: &mut CampusRuntime,
    service_id: String,
) -> Result<ThosServiceReminderDto, Error> {
    run_thos_op(runtime, false, move |client| {
        let id = service_id.clone();
        async move { client.service_reminder(&id).await }
    })
    .await
}

pub(super) async fn set_service_collected(
    runtime: &mut CampusRuntime,
    service_id: String,
    collected: bool,
) -> Result<(), Error> {
    run_thos_op(runtime, true, move |client| {
        let id = service_id.clone();
        async move { client.set_service_collected(&id, collected).await }
    })
    .await
}

pub(super) async fn abort_task(
    runtime: &mut CampusRuntime,
    proc_inst_id: String,
) -> Result<(), Error> {
    run_thos_op(runtime, true, move |client| {
        let id = proc_inst_id.clone();
        async move { client.abort_task(&id).await }
    })
    .await
}

pub(super) async fn delete_draft(
    runtime: &mut CampusRuntime,
    proc_inst_id: String,
) -> Result<(), Error> {
    run_thos_op(runtime, true, move |client| {
        let id = proc_inst_id.clone();
        async move { client.delete_draft(&id).await }
    })
    .await
}

pub(super) async fn mark_unread_read(
    runtime: &mut CampusRuntime,
    proc_inst_id: String,
    workitem_id: String,
) -> Result<(), Error> {
    run_thos_op(runtime, true, move |client| {
        let pid = proc_inst_id.clone();
        let wid = workitem_id.clone();
        async move { client.mark_unread_read(&pid, &wid).await }
    })
    .await
}

pub(super) async fn mark_all_unread_read(runtime: &mut CampusRuntime) -> Result<(), Error> {
    run_thos_op(runtime, true, |client| async move {
        client.mark_all_unread_read().await
    })
    .await
}

pub(super) async fn submit_service_comment(
    runtime: &mut CampusRuntime,
    service_id: String,
    proc_inst_id: String,
    score: u32,
    content: String,
) -> Result<(), Error> {
    run_thos_op(runtime, true, move |client| {
        let sid = service_id.clone();
        let pid = proc_inst_id.clone();
        let body = content.clone();
        async move { client.submit_service_comment(&sid, &pid, score, &body).await }
    })
    .await
}
