//! Lock-free, instance-scoped local cache reader and shared opaque-reference
//! state for `CampusRuntime`, `Client`, and `ClientHandle`.
//!
//! Architectural invariant:
//! - Every `ReadPolicy::CacheOnly` read, every fresh `ReadPolicy::PreferFreshCache`
//!   cache hit, and every pure-local metadata read (`load_experience_preferences`,
//!   `get_cache_ttl_config`) MUST execute through [`LocalReadHub`] WITHOUT
//!   acquiring `ClientHandle`'s async `inner: Mutex<SdkClient>`.
//! - Every lock-free read enforces the exact same account scope, academic stage
//!   proof, `SessionLease` validity, schema/TTL freshness, and opaque-reference
//!   generation checks as the locked runtime path.
//! - Lock order invariant (strict, never nested, never held across `.await`):
//!   `ClientHandle.inner` -> `LocalReadHub.ctx` -> `LocalReadHub.shared` -> `ClientHandle.refs`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, NaiveDate, Utc};

use super::*;
use crate::api::schedule::ScheduleWorkspaceDto;
use crate::api::thos::ThosServicesDto;
use crate::error::{Error, ErrorCode, Service};
use crate::read::{ReadResult, ReadSource};
use crate::service_hall::PendingTasks;

/// Failure returned by a lock-free local cache read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LocalReadFailure {
    /// No usable cached payload exists (or the account context is signed out).
    CacheMiss,
    /// The persisted session lease was revoked or replaced by another window.
    SessionRevoked,
    /// The cached payload or local side-effect table failed strict validation.
    InvalidData(&'static str),
}

impl LocalReadFailure {
    pub(crate) fn into_sdk_error(self, service: Service) -> Error {
        match self {
            Self::CacheMiss => Error::new(service, ErrorCode::CacheMiss),
            Self::SessionRevoked => Error::new(Service::Auth(crate::auth::AuthDomain::Identity), ErrorCode::SessionExpired),
            Self::InvalidData(_) => Error::new(service, ErrorCode::InvalidResponse),
        }
    }
}

/// Snapshot of runtime-owned local cache configuration synced into each
/// `CampusRuntime` instance's [`LocalReadHub`].
#[derive(Debug, Clone)]
pub(crate) struct LocalReadContext {
    pub(crate) cache_path: PathBuf,
    pub(crate) sync_dir: Option<PathBuf>,
    pub(crate) username: Option<String>,
    pub(crate) stage: AcademicStage,
    pub(crate) stage_auto_detection: bool,
    pub(crate) stage_context_available: bool,
    pub(crate) semester: String,
    pub(crate) semester_config: String,
    pub(crate) cache_ttl_config: CacheTtlConfig,
    pub(crate) persist_sessions: bool,
    pub(crate) recovery_lease: Option<crate::session_persistence::SessionLease>,
    pub(crate) info_news_favorite_write_epoch: Option<(String, DateTime<Utc>)>,
    pub(crate) cache_source: ReadSource,
    pub(crate) instance_id: uuid::Uuid,
}

impl Default for LocalReadContext {
    fn default() -> Self {
        Self {
            cache_path: PathBuf::new(),
            sync_dir: None,
            username: None,
            stage: AcademicStage::Undergraduate,
            stage_auto_detection: true,
            stage_context_available: false,
            semester: AUTO_SEMESTER.to_owned(),
            semester_config: AUTO_SEMESTER.to_owned(),
            cache_ttl_config: CacheTtlConfig::default(),
            persist_sessions: false,
            recovery_lease: None,
            info_news_favorite_write_epoch: None,
            cache_source: ReadSource::PersistentCache,
            instance_id: uuid::Uuid::nil(),
        }
    }
}

/// Resolved, lease-validated local cache scope for one lock-free read.
#[derive(Debug, Clone)]
pub(crate) struct ValidatedLocalContext {
    pub(crate) cache_path: PathBuf,
    pub(crate) sync_dir: Option<PathBuf>,
    pub(crate) username: String,
    pub(crate) stage: AcademicStage,
    pub(crate) stage_context_available: bool,
    pub(crate) semester: String,
    pub(crate) semester_config: String,
    pub(crate) cache_ttl_config: CacheTtlConfig,
    pub(crate) info_news_favorite_write_epoch: Option<(String, DateTime<Utc>)>,
    pub(crate) cache_source: ReadSource,
    pub(crate) instance_id: uuid::Uuid,
}

impl ValidatedLocalContext {
    pub(crate) fn overview_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .overview_secs
            .or(self.cache_ttl_config.live_balance_secs)
            .map(Duration::from_secs)
            .unwrap_or(CAMPUS_OVERVIEW_CACHE_MAX_AGE)
    }

    pub(crate) fn schedule_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .schedule_secs
            .map(Duration::from_secs)
            .unwrap_or(SEMESTER_SCHEDULE_CACHE_MAX_AGE)
    }

    pub(crate) fn grades_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .grades_secs
            .map(Duration::from_secs)
            .unwrap_or(REGISTRAR_GRADES_CACHE_MAX_AGE)
    }

    pub(crate) fn exams_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .exams_secs
            .map(Duration::from_secs)
            .unwrap_or(REGISTRAR_EXAMS_CACHE_MAX_AGE)
    }

    pub(crate) fn courses_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .courses_secs
            .map(Duration::from_secs)
            .unwrap_or(LEARN_CACHE_MAX_AGE)
    }

    pub(crate) fn info_news_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .news_secs
            .or(self.cache_ttl_config.announcements_secs)
            .map(Duration::from_secs)
            .unwrap_or(INFO_NEWS_CACHE_MAX_AGE)
    }

    pub(crate) fn library_areas_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .library_areas_secs
            .or(self.cache_ttl_config.courses_secs)
            .map(Duration::from_secs)
            .unwrap_or(LIBRARY_AREA_CACHE_MAX_AGE)
    }

    pub(crate) fn classroom_buildings_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .classroom_buildings_secs
            .or(self.cache_ttl_config.courses_secs)
            .map(Duration::from_secs)
            .unwrap_or(CLASSROOM_BUILDING_CACHE_MAX_AGE)
    }

    pub(crate) fn electricity_remainder_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .electricity_remainder_secs
            .or(self.cache_ttl_config.live_balance_secs)
            .map(Duration::from_secs)
            .unwrap_or(ELECTRICITY_REMAINDER_CACHE_MAX_AGE)
    }

    pub(crate) fn campus_card_account_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .campus_card_account_secs
            .or(self.cache_ttl_config.live_balance_secs)
            .map(Duration::from_secs)
            .unwrap_or(CAMPUS_CARD_ACCOUNT_CACHE_MAX_AGE)
    }

    pub(crate) fn electricity_history_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .electricity_history_secs
            .or(self.cache_ttl_config.transactions_secs)
            .map(Duration::from_secs)
            .unwrap_or(ELECTRICITY_HISTORY_CACHE_MAX_AGE)
    }

    pub(crate) fn campus_card_transactions_cache_max_age(&self) -> Duration {
        self.cache_ttl_config
            .campus_card_transactions_secs
            .or(self.cache_ttl_config.transactions_secs)
            .map(Duration::from_secs)
            .unwrap_or(CAMPUS_CARD_TRANSACTION_CACHE_MAX_AGE)
    }
}

/// Shared opaque-reference generations and cache-derived directory tables shared
/// between locked `SdkClient`/`CampusRuntime` operations and lock-free
/// `ClientHandle` reads.
#[derive(Default)]
pub(crate) struct SharedRuntimeCaches {
    // Opaque reference generations & stability signatures
    pub(crate) news_filter_generation: u64,
    pub(crate) news_subscription_generation: u64,
    pub(crate) learn_course_generation: u64,
    pub(crate) learn_course_catalog_signature: Option<(String, Vec<String>)>,
    pub(crate) learn_homework_generation: u64,
    pub(crate) learn_file_generation: u64,
    pub(crate) service_hall_phase_generation: u64,
    pub(crate) library_directory_generation: u64,
    pub(crate) library_directory_signature: Option<Vec<u64>>,
    pub(crate) library_floor_generation: u64,
    pub(crate) library_section_generation: u64,
    pub(crate) library_reservation_generation: u64,
    pub(crate) classroom_generation: u64,
    pub(crate) classroom_directory_signature: Option<Vec<(String, u32)>>,

    // Runtime-side validation mirrors populated by BOTH locked and lock-free reads
    pub(crate) learn_course_ids: Vec<String>,
    pub(crate) classroom_cached_directory: Option<Vec<ClassroomBuildingCacheRecord>>,
    pub(crate) library_root_ids: HashSet<u64>,
    pub(crate) library_section_ids: HashSet<u64>,
    pub(crate) info_news_links: HashMap<String, String>,
    pub(crate) info_news_link_owner: Option<String>,
    pub(crate) info_news_link_generation: u64,
    pub(crate) semester_schedule_snapshot: Option<SemesterScheduleSnapshot>,

    // Short-lived in-memory THOS snapshots bound to the active account
    pub(crate) thos_pending_snapshot: Option<(String, Instant, ReadResult<PendingTasks>)>,
    pub(crate) thos_services_snapshot: Option<(String, Instant, ThosServicesDto)>,
}

/// Per-instance lock-free hub cloned between `CampusRuntime`, `SdkClient`, and
/// `ClientHandle`.
pub(crate) struct LocalReadHub {
    pub(crate) ctx: RwLock<LocalReadContext>,
    pub(crate) shared: RwLock<SharedRuntimeCaches>,
}

impl Default for LocalReadHub {
    fn default() -> Self {
        Self {
            ctx: RwLock::new(LocalReadContext::default()),
            shared: RwLock::new(SharedRuntimeCaches::default()),
        }
    }
}

impl LocalReadHub {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn bind_client_metadata(&self, instance_id: uuid::Uuid, cache_source: ReadSource) {
        let mut guard = self.ctx.write().unwrap_or_else(|e| e.into_inner());
        guard.instance_id = instance_id;
        guard.cache_source = cache_source;
    }

    pub(crate) fn sync_context(&self, update: impl FnOnce(&mut LocalReadContext)) {
        let mut guard = self.ctx.write().unwrap_or_else(|e| e.into_inner());
        update(&mut guard);
    }

    pub(crate) fn ttl_config(&self) -> CacheTtlConfig {
        self.ctx
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .cache_ttl_config
            .clone()
    }

    pub(crate) fn instance_id(&self) -> uuid::Uuid {
        self.ctx
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .instance_id
    }

    #[cfg(test)]
    pub(crate) fn cache_path_for_test(&self) -> PathBuf {
        self.ctx
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .cache_path
            .clone()
    }

    pub(crate) fn cache_source(&self) -> ReadSource {
        self.ctx
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .cache_source
    }

    /// Invalidates all auth-bound opaque generations and in-memory mirrors on
    /// logout, account switch, or session reset.
    pub(crate) fn invalidate_auth_bound_state(&self, clear_username: bool) {
        if clear_username {
            let mut ctx = self.ctx.write().unwrap_or_else(|e| e.into_inner());
            ctx.username = None;
            ctx.info_news_favorite_write_epoch = None;
        }
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.learn_course_generation = s.learn_course_generation.wrapping_add(1);
        s.learn_course_catalog_signature = None;
        s.learn_homework_generation = s.learn_homework_generation.wrapping_add(1);
        s.learn_file_generation = s.learn_file_generation.wrapping_add(1);
        s.service_hall_phase_generation = s.service_hall_phase_generation.wrapping_add(1);
        s.library_directory_generation = s.library_directory_generation.wrapping_add(1);
        s.library_directory_signature = None;
        s.library_floor_generation = s.library_floor_generation.wrapping_add(1);
        s.library_section_generation = s.library_section_generation.wrapping_add(1);
        s.library_reservation_generation = s.library_reservation_generation.wrapping_add(1);
        s.classroom_generation = s.classroom_generation.wrapping_add(1);
        s.classroom_directory_signature = None;
        s.learn_course_ids.clear();
        s.classroom_cached_directory = None;
        s.library_root_ids.clear();
        s.library_section_ids.clear();
        s.info_news_links.clear();
        s.info_news_link_owner = None;
        s.info_news_link_generation = s.info_news_link_generation.wrapping_add(1);
        s.semester_schedule_snapshot = None;
        s.thos_pending_snapshot = None;
        s.thos_services_snapshot = None;
    }

    pub(crate) fn clear_cached_snapshots_only(&self) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.semester_schedule_snapshot = None;
        s.thos_pending_snapshot = None;
        s.thos_services_snapshot = None;
    }

    /// Validates the session lease and returns the current account-bound local
    /// cache context without locking `ClientHandle.inner`.
    pub(crate) fn validated_context(&self) -> Result<ValidatedLocalContext, LocalReadFailure> {
        let snap = self.ctx.read().unwrap_or_else(|e| e.into_inner()).clone();
        if snap.persist_sessions
            && snap
                .recovery_lease
                .as_ref()
                .is_some_and(|lease| lease.check_current().is_ok_and(|current| !current))
        {
            return Err(LocalReadFailure::SessionRevoked);
        }
        let Some(username) = snap
            .username
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
        else {
            return Err(LocalReadFailure::CacheMiss);
        };
        if snap.cache_path.as_os_str().is_empty() {
            return Err(LocalReadFailure::CacheMiss);
        }
        let mut stage = snap.stage;
        let mut stage_context_available = snap.stage_context_available;
        if snap.stage_auto_detection && !stage_context_available {
            if let Some(inferred) = registrar_auth::academic_stage_from_student_id(&username) {
                stage = inferred;
                stage_context_available = true;
            }
        }
        Ok(ValidatedLocalContext {
            cache_path: snap.cache_path,
            sync_dir: snap.sync_dir,
            username,
            stage,
            stage_context_available,
            semester: snap.semester,
            semester_config: snap.semester_config,
            cache_ttl_config: snap.cache_ttl_config,
            info_news_favorite_write_epoch: snap.info_news_favorite_write_epoch,
            cache_source: snap.cache_source,
            instance_id: snap.instance_id,
        })
    }

    /// Records the Learn course catalog signature and returns the authoritative
    /// `course_generation` (stable when the catalog has not changed).
    pub(crate) fn record_learn_catalog(
        &self,
        semester: String,
        course_ids: Vec<String>,
    ) -> u64 {
        let signature = (semester, course_ids.clone());
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        let changed = s.learn_course_generation == 0
            || s.learn_course_catalog_signature.as_ref() != Some(&signature);
        let generation = if changed {
            s.learn_course_generation.wrapping_add(1)
        } else {
            s.learn_course_generation
        };
        if changed {
            s.learn_course_generation = generation;
            s.learn_course_catalog_signature = Some(signature);
            s.learn_homework_generation = s.learn_homework_generation.wrapping_add(1);
            s.learn_file_generation = s.learn_file_generation.wrapping_add(1);
        }
        s.learn_course_ids = course_ids;
        generation
    }

    /// Records the verified library directory areas and returns the authoritative
    /// `library_directory_generation` (stable when root area IDs are unchanged).
    pub(crate) fn record_library_directory(
        &self,
        areas: &[crate::library_read::LibraryAreaDto],
    ) -> u64 {
        fn collect_section_ids(
            areas: &[crate::library_read::LibraryAreaDto],
            ids: &mut HashSet<u64>,
        ) {
            for area in areas {
                if area.id > 0 {
                    ids.insert(area.id);
                }
                collect_section_ids(&area.child_areas, ids);
            }
        }
        let signature: Vec<u64> = areas.iter().map(|a| a.id).collect();
        let root_ids: HashSet<u64> = areas
            .iter()
            .filter(|a| a.id > 0)
            .map(|a| a.id)
            .collect();
        let mut section_ids = HashSet::new();
        collect_section_ids(areas, &mut section_ids);

        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        let changed = s.library_directory_generation == 0
            || s.library_directory_signature.as_ref() != Some(&signature);
        let generation = if changed {
            s.library_directory_generation.wrapping_add(1)
        } else {
            s.library_directory_generation
        };
        if changed {
            s.library_directory_generation = generation;
            s.library_directory_signature = Some(signature);
            s.library_floor_generation = s.library_floor_generation.wrapping_add(1);
            s.library_section_generation = s.library_section_generation.wrapping_add(1);
        }
        s.library_root_ids = root_ids;
        s.library_section_ids = section_ids;
        generation
    }

    /// Records the cached classroom building directory and returns the
    /// authoritative `classroom_generation` (stable when building list matches).
    pub(crate) fn record_classroom_generation(
        &self,
        signature: Vec<(String, u32)>,
    ) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        let changed = s.classroom_generation == 0
            || s.classroom_directory_signature.as_ref() != Some(&signature);
        let generation = if changed {
            s.classroom_generation.wrapping_add(1)
        } else {
            s.classroom_generation
        };
        if changed {
            s.classroom_generation = generation;
            s.classroom_directory_signature = Some(signature);
        }
        generation
    }

    pub(crate) fn record_classroom_directory(
        &self,
        buildings: &[ClassroomBuildingCacheRecord],
    ) -> u64 {
        let signature: Vec<(String, u32)> = buildings
            .iter()
            .map(|b| (b.name.clone(), b.week_number))
            .collect();
        let generation = self.record_classroom_generation(signature);
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.classroom_cached_directory = Some(buildings.to_vec());
        generation
    }

    /// Registers article ID -> URL mappings with the exact same conflict,
    /// capacity, owner, and remap semantics as `CampusRuntime::remember_info_news_link_pairs`.
    pub(crate) fn remember_info_news_link_pairs(
        &self,
        pairs: impl Iterator<Item = (String, String)>,
        user: Option<String>,
    ) -> Result<u64, &'static str> {
        let mut links = HashMap::new();
        for (id, link) in pairs {
            if links
                .insert(id, link.clone())
                .is_some_and(|previous| previous != link)
            {
                self.invalidate_info_news_links();
                return Err("info_news_link_conflict");
            }
        }
        if links.len() > 512 {
            self.invalidate_info_news_links();
            return Err("info_news_link_limit");
        }
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        let owner_changed = s.info_news_link_owner != user;
        let capacity_reached = s.info_news_links.len() + links.len() > 512;
        let remapped = links
            .iter()
            .any(|(id, link)| s.info_news_links.get(id).is_some_and(|old| old != link));
        if owner_changed || capacity_reached || remapped {
            s.info_news_links.clear();
            s.info_news_link_generation = s.info_news_link_generation.wrapping_add(1);
        }
        s.info_news_link_owner = user;
        s.info_news_links.extend(links);
        Ok(s.info_news_link_generation)
    }

    pub(crate) fn invalidate_info_news_links(&self) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.info_news_links.clear();
        s.info_news_link_owner = None;
        s.info_news_link_generation = s.info_news_link_generation.wrapping_add(1);
    }

    pub(crate) fn info_news_link_generation(&self) -> u64 {
        self.shared
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .info_news_link_generation
    }

    pub(crate) fn record_thos_pending(&self, owner: &str, result: ReadResult<PendingTasks>) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.thos_pending_snapshot = Some((owner.to_owned(), Instant::now(), result));
    }

    pub(crate) fn record_thos_services(&self, owner: &str, dto: ThosServicesDto) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.thos_services_snapshot = Some((owner.to_owned(), Instant::now(), dto));
    }

    pub(crate) fn invalidate_thos_snapshots(&self) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.thos_pending_snapshot = None;
        s.thos_services_snapshot = None;
    }

    pub(crate) fn record_semester_schedule_snapshot(&self, snapshot: Option<SemesterScheduleSnapshot>) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.semester_schedule_snapshot = snapshot;
    }

    // Shared generation accessors used by both SdkClient (locked) and
    // ClientHandle (lock-free) so opaque references stay 100% consistent.

    pub(crate) fn learn_course_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).learn_course_generation
    }

    pub(crate) fn learn_homework_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).learn_homework_generation
    }

    pub(crate) fn ensure_learn_homework_generation(&self) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        if s.learn_homework_generation == 0 {
            s.learn_homework_generation = 1;
        }
        s.learn_homework_generation
    }

    pub(crate) fn learn_file_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).learn_file_generation
    }

    pub(crate) fn ensure_learn_file_generation(&self) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        if s.learn_file_generation == 0 {
            s.learn_file_generation = 1;
        }
        s.learn_file_generation
    }

    pub(crate) fn invalidate_learn_generations(&self) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.learn_course_generation = s.learn_course_generation.wrapping_add(1);
        s.learn_course_catalog_signature = None;
        s.learn_homework_generation = s.learn_homework_generation.wrapping_add(1);
        s.learn_file_generation = s.learn_file_generation.wrapping_add(1);
        s.learn_course_ids.clear();
    }

    pub(crate) fn has_learn_course_id(&self, course_id: &str) -> bool {
        self.shared
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .learn_course_ids
            .iter()
            .any(|id| id == course_id)
    }

    pub(crate) fn record_learn_course_ids(&self, ids: Vec<String>) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.learn_course_ids = ids;
    }

    pub(crate) fn library_directory_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).library_directory_generation
    }

    pub(crate) fn library_floor_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).library_floor_generation
    }

    pub(crate) fn library_section_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).library_section_generation
    }

    pub(crate) fn library_reservation_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).library_reservation_generation
    }

    pub(crate) fn bump_library_floor_and_section_generations(&self) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.library_floor_generation = s.library_floor_generation.wrapping_add(1);
        s.library_section_generation = s.library_section_generation.wrapping_add(1);
        s.library_floor_generation
    }

    pub(crate) fn bump_library_section_generation(&self) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.library_section_generation = s.library_section_generation.wrapping_add(1);
        s.library_section_generation
    }

    pub(crate) fn bump_library_reservation_generation(&self) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.library_reservation_generation = s.library_reservation_generation.wrapping_add(1);
        s.library_reservation_generation
    }

    pub(crate) fn invalidate_library_generations(&self) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.library_directory_generation = s.library_directory_generation.wrapping_add(1);
        s.library_directory_signature = None;
        s.library_floor_generation = s.library_floor_generation.wrapping_add(1);
        s.library_section_generation = s.library_section_generation.wrapping_add(1);
        s.library_reservation_generation = s.library_reservation_generation.wrapping_add(1);
        s.library_root_ids.clear();
        s.library_section_ids.clear();
    }

    pub(crate) fn has_library_root_id(&self, id: u64) -> bool {
        self.shared
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .library_root_ids
            .contains(&id)
    }

    pub(crate) fn classroom_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).classroom_generation
    }

    pub(crate) fn invalidate_classroom_generations(&self) {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.classroom_generation = s.classroom_generation.wrapping_add(1);
        s.classroom_directory_signature = None;
        s.classroom_cached_directory = None;
    }

    pub(crate) fn classroom_cached_directory(&self) -> Option<Vec<ClassroomBuildingCacheRecord>> {
        self.shared
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .classroom_cached_directory
            .clone()
    }

    pub(crate) fn news_filter_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).news_filter_generation
    }

    pub(crate) fn bump_news_filter_generation(&self) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.news_filter_generation = s.news_filter_generation.wrapping_add(1);
        s.news_filter_generation
    }

    pub(crate) fn news_subscription_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).news_subscription_generation
    }

    pub(crate) fn bump_news_subscription_generation(&self) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.news_subscription_generation = s.news_subscription_generation.wrapping_add(1);
        s.news_subscription_generation
    }

    pub(crate) fn service_hall_phase_generation(&self) -> u64 {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).service_hall_phase_generation
    }

    pub(crate) fn bump_service_hall_phase_generation(&self) -> u64 {
        let mut s = self.shared.write().unwrap_or_else(|e| e.into_inner());
        s.service_hall_phase_generation = s.service_hall_phase_generation.wrapping_add(1);
        s.service_hall_phase_generation
    }

    pub(crate) fn info_news_link_for(&self, owner: &str, article_id: &str) -> Option<String> {
        let s = self.shared.read().unwrap_or_else(|e| e.into_inner());
        (s.info_news_link_owner.as_deref() == Some(owner))
            .then(|| s.info_news_links.get(article_id).cloned())
            .flatten()
    }

    pub(crate) fn info_news_link_owner(&self) -> Option<String> {
        self.shared.read().unwrap_or_else(|e| e.into_inner()).info_news_link_owner.clone()
    }

    pub(crate) fn info_news_link_snapshot_is_current(
        &self,
        generation: u64,
        current_user: Option<&str>,
    ) -> bool {
        let (owner_matches, has_owner, current_gen) = {
            let s = self.shared.read().unwrap_or_else(|e| e.into_inner());
            let owner_matches = current_user
                .is_some_and(|u| s.info_news_link_owner.as_deref() == Some(u));
            (owner_matches, s.info_news_link_owner.is_some(), s.info_news_link_generation)
        };
        if !owner_matches && has_owner {
            self.invalidate_info_news_links();
            return false;
        }
        generation == current_gen && owner_matches && has_owner
    }

    pub(crate) fn info_news_article_reference_is_current(
        &self,
        generation: u64,
        article_id: &str,
    ) -> bool {
        let s = self.shared.read().unwrap_or_else(|e| e.into_inner());
        generation == s.info_news_link_generation
            && !article_id.is_empty()
            && s.info_news_link_owner.is_some()
            && s.info_news_links.contains_key(article_id)
    }

    // -----------------------------------------------------------------------
    // Lock-free local readers (NEVER touch ClientHandle.inner)
    // -----------------------------------------------------------------------

    pub(crate) fn load_experience_preferences(
        &self,
    ) -> Result<crate::api::experience::ExperiencePreferencesDto, Error> {
        let ctx = match self.validated_context() {
            Ok(ctx) => ctx,
            Err(LocalReadFailure::SessionRevoked) => {
                return Err(Error::new(Service::Auth(crate::auth::AuthDomain::Identity), ErrorCode::SessionExpired));
            }
            Err(_) => {
                return Err(Error::new(Service::Auth(crate::auth::AuthDomain::Identity), ErrorCode::SessionRequired));
            }
        };
        let key = serde_json::to_string(&("experience-v1", ctx.username.trim()))
            .unwrap_or_else(|_| "experience-v1".to_owned());
        let cache = JsonFileCache::<crate::api::experience::ExperiencePreferencesPayload>::new(
            account_cache_path(&ctx.cache_path, &key),
            1,
            "experience-v1",
        );
        match cache
            .read()
            .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?
        {
            None => Ok(crate::api::experience::ExperiencePreferencesDto::default()),
            Some(envelope) => {
                if envelope.payload.account_scope != cache_account_scope(&ctx.username) {
                    return Err(Error::new(Service::Local, ErrorCode::InvalidResponse));
                }
                envelope
                    .payload
                    .preferences
                    .validate()
                    .map_err(|_| Error::new(Service::Local, ErrorCode::InvalidResponse))?;
                Ok(envelope.payload.preferences)
            }
        }
    }

    pub(crate) fn read_overview_day(
        &self,
        date: NaiveDate,
        require_fresh: bool,
    ) -> Result<Option<(CampusOverviewFacadeDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let configured_overview_semester =
            if !ctx.semester.trim().is_empty() && ctx.semester != AUTO_SEMESTER {
                ctx.semester.clone()
            } else if !ctx.semester_config.trim().is_empty() {
                ctx.semester_config.trim().to_owned()
            } else {
                AUTO_SEMESTER.to_owned()
            };
        let overview_cache = JsonFileCache::<CampusOverviewCachePayload>::new(
            overview_cache_path_for_account_stage(&ctx.cache_path, &ctx.username, ctx.stage),
            CAMPUS_OVERVIEW_CACHE_SCHEMA_VERSION,
            CAMPUS_OVERVIEW_CACHE_SERVICE,
        );
        let now = SystemTime::now();
        let dto = read_account_bound_overview_cache(
            &overview_cache,
            &ctx.username,
            ctx.stage,
            date,
            &configured_overview_semester,
            now,
            ctx.overview_cache_max_age(),
        );
        let resolved = if dto.source == "cache" && matches!(dto.status.as_str(), "ready" | "stale")
        {
            Some(dto)
        } else {
            synthesize_cross_day_overview_from_cache(
                &ctx.cache_path,
                &overview_cache,
                &ctx.username,
                ctx.stage,
                date,
                &configured_overview_semester,
                now,
                None,
            )
        };
        let Some(dto) = resolved else {
            return Ok(None);
        };
        if require_fresh && dto.status != "ready" {
            return Ok(None);
        }
        Ok(Some((dto, ctx.cache_source)))
    }

    pub(crate) fn read_campus_card_account(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(CampusCardAccountResultDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let cache = JsonFileCache::<CampusCardAccountCachePayload>::new(
            campus_card_account_cache_path(&ctx.cache_path, &ctx.username),
            CAMPUS_CARD_ACCOUNT_CACHE_SCHEMA_VERSION,
            CAMPUS_CARD_ACCOUNT_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        if !campus_card_account_cache_payload_is_valid(&envelope.payload, &ctx.username)
            || !campus_card_account_cache_is_usable(&envelope.payload.generated_at)
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(
            &envelope.payload.generated_at,
            ctx.campus_card_account_cache_max_age(),
        );
        if require_fresh && !fresh {
            return Ok(None);
        }
        let dto = map_campus_card_account_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            None,
        );
        Ok(Some((dto, ctx.cache_source)))
    }

    pub(crate) fn read_electricity_remainder(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(ElectricityRemainderResultDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let cache = JsonFileCache::<ElectricityRemainderCachePayload>::new(
            electricity_remainder_cache_path(&ctx.cache_path, &ctx.username),
            ELECTRICITY_REMAINDER_CACHE_SCHEMA_VERSION,
            ELECTRICITY_REMAINDER_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        if !electricity_remainder_cache_payload_is_valid(&envelope.payload, &ctx.username)
            || !electricity_remainder_cache_is_usable(&envelope.payload.generated_at)
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(
            &envelope.payload.generated_at,
            ctx.electricity_remainder_cache_max_age(),
        );
        if require_fresh && !fresh {
            return Ok(None);
        }
        let dto = map_electricity_remainder_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            None,
        );
        Ok(Some((dto, ctx.cache_source)))
    }

    pub(crate) fn read_electricity_payment_history(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(ElectricityPaymentHistoryResultDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let cache = JsonFileCache::<ElectricityPaymentHistoryCachePayload>::new(
            electricity_history_cache_path(&ctx.cache_path, &ctx.username),
            ELECTRICITY_HISTORY_CACHE_SCHEMA_VERSION,
            ELECTRICITY_HISTORY_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        if !electricity_history_cache_payload_is_valid(&envelope.payload, &ctx.username)
            || !electricity_history_cache_is_usable(&envelope.payload.generated_at)
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(
            &envelope.payload.generated_at,
            ctx.electricity_history_cache_max_age(),
        );
        if require_fresh && !fresh {
            return Ok(None);
        }
        let dto = map_electricity_history_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            None,
        );
        Ok(Some((dto, ctx.cache_source)))
    }

    pub(crate) fn read_campus_card_transactions(
        &self,
        start_date: &str,
        end_date: &str,
        transaction_type_wire: &str,
        require_fresh: bool,
    ) -> Result<Option<(CampusCardTransactionsResultDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let Ok(transaction_type) = parse_campus_card_transaction_type(transaction_type_wire) else {
            return Ok(None);
        };
        let Ok(initial_query) = CampusCardTransactionQuery::new(
            start_date,
            end_date,
            transaction_type,
            50,
            0,
        ) else {
            return Ok(None);
        };
        let normalized_start = initial_query.start_date().as_str();
        let normalized_end = initial_query.end_date().as_str();
        let normalized_type = campus_card_transaction_type_name(transaction_type);
        let cache = JsonFileCache::<CampusCardTransactionCachePayload>::new(
            campus_card_transaction_cache_path(
                &ctx.cache_path,
                &ctx.username,
                normalized_start,
                normalized_end,
                normalized_type,
            ),
            CAMPUS_CARD_TRANSACTION_CACHE_SCHEMA_VERSION,
            CAMPUS_CARD_TRANSACTION_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        if !campus_card_transaction_cache_payload_is_valid(
            &envelope.payload,
            &ctx.username,
            normalized_start,
            normalized_end,
            transaction_type,
        ) || !campus_card_transaction_cache_is_usable(&envelope.payload.generated_at)
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(
            &envelope.payload.generated_at,
            ctx.campus_card_transactions_cache_max_age(),
        );
        if require_fresh && !fresh {
            return Ok(None);
        }
        let dto = map_campus_card_transactions_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            None,
        );
        Ok(Some((dto, ctx.cache_source)))
    }

    pub(crate) fn read_classroom_buildings(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(ClassroomBuildingsResultDto, ReadSource, uuid::Uuid, u64)>, LocalReadFailure>
    {
        let ctx = self.validated_context()?;
        let cache = JsonFileCache::<ClassroomBuildingCachePayload>::new(
            classroom_building_cache_path(&ctx.cache_path, &ctx.username),
            CLASSROOM_BUILDING_CACHE_SCHEMA_VERSION,
            CLASSROOM_BUILDING_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        if !classroom_building_cache_payload_is_valid(&envelope.payload, &ctx.username)
            || !classroom_building_cache_is_usable(&envelope.payload.generated_at)
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(
            &envelope.payload.generated_at,
            ctx.classroom_buildings_cache_max_age(),
        );
        if require_fresh && !fresh {
            return Ok(None);
        }
        let generation = self.record_classroom_directory(&envelope.payload.buildings);
        let dto = map_classroom_building_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            None,
        );
        Ok(Some((dto, ctx.cache_source, ctx.instance_id, generation)))
    }

    pub(crate) fn read_library_area_tree(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(LibraryAreaTreeResultDto, ReadSource, uuid::Uuid, u64)>, LocalReadFailure>
    {
        let ctx = self.validated_context()?;
        let cache = JsonFileCache::<LibraryAreaTreeCachePayload>::new(
            library_area_cache_path(&ctx.cache_path, &ctx.username),
            LIBRARY_AREA_CACHE_SCHEMA_VERSION,
            LIBRARY_AREA_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        if !library_area_tree_cache_payload_is_valid(&envelope.payload, &ctx.username)
            || !library_area_cache_is_usable(&envelope.payload.generated_at)
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(
            &envelope.payload.generated_at,
            ctx.library_areas_cache_max_age(),
        );
        if require_fresh && !fresh {
            return Ok(None);
        }
        let generation = self.record_library_directory(&envelope.payload.areas);
        let dto = map_library_area_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            None,
        );
        Ok(Some((dto, ctx.cache_source, ctx.instance_id, generation)))
    }

    pub(crate) fn read_info_news(
        &self,
        page: u32,
        page_size: u32,
        source_id: Option<&str>,
        channel_id: Option<&str>,
        require_fresh: bool,
    ) -> Result<Option<(InfoNewsPageDto, ReadSource, uuid::Uuid, u64)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let cache = JsonFileCache::<InfoNewsPageCachePayload>::new(
            info_news_cache_path(
                &ctx.cache_path,
                &ctx.username,
                "list",
                page,
                page_size,
                source_id,
                channel_id,
                "",
                None,
                false,
            ),
            INFO_NEWS_CACHE_SCHEMA_VERSION,
            INFO_NEWS_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        let still_current = ctx
            .info_news_favorite_write_epoch
            .as_ref()
            .is_none_or(|(owner, written_at)| {
                owner != &ctx.username || envelope.payload.generated_at >= *written_at
            });
        if !info_news_cache_payload_is_valid(
            &envelope.payload,
            &ctx.username,
            "list",
            page,
            page_size,
            source_id,
            channel_id,
            "",
            None,
            false,
        ) || !info_news_cache_is_usable(&envelope.payload.generated_at)
            || !still_current
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(
            &envelope.payload.generated_at,
            ctx.info_news_cache_max_age(),
        );
        if require_fresh && !fresh {
            return Ok(None);
        }
        let generation = self
            .remember_info_news_link_pairs(
                envelope
                    .payload
                    .items
                    .iter()
                    .map(|item| (item.id.clone(), item.link.clone())),
                Some(ctx.username.clone()),
            )
            .map_err(LocalReadFailure::InvalidData)?;
        let dto = map_info_news_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            None,
        );
        Ok(Some((dto, ctx.cache_source, ctx.instance_id, generation)))
    }

    pub(crate) fn read_learn_courses(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(LearnCourseListDto, ReadSource, uuid::Uuid)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        if !ctx.stage_context_available {
            return Ok(None);
        }
        let configured_semester = ctx.semester_config.trim();
        let mut resolved_semester = ctx.semester.clone();
        if resolved_semester == AUTO_SEMESTER {
            let semester_cache = JsonFileCache::<LearnSemesterCachePayload>::new(
                learn_semester_cache_path_for_account_stage(
                    &ctx.cache_path,
                    &ctx.username,
                    ctx.stage,
                ),
                LEARN_CACHE_SCHEMA_VERSION,
                LEARN_SEMESTER_CACHE_SERVICE,
            );
            if let Ok(Some(envelope)) = semester_cache.read() {
                let payload_matches = learn_semester_cache_payload_is_valid(
                    &envelope.payload,
                    &ctx.username,
                    ctx.stage,
                );
                let configured_available = configured_semester == AUTO_SEMESTER
                    || envelope
                        .payload
                        .available_semesters
                        .iter()
                        .any(|s| s == configured_semester);
                if payload_matches && configured_available {
                    resolved_semester = if configured_semester == AUTO_SEMESTER {
                        envelope.payload.semester.clone()
                    } else {
                        configured_semester.to_owned()
                    };
                }
            }
            if resolved_semester == AUTO_SEMESTER {
                if let Some(semester) = find_learn_course_cache_semester(
                    &ctx.cache_path,
                    &ctx.username,
                    ctx.stage,
                ) {
                    resolved_semester = semester;
                }
            }
        }
        if resolved_semester == AUTO_SEMESTER
            || crate::learn::validate_semester_id(&resolved_semester).is_err()
        {
            return Ok(None);
        }
        let course_cache = JsonFileCache::<LearnCourseListCachePayload>::new(
            learn_course_list_cache_path(
                &ctx.cache_path,
                &ctx.username,
                &resolved_semester,
                ctx.stage,
            ),
            LEARN_CACHE_SCHEMA_VERSION,
            LEARN_COURSE_LIST_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = course_cache.read() else {
            return Ok(None);
        };
        if !learn_course_list_cache_payload_is_valid(
            &envelope.payload,
            &ctx.username,
            &resolved_semester,
            ctx.stage,
        ) {
            return Ok(None);
        }
        let payload = envelope.payload;
        let fresh = cache_is_fresh(&payload.generated_at, ctx.courses_cache_max_age());
        let usable = fresh || learn_course_cache_is_usable(&payload.generated_at);
        if !usable || (require_fresh && !fresh) {
            return Ok(None);
        }
        let dto = LearnCourseListDto {
            semester: payload.semester,
            stage: academic_stage_name(payload.stage).to_owned(),
            generated_at: payload.generated_at.to_rfc3339(),
            source: "cache".to_owned(),
            status: if fresh { "ready" } else { "stale" }.to_owned(),
            error: None,
            courses: payload.courses,
        };
        Ok(Some((dto, ctx.cache_source, ctx.instance_id)))
    }

    fn resolve_registrar_semester(ctx: &ValidatedLocalContext) -> Option<String> {
        if !ctx.semester.trim().is_empty() && ctx.semester != AUTO_SEMESTER {
            return Some(ctx.semester.clone());
        }
        let configured = ctx.semester_config.trim();
        if !configured.is_empty() && configured != AUTO_SEMESTER {
            return Some(configured.to_owned());
        }
        if !ctx.stage_context_available {
            return None;
        }
        if let Some(sem) =
            read_registrar_current_semester_cache(&ctx.cache_path, &ctx.username, ctx.stage)
        {
            return Some(sem);
        }
        if let Some(sem) =
            find_registrar_cache_semester(&ctx.cache_path, &ctx.username, ctx.stage)
        {
            return Some(sem);
        }
        let learn_sem_cache = JsonFileCache::<LearnSemesterCachePayload>::new(
            learn_semester_cache_path_for_account_stage(&ctx.cache_path, &ctx.username, ctx.stage),
            LEARN_CACHE_SCHEMA_VERSION,
            LEARN_SEMESTER_CACHE_SERVICE,
        );
        if let Ok(Some(envelope)) = learn_sem_cache.read() {
            if learn_semester_cache_payload_is_valid(&envelope.payload, &ctx.username, ctx.stage) {
                return Some(envelope.payload.semester);
            }
        }
        find_learn_course_cache_semester(&ctx.cache_path, &ctx.username, ctx.stage)
    }

    pub(crate) fn read_grades(
        &self,
        grade_source: RegistrarGradesSource,
        require_fresh: bool,
    ) -> Result<Option<(CampusGradeReportDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let Some(semester) = Self::resolve_registrar_semester(&ctx) else {
            return Ok(None);
        };
        let report_kind = match ctx.stage {
            AcademicStage::Undergraduate => Some("first_degree"),
            AcademicStage::Graduate => None,
        };
        let cache = JsonFileCache::<RegistrarGradesCachePayload>::new(
            registrar_grades_cache_path_for_source(
                &ctx.cache_path,
                &ctx.username,
                &semester,
                ctx.stage,
                report_kind,
                grade_source,
            ),
            REGISTRAR_GRADES_CACHE_SCHEMA_VERSION,
            REGISTRAR_GRADES_CACHE_SERVICE,
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        if !registrar_grades_cache_payload_is_valid(
            &envelope.payload,
            &ctx.username,
            &semester,
            ctx.stage,
            report_kind,
        ) || !registrar_grades_cache_is_usable(&envelope.payload.generated_at)
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(&envelope.payload.generated_at, ctx.grades_cache_max_age());
        if require_fresh && !fresh {
            return Ok(None);
        }
        let cache_note = envelope
            .payload
            .courses
            .is_empty()
            .then(|| String::from("当前显示已验证的空成绩缓存，未发起实时请求"));
        let dto = map_grade_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            cache_note,
        );
        Ok(Some((dto, ctx.cache_source)))
    }

    pub(crate) fn read_exams(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(CampusExamReportDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let Some(semester) = Self::resolve_registrar_semester(&ctx) else {
            return Ok(None);
        };
        let cache = JsonFileCache::<RegistrarExamsCachePayload>::new(
            registrar_exams_cache_path(&ctx.cache_path, &ctx.username, &semester, ctx.stage),
            REGISTRAR_EXAMS_CACHE_SCHEMA_VERSION,
            graduate_exams::cache_service(ctx.stage),
        );
        let Ok(Some(envelope)) = cache.read() else {
            return Ok(None);
        };
        if !registrar_exams_cache_payload_is_valid(
            &envelope.payload,
            &ctx.username,
            &semester,
            ctx.stage,
        ) || !registrar_exams_cache_is_usable(&envelope.payload.generated_at)
        {
            return Ok(None);
        }
        let fresh = cache_is_fresh(&envelope.payload.generated_at, ctx.exams_cache_max_age());
        if require_fresh && !fresh {
            return Ok(None);
        }
        let dto = map_exam_cache_payload(
            &envelope.payload,
            "cache",
            if fresh { "ready" } else { "stale" },
            None,
        );
        Ok(Some((dto, ctx.cache_source)))
    }

    fn resolve_schedule_cache_payload(
        &self,
        ctx: &ValidatedLocalContext,
    ) -> Option<SemesterScheduleCachePayload> {
        if !ctx.stage_context_available {
            return None;
        }
        let configured_semester = ctx.semester_config.trim();
        let index = JsonFileCache::<SemesterScheduleCacheIndexPayload>::new(
            academic_schedule_cache_index_path_for_account_stage(&ctx.cache_path, &ctx.username, ctx.stage),
            SEMESTER_SCHEDULE_CACHE_INDEX_SCHEMA_VERSION,
            SEMESTER_SCHEDULE_CACHE_INDEX_SERVICE,
        );
        let resolved_semester = if !ctx.semester.trim().is_empty() && ctx.semester != AUTO_SEMESTER
        {
            Some(ctx.semester.clone())
        } else if let Ok(Some(envelope)) = index.read() {
            if schedule_cache_index_payload_is_valid(&envelope.payload, &ctx.username, ctx.stage)
                && schedule_cache_is_usable(&envelope.payload.generated_at)
            {
                Some(envelope.payload.semester)
            } else {
                Self::resolve_registrar_semester(ctx)
            }
        } else {
            Self::resolve_registrar_semester(ctx)
        };

        let memory_candidate = self
            .shared
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .semester_schedule_snapshot
            .clone()
            .filter(|snapshot| {
                schedule_cache_matches_context(
                    &snapshot.payload,
                    &ctx.username,
                    configured_semester,
                    ctx.stage,
                )
            })
            .map(|s| s.payload);

        let mut disk_candidate = resolved_semester.as_deref().and_then(|semester| {
            let path =
                academic_schedule_cache_path(&ctx.cache_path, &ctx.username, semester, ctx.stage);
            let cache = JsonFileCache::<SemesterScheduleCachePayload>::new(
                &path,
                SEMESTER_SCHEDULE_CACHE_SCHEMA_VERSION,
                SEMESTER_SCHEDULE_CACHE_SERVICE,
            );
            cache
                .read()
                .ok()
                .flatten()
                .filter(|env| {
                    schedule_cache_matches_context(
                        &env.payload,
                        &ctx.username,
                        configured_semester,
                        ctx.stage,
                    )
                })
                .map(|env| env.payload)
        });

        if disk_candidate.is_none() {
            disk_candidate = find_semester_schedule_cache(
                &ctx.cache_path,
                &ctx.username,
                ctx.stage,
                if configured_semester == AUTO_SEMESTER {
                    None
                } else {
                    Some(configured_semester)
                },
            )
            .map(|c| c.payload);
        }

        match (memory_candidate, disk_candidate) {
            (Some(mem), Some(disk)) => {
                if disk.generated_at > mem.generated_at {
                    Some(disk)
                } else {
                    Some(mem)
                }
            }
            (Some(mem), None) => Some(mem),
            (None, Some(disk)) => Some(disk),
            (None, None) => None,
        }
    }

    pub(crate) fn read_semester_schedule(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(CampusSemesterScheduleDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let Some(payload) = self.resolve_schedule_cache_payload(&ctx) else {
            return Ok(None);
        };
        let fresh = cache_is_fresh(&payload.generated_at, ctx.schedule_cache_max_age());
        let usable = fresh || schedule_cache_is_usable(&payload.generated_at);
        if !usable || (require_fresh && !fresh) {
            return Ok(None);
        }
        let snapshot = SemesterScheduleSnapshot {
            payload,
            source: "cache",
            status: if fresh { "ready" } else { "stale" },
            error: None,
        };
        let raw = map_semester_schedule_snapshot_raw_free(&snapshot)
            .map_err(|_| LocalReadFailure::InvalidData("schedule_snapshot_invalid"))?;
        let applied = schedule_editor::apply_with_local_context(
            &ctx.cache_path,
            ctx.sync_dir.as_deref(),
            &ctx.username,
            ctx.stage,
            raw,
        )
        .map_err(|_| LocalReadFailure::InvalidData("schedule_local_edits_invalid"))?;
        Ok(Some((applied, ctx.cache_source)))
    }

    pub(crate) fn read_schedule_workspace(
        &self,
        require_fresh: bool,
    ) -> Result<Option<ScheduleWorkspaceDto>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        let Some(payload) = self.resolve_schedule_cache_payload(&ctx) else {
            return Ok(None);
        };
        let fresh = cache_is_fresh(&payload.generated_at, ctx.schedule_cache_max_age());
        let usable = fresh || schedule_cache_is_usable(&payload.generated_at);
        if !usable || (require_fresh && !fresh) {
            return Ok(None);
        }
        let snapshot = SemesterScheduleSnapshot {
            payload,
            source: "cache",
            status: if fresh { "ready" } else { "stale" },
            error: None,
        };
        let raw = map_semester_schedule_snapshot_raw_free(&snapshot)
            .map_err(|_| LocalReadFailure::InvalidData("schedule_snapshot_invalid"))?;
        // For PreferFreshCache, require Learn courses cache to also be fresh
        // (or match the schedule semester) so we don't hide a needed live Learn
        // refresh when course links haven't been loaded yet.
        if require_fresh {
            let learn_cache = JsonFileCache::<LearnCourseListCachePayload>::new(
                learn_course_list_cache_path(
                    &ctx.cache_path,
                    &ctx.username,
                    &raw.semester,
                    ctx.stage,
                ),
                LEARN_CACHE_SCHEMA_VERSION,
                LEARN_COURSE_LIST_CACHE_SERVICE,
            );
            let learn_fresh = learn_cache.read().ok().flatten().is_some_and(|env| {
                learn_course_list_cache_payload_is_valid(
                    &env.payload,
                    &ctx.username,
                    &raw.semester,
                    ctx.stage,
                ) && cache_is_fresh(&env.payload.generated_at, ctx.courses_cache_max_age())
            });
            if !learn_fresh {
                return Ok(None);
            }
        }
        let ws = schedule_editor::workspace_with_local_context(
            &ctx.cache_path,
            ctx.sync_dir.as_deref(),
            &ctx.username,
            ctx.stage,
            raw,
            None,
        )
        .map_err(|_| LocalReadFailure::InvalidData("schedule_workspace_invalid"))?;
        Ok(Some(ws))
    }

    pub(crate) fn read_thos_pending(
        &self,
        require_fresh: bool,
    ) -> Result<Option<ReadResult<PendingTasks>>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        {
            let guard = self.shared.read().unwrap_or_else(|e| e.into_inner());
            if let Some((owner, at, value)) = guard.thos_pending_snapshot.as_ref()
                && owner == &ctx.username
            {
                let fresh = at.elapsed() < super::thos_runtime::THOS_CACHE_MAX_AGE;
                if fresh {
                    return Ok(Some(ReadResult::new(
                        value.data().clone(),
                        crate::read::ReadMetadata::new(
                            ReadSource::MemoryCache,
                            crate::read::CacheFreshness::Fresh,
                            value.metadata().observed_at(),
                            value.metadata().coverage(),
                            None,
                        ),
                    )));
                }
                if !require_fresh
                    && cache_is_usable(
                        &value.metadata().observed_at(),
                        super::thos_runtime::THOS_CACHE_MAX_STALE_AGE,
                    )
                {
                    return Ok(Some(ReadResult::new(
                        value.data().clone(),
                        crate::read::ReadMetadata::new(
                            ReadSource::MemoryCache,
                            crate::read::CacheFreshness::Stale,
                            value.metadata().observed_at(),
                            value.metadata().coverage(),
                            None,
                        ),
                    )));
                }
            }
        }
        Ok(super::thos_runtime::read_pending_disk_cache(
            &ctx.cache_path,
            &ctx.username,
            ctx.cache_source,
            require_fresh,
        ))
    }

    pub(crate) fn read_thos_services(
        &self,
        require_fresh: bool,
    ) -> Result<Option<(ThosServicesDto, ReadSource)>, LocalReadFailure> {
        let ctx = self.validated_context()?;
        {
            let guard = self.shared.read().unwrap_or_else(|e| e.into_inner());
            if let Some((owner, at, value)) = guard.thos_services_snapshot.as_ref()
                && owner == &ctx.username
                && value.complete
            {
                let fresh = at.elapsed() < super::thos_runtime::THOS_CACHE_MAX_AGE;
                if fresh {
                    let mut dto = value.clone();
                    dto.source = "cache".to_owned();
                    dto.status = "ready".to_owned();
                    return Ok(Some((dto, ReadSource::MemoryCache)));
                }
                if !require_fresh
                    && chrono::DateTime::parse_from_rfc3339(&value.generated_at)
                        .map(|dt| dt.with_timezone(&Utc))
                        .is_ok_and(|dt| {
                            cache_is_usable(&dt, super::thos_runtime::THOS_CACHE_MAX_STALE_AGE)
                        })
                {
                    let mut dto = value.clone();
                    dto.source = "cache".to_owned();
                    dto.status = "stale".to_owned();
                    return Ok(Some((dto, ReadSource::MemoryCache)));
                }
            }
        }
        Ok(
            super::thos_runtime::read_services_disk_cache(
                &ctx.cache_path,
                &ctx.username,
                require_fresh,
            )
            .map(|dto| (dto, ctx.cache_source)),
        )
    }
}
