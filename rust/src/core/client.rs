//! Curated public client entry points.
//!
//! The client owns exactly one Rust runtime. Authenticated state remains in
//! memory and disappears with the client; cache files are kept in the
//! configured cache directory and never contain login credentials.

use std::{fmt, fs, path::PathBuf, time::Instant};

use chrono::{Datelike, NaiveDate, Utc};
use zeroize::Zeroize;

use crate::{
    api::{
        academic::CampusGradeReportDto,
        campus::{CampusScheduleDto, CampusSemesterScheduleDto},
        experience::ExperiencePreferencesDto,
        runtime::{
            CampusExamDto, CampusRuntime, CampusRuntimeStatusDto, ClassroomStateResultDto,
            ElectricityPaymentHistoryDto, ElectricityPaymentHistoryResultDto,
            ElectricityRemainderDto, ElectricityRemainderResultDto, InfoNewsItemDto,
            LearnAnnouncementDto, LearnCourseListDto, LearnDiscussionListDto,
            LearnFileCategoryListDto, LearnFileDownloadDto, LearnFileListDto, LearnTermCalendarDto,
            LearnTermDto, SchoolCalendarDto, TunetNetworkStatusDto, create_sdk_runtime,
            create_sdk_runtime_with_identity_persistence,
        },
        thos::{ThosPhaseStepsDto, ThosServicesDto, ThosTaskListDto},
    },
    assessment_read::{
        AssessmentFormView, AssessmentItem, AssessmentList, AssessmentRef,
    },
    auth::{
        AccountAuthState, AccountAuthStatus, AuthDomain, AuthStatus, SecondFactorMethod,
        SelfServiceLoginPhase,
    },
    bank_read::{
        BankLedger, BankPaymentLedger, BankReceiptRow, GraduateIncomePage, GraduateIncomeRecord,
    },
    calendar_api::{AcademicTerm, LearnTermCalendar, SchoolCalendarImage, SchoolCalendarQuery},
    campus_card_api::{
        CampusCardAccount, CampusCardInteraction, CampusCardPasswordRequest,
        CampusCardTransactionRange, CampusCardTransactions, CampusCardWriteRequest,
    },
    classrooms_api::{
        BuildingRef, ClassroomAvailability, ClassroomBuilding, ClassroomBuildings,
        ClassroomRoomAvailability, ClassroomSlotStatus, ClassroomWeek, ClassroomWeekSelection,
        dates_are_monday_first, safe_label as safe_classroom_label,
    },
    course_score::CourseScore,
    electricity_api::{ElectricityPaymentHistory, ElectricityRemainder},
    error::{Error, ErrorCode, Service},
    invoice_read::{
        INVOICE_PAGE_SIZE, InvoiceDocument, InvoicePage, InvoiceRecord, InvoiceRef,
        MAX_INVOICE_PAGE,
    },
    learn_api::{
        Course, CourseAnnouncement, CourseAnnouncements, CourseCatalog, CourseDiscussion,
        CourseDiscussionDetail, CourseDiscussionReply, CourseDiscussions, CourseFile,
        CourseFileCategories, CourseFileCategory, CourseFileRef,
        CourseFiles, CourseRef, Homework, HomeworkAttachment, HomeworkAttachmentKind,
        HomeworkDetail, HomeworkGradeReport, HomeworkList, HomeworkRef, HomeworkState, SavedCourseFile,
        parse_optional_time, parse_required_time, valid_selector,
    },
    library_api::{
        FloorRef, LibraryAvailability, LibraryDay, LibraryDirectory, LibraryFloor, LibraryFloors,
        LibraryPlace, LibraryRef, LibraryReservation, LibraryReservationRef, LibraryReservations,
        LibrarySeat, LibrarySection, LibrarySections, LibrarySocketAvailability, LibraryTimeWindow,
        LibraryTimeWindows, SeatRef, SeatWindowRef, SectionRef, merge_socket_statuses, safe_label,
        validate_areas,
    },
    network::{
        NetworkAccessMethod, NetworkProfileId, NetworkProfileInput, NetworkProfilePassword,
        NetworkProfileStoragePolicy, NetworkProfileSummary, PortalAddressRegistration,
        PortalConnectionResult, PortalConnectionState, PortalObservation, PreparedNetworkInput,
        StoredNetworkProfile,
    },
    network_profile_store::NetworkProfileStore,
    news::{
        ArticleDetail, ArticleRef, NewsArticle, NewsAttachment, NewsCatalog, NewsCatalogCoverage,
        NewsChannel, NewsChannelRef, NewsFavorites, NewsPage, NewsQuery, NewsQueryKind, NewsSource,
        NewsSourceRef, NewsSubscription, NewsSubscriptionRef, NewsSubscriptions,
    },
    overview_api::OverviewClient,
    physical_exam_read::PhysicalExamReport,
    program_read::ProgramCompletion,
    read::{CacheFreshness, IncompleteReason, ReadCoverage, ReadMetadata, ReadPolicy, ReadResult, ReadSource},
    registrar_api::{
        AcademicStage, CourseGrade, Exam, ExamReport, ExamWeekday, GradeReport, GradeReportKind,
        GradeSource,
        ScheduleEvent, ScheduleEventKind, SemesterSchedule,
    },
    self_service::{AccountProfile, DeviceRef, OnlineDevice, UsageBalance},
    service_hall::{
        PendingTasks, PhaseDetails, PhaseStep, PhaseStepItem, ServiceDirectory, ServiceEntry,
        ServiceHallReadPolicy, TaskView, WorkflowTask, WorkflowTaskList, WorkflowTaskRef,
    },
    sports_read::{SportsReservationRecord, SportsResources},
    sports_write::SportsCaptcha,
};

/// Cache-directory behavior for a client instance.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClientCachePolicy {
    /// Create a private temporary directory and remove it when the client is
    /// dropped. Auth persistence is controlled separately and defaults to memory-only.
    Ephemeral,
    /// Store service read caches in this host-selected private directory.
    Directory(PathBuf),
}

/// Controls persistence of user-entered Auth credentials.
///
/// This policy is independent from Identity session snapshots, SelfService
/// session state, business caches, and local network profiles. JSON-directory
/// mode writes readable files to a host-selected app data directory.
#[non_exhaustive]
pub enum CredentialStoragePolicy {
    /// Keep credentials in memory only. Remembering credentials is disabled.
    MemoryOnly,
    /// Store explicitly remembered credentials in this private directory.
    JsonDirectory { root: PathBuf, namespace: String },
}

impl fmt::Debug for CredentialStoragePolicy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MemoryOnly => formatter.write_str("CredentialStoragePolicy::MemoryOnly"),
            Self::JsonDirectory { .. } => formatter
                .debug_struct("CredentialStoragePolicy::JsonDirectory")
                .field("configured", &true)
                .finish(),
        }
    }
}

impl Default for CredentialStoragePolicy {
    fn default() -> Self {
        Self::MemoryOnly
    }
}

/// Academic-stage preference used for Identity login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LoginStage {
    /// Let the verified Identity session select the applicable stage.
    Auto,
    /// Prefer undergraduate services.
    Undergraduate,
    /// Prefer graduate services.
    Graduate,
}

impl LoginStage {
    fn runtime_value(self) -> (Option<bool>, bool) {
        match self {
            Self::Auto => (None, false),
            Self::Undergraduate => (Some(false), true),
            Self::Graduate => (Some(true), true),
        }
    }
}

/// A one-shot Identity login request. Its password is never formatted or
/// returned by the SDK and is consumed by [`Client::login_identity`].
pub struct IdentityLoginRequest {
    username: String,
    password: String,
    stage: LoginStage,
    trust_device: bool,
    remember_credentials: bool,
}

impl IdentityLoginRequest {
    /// Creates a login request from user-entered credentials.
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
            stage: LoginStage::Auto,
            trust_device: false,
            remember_credentials: false,
        }
    }

    /// Sets the academic stage preference for this login only.
    pub fn stage(mut self, stage: LoginStage) -> Self {
        self.stage = stage;
        self
    }

    /// Explicitly asks the school to trust this installation when supported.
    pub fn trust_device(mut self, trust: bool) -> Self {
        self.trust_device = trust;
        self
    }

    /// Opts this Identity account into Rust-owned credential recovery.
    ///
    /// The Client must have a CredentialStoragePolicy configured.
    /// The account password is stored as a readable JSON file separately
    /// from the Identity cookie snapshot. SelfService has its own independent
    /// credential opt-in, and local network profiles use another policy.
    pub fn remember_credentials(mut self, remember: bool) -> Self {
        self.remember_credentials = remember;
        self
    }
}

impl fmt::Debug for IdentityLoginRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("IdentityLoginRequest")
            .field("username_present", &!self.username.trim().is_empty())
            .field("password_present", &!self.password.is_empty())
            .field("stage", &self.stage)
            .field("trust_device", &self.trust_device)
            .field("remember_credentials", &self.remember_credentials)
            .finish()
    }
}

impl Drop for IdentityLoginRequest {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

/// Result of an explicit Identity login or second-factor step.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdentityLoginOutcome {
    /// Identity authentication and its current session proof completed.
    Authenticated(AccountAuthStatus),
    /// The school requires the caller to request or submit another factor.
    NeedsInteraction {
        methods: Vec<SecondFactorMethod>,
        masked_phone: Option<String>,
    },
}

/// A validated image challenge for the independent SelfService account.
#[derive(Clone, PartialEq, Eq)]
pub struct SelfServiceCaptcha {
    content_type: String,
    bytes: Vec<u8>,
}

impl SelfServiceCaptcha {
    /// Returns the validated media type for rendering the image.
    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    /// Returns the one-time captcha image bytes for the explicit login UI.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for SelfServiceCaptcha {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SelfServiceCaptcha")
            .field("content_type", &self.content_type)
            .field("byte_len", &self.bytes.len())
            .finish()
    }
}

/// Result of an explicit SelfService captcha login submission.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SelfServiceLoginOutcome {
    /// The independently named SelfService account was verified. Credential
    /// storage is reported separately because login success is not rolled
    /// back if the local store is unavailable.
    Authenticated {
        status: AccountAuthStatus,
        credentials_saved: bool,
    },
    /// The login flow remains active and requires another explicit step.
    NeedsInteraction,
}

/// The single runtime-backed SDK client.
pub struct Client {
    pub(crate) runtime: CampusRuntime,
    credential_storage_enabled: bool,
    cache_root: PathBuf,
    remove_cache_on_drop: bool,
    instance_id: uuid::Uuid,
    network_profiles: NetworkProfileStore,
    pub(crate) service_cache: crate::service_cache::ServiceCache,
}

/// Controls whether the Identity-bound shared cookie snapshot can be restored
/// by a later Client created from the same private directory.
///
/// The default is memory-only. `JsonDirectory` is an explicit, device-bound
/// readable JSON snapshot stored separately from ordinary service read
/// caches. The snapshot never contains a password, but does contain session
/// cookies and is therefore authentication material.
/// Remembered credentials use the separately configured
/// CredentialStoragePolicy and are never stored in the session snapshot.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdentitySessionStoragePolicy {
    /// Keep Identity and service cookies only in memory.
    MemoryOnly,
    /// Keep a readable, device-bound Identity snapshot in this directory.
    JsonDirectory(PathBuf),
}

impl fmt::Debug for IdentitySessionStoragePolicy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MemoryOnly => formatter.write_str("MemoryOnly"),
            Self::JsonDirectory(directory) => formatter
                .debug_tuple("JsonDirectory")
                .field(directory)
                .finish(),
        }
    }
}

impl Default for IdentitySessionStoragePolicy {
    fn default() -> Self {
        Self::MemoryOnly
    }
}

/// Builds a client with one Rust runtime and no restored account sessions by
/// default.
pub struct ClientBuilder {
    cache_policy: ClientCachePolicy,
    network_profile_storage: NetworkProfileStoragePolicy,
    identity_session_storage: IdentitySessionStoragePolicy,
    credential_storage: CredentialStoragePolicy,
    device_identity_seed: Option<String>,
}

impl ClientBuilder {
    /// Selects where non-credential business read caches are stored.
    pub fn cache_policy(mut self, policy: ClientCachePolicy) -> Self {
        self.cache_policy = policy;
        self
    }

    /// Selects an explicit local profile storage policy. This is independent
    /// of account/session persistence and defaults to memory-only.
    pub fn network_profile_storage(mut self, policy: NetworkProfileStoragePolicy) -> Self {
        self.network_profile_storage = policy;
        self
    }

    /// Selects explicit JSON persistence for the Identity-bound shared cookie
    /// snapshot. This storage location is independent from the service-cache
    /// directory selected by [`ClientCachePolicy`].
    /// Cookie snapshots never contain account passwords and restored sessions
    /// are not authenticated; the caller must invoke explicit Identity
    /// revalidation after process restart. Password storage is selected
    /// separately through CredentialStoragePolicy.
    pub fn identity_session_storage(mut self, policy: IdentitySessionStoragePolicy) -> Self {
        self.identity_session_storage = policy;
        self
    }

    /// Selects a separate store for credentials that the user explicitly
    /// chooses to remember. Identity and SelfService records use distinct
    /// internal namespaces; memory-only is the default.
    pub fn credential_storage(mut self, policy: CredentialStoragePolicy) -> Self {
        self.credential_storage = policy;
        self
    }

    /// Sets an optional caller-provided device identity seed (for example,
    /// from a host platform keystore or Keychain). When non-empty, Rust
    /// derives a domain-separated SHA-256 fingerprint from this seed and
    /// syncs it to the persistence root; otherwise Rust falls back to its
    /// own data-directory marker file.
    pub fn device_identity_seed(mut self, seed: impl Into<String>) -> Self {
        self.device_identity_seed = Some(seed.into());
        self
    }

    /// Builds one independent client instance. This does not log in or send
    /// network requests.
    pub fn build(self) -> Result<Client, Error> {
        let (cache_root, remove_cache_on_drop) = match self.cache_policy {
            ClientCachePolicy::Ephemeral => {
                let root = std::env::temp_dir()
                    .join("thukit")
                    .join(uuid::Uuid::new_v4().to_string());
                fs::create_dir_all(&root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                set_private_directory_permissions(&root)?;
                (root, true)
            }
            ClientCachePolicy::Directory(root) => {
                if !root.is_absolute()
                    || root
                        .components()
                        .any(|part| matches!(part, std::path::Component::ParentDir))
                {
                    return Err(Error::new(Service::Local, ErrorCode::InvalidInput));
                }
                fs::create_dir_all(&root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                set_private_directory_permissions(&root)?;
                let root = fs::canonicalize(&root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                (root, false)
            }
        };
        let (credential_store_root, credential_storage_enabled) = match self.credential_storage {
            CredentialStoragePolicy::MemoryOnly => (cache_root.clone(), false),
            CredentialStoragePolicy::JsonDirectory { root, namespace } => {
                if !root.is_absolute()
                    || root.components().count() < 2
                    || root
                        .components()
                        .any(|part| matches!(part, std::path::Component::ParentDir))
                    || namespace.is_empty()
                    || namespace.len() > 128
                    || namespace == "."
                    || namespace == ".."
                    || !namespace
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
                {
                    return Err(Error::new(Service::Local, ErrorCode::InvalidInput));
                }
                fs::create_dir_all(&root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                set_private_directory_permissions(&root)?;
                let root = fs::canonicalize(&root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                let root = root
                    .join("thukit")
                    .join("auth-credentials")
                    .join(namespace);
                fs::create_dir_all(&root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                set_private_directory_permissions(&root)?;
                let root = fs::canonicalize(&root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                (root, true)
            }
        };
        let mut runtime = match self.identity_session_storage {
            IdentitySessionStoragePolicy::MemoryOnly => create_sdk_runtime(
                &cache_root.join("cache.json"),
                cache_root.clone(),
                None,
                self.device_identity_seed,
            )?,
            IdentitySessionStoragePolicy::JsonDirectory(session_root) => {
                if !session_root.is_absolute()
                    || session_root
                        .components()
                        .any(|part| matches!(part, std::path::Component::ParentDir))
                {
                    return Err(Error::new(Service::Local, ErrorCode::InvalidInput));
                }
                fs::create_dir_all(&session_root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                set_private_directory_permissions(&session_root)?;
                let session_root = fs::canonicalize(&session_root)
                    .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
                create_sdk_runtime_with_identity_persistence(
                    &cache_root.join("cache.json"),
                    session_root,
                    cache_root.clone(),
                    self.device_identity_seed,
                )?
            }
        };
        runtime.set_credential_store_root(credential_store_root);
        let network_profiles = NetworkProfileStore::open(self.network_profile_storage)?;
        let service_cache = if remove_cache_on_drop {
            crate::service_cache::ServiceCache::memory_only()
        } else {
            let cache =
                crate::service_cache::ServiceCache::with_directory(cache_root.join("service_cache"));
            crate::runtime::extra_services::bind_extra_cache(cache.clone());
            cache
        };
        let instance_id = uuid::Uuid::new_v4();
        let cache_source = if remove_cache_on_drop {
            ReadSource::ClientCache
        } else {
            ReadSource::PersistentCache
        };
        runtime
            .local_read_hub()
            .bind_client_metadata(instance_id, cache_source);
        Ok(Client {
            runtime,
            credential_storage_enabled,
            service_cache,
            cache_root,
            remove_cache_on_drop,
            instance_id,
            network_profiles,
        })
    }
}

impl Client {
    /// Returns the active cache TTL configuration for this client's runtime.
    pub fn cache_ttl_config(&self) -> crate::api::runtime::CacheTtlConfig {
        self.runtime.cache_ttl_config()
    }

    /// Updates the cache TTL configuration at runtime (without recreating the
    /// client), clamping configured values to `[60, 365 * 24 * 3600]` seconds,
    /// and returns the normalized configuration.
    pub fn set_cache_ttl_config(
        &mut self,
        config: crate::api::runtime::CacheTtlConfig,
    ) -> crate::api::runtime::CacheTtlConfig {
        let normalized = self.runtime.set_cache_ttl_config(config);
        self.service_cache.set_ttl_config(normalized.clone());
        normalized
    }

    /// Returns combined local cache statistics across both `ServiceCache`
    /// and `CampusRuntime` disk caches as `(file_count, total_bytes, memory_entries)`.
    pub fn local_cache_stats(&self) -> (usize, u64, usize) {
        let sc = self.service_cache.stats();
        let (rt_files, rt_bytes) = self.runtime.cache_disk_stats();
        (sc.disk_files + rt_files, sc.disk_bytes + rt_bytes, sc.memory_entries)
    }

    /// Clears all local data caches (service cache + runtime data files) while
    /// preserving authentication/session state and user preferences.
    pub fn clear_all_local_caches(&mut self) -> u64 {
        let sc_before = self.service_cache.stats().disk_files as u64;
        self.service_cache.clear_all();
        let rt_removed = self.runtime.clear_data_caches();
        sc_before + rt_removed
    }

    /// Returns the current student's identity classification without issuing
    /// network requests.
    pub fn student_identity_snapshot(&self) -> crate::capabilities::StudentIdentitySnapshot {
        self.runtime.student_identity_snapshot()
    }

    /// Resolves the student's identity classification, attempting one INFO
    /// profile fetch if currently `Unknown`.
    pub async fn resolve_student_identity(
        &mut self,
    ) -> Result<crate::capabilities::StudentIdentitySnapshot, Error> {
        self.runtime
            .resolve_student_identity()
            .await
            .map_err(|_| news_failure(&self.runtime, ErrorCode::ServiceUnavailable))
    }

    /// Lists API and WebView flow capabilities evaluated against the current
    /// resolved student identity.
    pub fn api_capabilities(
        &self,
        domain: Option<&str>,
    ) -> Vec<crate::capabilities::ApiCapabilityStatus> {
        self.runtime.api_capabilities(domain)
    }

    /// Checks availability of a single capability ID for the current resolved
    /// student identity.
    pub fn check_api_availability(
        &self,
        api_id: &str,
    ) -> crate::capabilities::ApiCapabilityStatus {
        self.runtime.check_api_availability(api_id)
    }

    /// Starts building a client with isolated, memory-only authentication.
    pub fn builder() -> ClientBuilder {
        ClientBuilder {
            cache_policy: ClientCachePolicy::Ephemeral,
            network_profile_storage: NetworkProfileStoragePolicy::MemoryOnly,
            identity_session_storage: IdentitySessionStoragePolicy::MemoryOnly,
            credential_storage: CredentialStoragePolicy::MemoryOnly,
            device_identity_seed: None,
        }
    }

    /// Returns the Identity and SelfService status owned by this client.
    pub fn service_cache(&self) -> &crate::service_cache::ServiceCache {
        &self.service_cache
    }

    pub(crate) fn current_cache_scope(&self) -> crate::service_cache::CacheScope {
        let status = self.runtime.auth_status();
        let username = status
            .identity()
            .username()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or("__anonymous__")
            .to_owned();
        crate::service_cache::CacheScope::Account(username)
    }

    pub fn auth_status(&self) -> AuthStatus {
        self.runtime.auth_status()
    }

    /// Loads account-scoped dashboard and location preferences from this
    /// client's verified Identity account. No service request is made.
    pub fn load_experience_preferences(&self) -> Result<ExperiencePreferencesDto, Error> {
        self.require_verified_identity()?;
        self.runtime
            .load_experience_preferences()
            .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))
    }

    /// Saves validated account-scoped dashboard and location preferences.
    /// Values are written only for this client's verified Identity account.
    pub fn save_experience_preferences(
        &self,
        preferences: ExperiencePreferencesDto,
    ) -> Result<ExperiencePreferencesDto, Error> {
        self.require_verified_identity()?;
        preferences
            .validate()
            .map_err(|_| Error::new(Service::Local, ErrorCode::InvalidInput))?;
        self.runtime
            .save_experience_preferences(preferences)
            .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))
    }

    fn require_verified_identity(&self) -> Result<(), Error> {
        let state = self.runtime.auth_status().identity().state();
        let code = match state {
            AccountAuthState::Authenticated => return Ok(()),
            AccountAuthState::Expired => ErrorCode::SessionExpired,
            AccountAuthState::NeedsInteraction | AccountAuthState::Authenticating => {
                ErrorCode::InteractionRequired
            }
            AccountAuthState::SignedOut | AccountAuthState::RestoredUnverified => {
                ErrorCode::SessionRequired
            }
        };
        Err(Error::new(Service::Local, code))
    }

    /// Revalidates a restored or recoverable expired Identity session after an
    /// explicit caller request. This is a status-only no-op when signed out or
    /// when Rust policy already determined interactive login is required.
    pub async fn revalidate_identity_session(&mut self) -> Result<AuthStatus, Error> {
        let state = self.runtime.auth_status().identity().state();
        let can_recover = matches!(
            state,
            crate::auth::AccountAuthState::RestoredUnverified
                | crate::auth::AccountAuthState::Expired
        ) && !self.runtime.session_recovery_requires_login();
        if !can_recover {
            return Ok(self.runtime.auth_status());
        }
        self.invalidate_learn_references();
        self.invalidate_service_hall_references();
        self.invalidate_library_references();
        self.invalidate_classroom_references();
        self.runtime.resume_restored_session().await.map_err(|_| {
            Error::new(
                Service::Auth(AuthDomain::Identity),
                ErrorCode::OutcomeUnconfirmed,
            )
        })?;
        Ok(self.runtime.auth_status())
    }

    /// Explicitly establishes or retries one service session on this Client's
    /// shared Rust runtime, reopening its bounded retry gate on user action.
    pub async fn establish_service_session(&mut self, service: &str) -> Result<AuthStatus, Error> {
        let normalized = service.trim();
        let target = match normalized {
            "learn" | "registrar" | "info" | "classroom" => None,
            "library" => Some(crate::api::runtime::ServiceSecondFactorTarget::LibraryBooking),
            "electricity" => Some(crate::api::runtime::ServiceSecondFactorTarget::Electricity),
            "campus_card" => Some(crate::api::runtime::ServiceSecondFactorTarget::CampusCard),
            _ => {
                return Err(Error::new(
                    Service::Auth(AuthDomain::Identity),
                    ErrorCode::InvalidInput,
                ));
            }
        };
        match normalized {
            "learn" => self.invalidate_learn_references(),
            "library" => self.invalidate_library_references(),
            "classroom" => self.invalidate_classroom_references(),
            _ => {}
        }
        self.runtime
            .establish_service_session(normalized.to_owned())
            .await
            .map_err(|_| {
                let code = if (normalized == "campus_card"
                    && self.runtime.has_campus_card_password_challenge())
                    || self.runtime.has_pending_service_second_factor_for(target)
                {
                    ErrorCode::InteractionRequired
                } else {
                    identity_state_failure_code(
                        &self.runtime,
                        target,
                        ErrorCode::ServiceUnavailable,
                    )
                };
                Error::new(Service::Auth(AuthDomain::Identity), code)
            })?;
        Ok(self.runtime.auth_status())
    }

    /// Cancels a pending service-level second-factor challenge without
    /// altering the authenticated primary Identity session.
    pub fn cancel_service_second_factor(&mut self) -> bool {
        self.runtime.cancel_service_second_factor()
    }

    /// Returns the currently active Identity or service-level second-factor
    /// challenge, including one that paused a downstream handoff.
    pub fn identity_interaction(&self) -> Result<Option<IdentityLoginOutcome>, Error> {
        let status = self.runtime.status();
        if matches!(
            status.state.as_str(),
            "requires_second_factor" | "authenticating"
        ) {
            outcome_from_status(&self.runtime, status).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Performs an explicit Identity login. Credentials are sent only through
    /// this client's shared Rust transport. The password is persisted only
    /// when the request explicitly opts in and the Client has a credential
    /// store configured; SelfService and network credentials remain
    /// separate.
    pub async fn login_identity(
        &mut self,
        mut request: IdentityLoginRequest,
    ) -> Result<IdentityLoginOutcome, Error> {
        self.invalidate_learn_references();
        self.invalidate_service_hall_references();
        self.invalidate_library_references();
        self.invalidate_classroom_references();
        if request.username.trim().is_empty() || request.password.is_empty() {
            return Err(Error::new(
                Service::Auth(AuthDomain::Identity),
                ErrorCode::InvalidInput,
            ));
        }
        if request.remember_credentials && !self.credential_storage_enabled {
            return Err(Error::new(
                Service::Auth(AuthDomain::Identity),
                ErrorCode::StorageUnavailable,
            ));
        }
        let (graduate, stage_explicit) = request.stage.runtime_value();
        let username = std::mem::take(&mut request.username);
        let password = std::mem::take(&mut request.password);
        let status = self
            .runtime
            .login(
                username,
                password,
                graduate,
                stage_explicit,
                request.trust_device,
                request.remember_credentials,
            )
            .await
            .map_err(|msg| identity_runtime_error(&msg, ErrorCode::OutcomeUnconfirmed))?;
        outcome_from_status(&self.runtime, status)
    }

    /// Sends a requested second-factor code through the current authentication
    /// interaction. It never starts a new login if the challenge is absent.
    pub async fn send_second_factor_code(
        &mut self,
        method: SecondFactorMethod,
    ) -> Result<IdentityLoginOutcome, Error> {
        let status = self
            .runtime
            .send_second_factor_code(method.as_str().to_owned())
            .await
            .map_err(|_| {
                Error::new(
                    Service::Auth(AuthDomain::Identity),
                    ErrorCode::InteractionRequired,
                )
            })?;
        outcome_from_status(&self.runtime, status)
    }

    /// Completes the currently active second-factor interaction.
    pub async fn complete_second_factor(
        &mut self,
        method: SecondFactorMethod,
        verification_code: String,
    ) -> Result<IdentityLoginOutcome, Error> {
        self.invalidate_learn_references();
        self.invalidate_service_hall_references();
        self.invalidate_library_references();
        self.invalidate_classroom_references();
        let status = self
            .runtime
            .complete_second_factor(method.as_str().to_owned(), verification_code)
            .await
            .map_err(|msg| identity_runtime_error(&msg, ErrorCode::OutcomeUnconfirmed))?;
        outcome_from_status(&self.runtime, status)
    }

    /// Starts the independent SelfService login and obtains its captcha.
    /// This requires a proven Identity/WebVPN access path, but the username
    /// and password remain bound to the SelfService account slot.
    pub async fn start_self_service_login(
        &mut self,
        username: String,
        password: String,
        remember_credentials: bool,
    ) -> Result<SelfServiceCaptcha, Error> {
        if username.trim().is_empty() || password.is_empty() {
            return Err(Error::new(
                Service::Auth(AuthDomain::SelfService),
                ErrorCode::InvalidInput,
            ));
        }
        if remember_credentials && !self.credential_storage_enabled {
            return Err(Error::new(
                Service::Auth(AuthDomain::SelfService),
                ErrorCode::StorageUnavailable,
            ));
        }
        if let Some(error) = identity_access_error(&self.runtime) {
            return Err(error);
        }
        self.runtime.clear_usereg_failure_code();
        let captcha = self
            .runtime
            .start_usereg_login_with_options(username, password, remember_credentials)
            .await
            .map_err(|_| {
                usereg_error(
                    &self.runtime,
                    Service::Auth(AuthDomain::SelfService),
                    ErrorCode::ServiceUnavailable,
                    true,
                )
            })?;
        Ok(SelfServiceCaptcha {
            content_type: captcha.content_type,
            bytes: captcha.bytes,
        })
    }

    /// Starts an explicit captcha flow using a previously remembered
    /// SelfService password. The password remains inside Rust, and captcha
    /// submission is still a separate user action.
    pub async fn start_saved_self_service_login(
        &mut self,
        username: String,
    ) -> Result<SelfServiceCaptcha, Error> {
        if !self.credential_storage_enabled {
            return Err(Error::new(
                Service::Auth(AuthDomain::SelfService),
                ErrorCode::StorageUnavailable,
            ));
        }
        let stored = self
            .runtime
            .load_saved_self_service_credentials(&username)
            .map_err(|_| {
                Error::new(
                    Service::Auth(AuthDomain::SelfService),
                    ErrorCode::StorageUnavailable,
                )
            })?
            .ok_or_else(|| {
                Error::new(
                    Service::Auth(AuthDomain::SelfService),
                    ErrorCode::InteractionRequired,
                )
            })?;
        self.start_self_service_login(username, stored.password, true)
            .await
    }

    /// Removes one remembered SelfService password without logging out either
    /// account domain.
    pub fn forget_saved_self_service_credentials(&mut self, username: &str) -> Result<(), Error> {
        if !self.credential_storage_enabled {
            return Ok(());
        }
        self.runtime
            .clear_saved_self_service_credentials(username)
            .map_err(|_| {
                Error::new(
                    Service::Auth(AuthDomain::SelfService),
                    ErrorCode::StorageUnavailable,
                )
            })
    }

    /// Returns the current local phase of the SelfService captcha challenge.
    /// Invalid or expired challenges are cleared and reported as
    /// `RestartRequired`; this query performs no network I/O.
    pub fn self_service_login_phase(&mut self) -> SelfServiceLoginPhase {
        match self.runtime.usereg_login_phase().as_str() {
            "captcha_ready" => SelfServiceLoginPhase::CaptchaReady,
            "refresh_required" => SelfServiceLoginPhase::RefreshRequired,
            _ => SelfServiceLoginPhase::RestartRequired,
        }
    }

    /// Refreshes the current captcha explicitly. A failed refresh never causes
    /// the previous image to be submitted again.
    pub async fn refresh_self_service_captcha(&mut self) -> Result<SelfServiceCaptcha, Error> {
        self.runtime.clear_usereg_failure_code();
        let captcha = self.runtime.refresh_usereg_captcha().await.map_err(|_| {
            usereg_error(
                &self.runtime,
                Service::Auth(AuthDomain::SelfService),
                ErrorCode::InteractionRequired,
                true,
            )
        })?;
        Ok(SelfServiceCaptcha {
            content_type: captcha.content_type,
            bytes: captcha.bytes,
        })
    }

    /// Submits the human-entered captcha and optional service SMS code once.
    /// The captcha/session is never replayed automatically after an error.
    pub async fn complete_self_service_login(
        &mut self,
        captcha_answer: String,
        sms_code: Option<String>,
    ) -> Result<SelfServiceLoginOutcome, Error> {
        if captcha_answer.trim().is_empty() {
            return Err(Error::new(
                Service::Auth(AuthDomain::SelfService),
                ErrorCode::InvalidInput,
            ));
        }
        if let Some(error) = identity_access_error(&self.runtime) {
            return Err(error);
        }
        self.runtime.clear_usereg_failure_code();
        match self
            .runtime
            .complete_usereg_login_with_result(captcha_answer, sms_code)
            .await
        {
            Ok((_, credentials_saved)) => match self.runtime.auth_status().self_service().state() {
                crate::auth::AccountAuthState::Authenticated => {
                    Ok(SelfServiceLoginOutcome::Authenticated {
                        status: self.runtime.auth_status().self_service().clone(),
                        credentials_saved,
                    })
                }
                crate::auth::AccountAuthState::NeedsInteraction
                | crate::auth::AccountAuthState::Authenticating => {
                    Ok(SelfServiceLoginOutcome::NeedsInteraction)
                }
                _ => Err(Error::new(
                    Service::Auth(AuthDomain::SelfService),
                    ErrorCode::InvalidResponse,
                )),
            },
            Err(_) if self.runtime.usereg_login_phase() == "refresh_required" => Err(Error::new(
                Service::Auth(AuthDomain::SelfService),
                ErrorCode::InvalidInput,
            )),
            Err(_) => Err(usereg_error(
                &self.runtime,
                Service::Auth(AuthDomain::SelfService),
                ErrorCode::OutcomeUnconfirmed,
                true,
            )),
        }
    }

    /// Cancels only an unfinished SelfService captcha flow.
    pub fn cancel_self_service_login(&mut self) {
        self.runtime.cancel_usereg_login();
    }

    /// Explicitly closes every authenticated service session in this client.
    pub fn logout_all(&mut self) -> Result<AuthStatus, Error> {
        if let Some(username) = self.runtime.auth_status().identity().username() {
            self.service_cache.clear_account(username);
        }
        self.invalidate_learn_references();
        self.invalidate_service_hall_references();
        self.invalidate_library_references();
        self.invalidate_classroom_references();
        self.runtime
            .logout()
            .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
        Ok(self.runtime.auth_status())
    }

    /// Logs out Identity and all service proofs derived from it. A selected
    /// SelfService account remains visible as expired because its shared
    /// Identity/WebVPN access route is no longer available.
    pub fn logout_identity(&mut self) -> Result<AuthStatus, Error> {
        if let Some(username) = self.runtime.auth_status().identity().username() {
            self.service_cache.clear_account(username);
        }
        self.invalidate_learn_references();
        self.invalidate_service_hall_references();
        self.invalidate_library_references();
        self.invalidate_classroom_references();
        self.runtime
            .logout_identity()
            .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))
    }

    /// Logs out only the independent SelfService account. Identity and its
    /// shared access transport remain usable.
    pub fn logout_self_service(&mut self) -> AuthStatus {
        self.runtime.logout_self_service()
    }

    /// Borrows the read-only online service-hall API.
    pub fn service_hall(&mut self) -> ServiceHallClient<'_> {
        let owner = self.instance_id;
        ServiceHallClient {
            runtime: &mut self.runtime,
            owner,
        }
    }

    /// Borrows Registrar schedule, grade, and exam reads from this runtime.
    pub fn registrar(&mut self) -> RegistrarClient<'_> {
        RegistrarClient {
            runtime: &mut self.runtime,
            cache_source: if self.remove_cache_on_drop {
                ReadSource::ClientCache
            } else {
                ReadSource::PersistentCache
            },
        }
    }

    /// Borrows an account-bound daily overview from the shared Rust runtime.
    /// Cache-only reads never create a service session or send a request.
    /// Direct runtime access for the `ffi-compat` bridge (`ClientHandle`).
    #[cfg(feature = "ffi-compat")]
    #[doc(hidden)]
    pub fn runtime(&self) -> &CampusRuntime {
        &self.runtime
    }

    #[cfg(not(feature = "ffi-compat"))]
    pub(crate) fn runtime(&self) -> &CampusRuntime {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut CampusRuntime {
        &mut self.runtime
    }

    pub(crate) fn local_read_hub(
        &self,
    ) -> std::sync::Arc<crate::api::runtime::local_read::LocalReadHub> {
        self.runtime.local_read_hub()
    }

    pub(crate) fn shared_transport(&self) -> crate::CampusHttpTransport {
        self.runtime.shared_transport()
    }

    /// Borrows authentication state and account-specific login flows.
    pub fn auth(&mut self) -> crate::auth_client::AuthClient<'_> {
        crate::auth_client::AuthClient::new(self)
    }

    pub fn overview(&mut self) -> OverviewClient<'_> {
        OverviewClient {
            runtime: &mut self.runtime,
            cache_source: if self.remove_cache_on_drop {
                ReadSource::ClientCache
            } else {
                ReadSource::PersistentCache
            },
        }
    }

    /// Borrows read-only library directory, opening-window, seat, and socket
    /// queries through this client's shared runtime and transport.
    pub fn library(&mut self) -> LibraryClient<'_> {
        LibraryClient {
            runtime: &mut self.runtime,
            owner: self.instance_id,
            cache_source: if self.remove_cache_on_drop {
                ReadSource::ClientCache
            } else {
                ReadSource::PersistentCache
            },
        }
    }

    /// Borrows read-only classroom directory and weekly availability reads.
    pub fn classrooms(&mut self) -> ClassroomsClient<'_> {
        ClassroomsClient {
            runtime: &mut self.runtime,
            owner: self.instance_id,
            cache_source: if self.remove_cache_on_drop {
                ReadSource::ClientCache
            } else {
                ReadSource::PersistentCache
            },
        }
    }

    /// Borrows read-only campus-card account and transaction operations.
    pub fn campus_card(&mut self) -> CampusCardClient<'_> {
        CampusCardClient {
            runtime: &mut self.runtime,
            cache_source: if self.remove_cache_on_drop {
                ReadSource::ClientCache
            } else {
                ReadSource::PersistentCache
            },
        }
    }

    /// Borrows read-only electricity remainder and payment-history reads.
    pub fn electricity(&mut self) -> ElectricityClient<'_> {
        ElectricityClient {
            runtime: &mut self.runtime,
            cache_source: if self.remove_cache_on_drop {
                ReadSource::ClientCache
            } else {
                ReadSource::PersistentCache
            },
        }
    }

    /// Borrows the read-only physical-education test report.
    pub fn physical_exam(&mut self) -> PhysicalExamClient<'_> {
        PhysicalExamClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only degree-program completion report.
    pub fn program(&mut self) -> ProgramClient<'_> {
        ProgramClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only teaching-evaluation questionnaire list.
    pub fn assessment(&mut self) -> AssessmentClient<'_> {
        AssessmentClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only e-invoice list and document reads.
    pub fn invoice(&mut self) -> InvoiceClient<'_> {
        InvoiceClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only bank payroll and graduate-income statements.
    pub fn bank(&mut self) -> BankClient<'_> {
        BankClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only per-course score lookup.
    pub fn course_score(&mut self) -> CourseScoreClient<'_> {
        CourseScoreClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only sports-venue resources and reservation records.
    pub fn sports(&mut self) -> SportsClient<'_> {
        SportsClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only course-reserve textbook catalogue.
    pub fn reserves(&mut self) -> ReservesClient<'_> {
        ReservesClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only CAB study-room catalogue and the account's own
    /// reservations.
    pub fn library_room(&mut self) -> LibraryRoomClient<'_> {
        LibraryRoomClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows school-wide and academic-term calendar reads.
    pub fn calendar(&mut self) -> CalendarClient<'_> {
        CalendarClient {
            runtime: &mut self.runtime,
        }
    }

    /// Borrows the read-only INFO news API. Article references are scoped to
    /// this client and its current link snapshot.
    pub fn news(&mut self) -> NewsClient<'_> {
        let client_id = self.instance_id;
        NewsClient {
            runtime: &mut self.runtime,
            client_id,
            cache_source: if self.remove_cache_on_drop {
                ReadSource::ClientCache
            } else {
                ReadSource::PersistentCache
            },
        }
    }

    /// Borrows the INFO Portal workbench, campus events, portal apps,
    /// department guide, news enhancements, and graduate `zhjw` facade.
    pub fn info_portal(&mut self) -> InfoPortalClient<'_> {
        InfoPortalClient {
            runtime: &mut self.runtime,
        }
    }

    /// hospital medicine search, library electronic resources navigation, and
    pub fn public_campus(&self) -> PublicCampusClient<'_> {
        PublicCampusClient {
            runtime: &self.runtime,
        }
    }

    /// Borrows the Learn course and student-assignment read API. References
    /// returned by this facade are scoped to this client and its latest reads.
    pub fn learn(&mut self) -> LearnClient<'_> {
        let client_id = self.instance_id;
        LearnClient {
            runtime: &mut self.runtime,
            client_id,
            cache_source: if self.remove_cache_on_drop {
                ReadSource::ClientCache
            } else {
                ReadSource::PersistentCache
            },
        }
    }

    /// Borrows the read-only API for the independently authenticated
    /// SelfService account.
    pub fn self_service(&mut self) -> SelfServiceClient<'_> {
        let client_id = self.instance_id;
        SelfServiceClient {
            runtime: &mut self.runtime,
            client_id,
        }
    }

    /// Borrows local campus-network observations. Portal status does not
    /// create an Auth session and cannot identify Tsinghua Secure by itself.
    pub fn network(&mut self) -> NetworkClient<'_> {
        let owner = self.instance_id;
        NetworkClient {
            runtime: &mut self.runtime,
            owner,
            profiles: &mut self.network_profiles,
        }
    }

    fn invalidate_learn_references(&mut self) {
        self.runtime.local_read_hub.invalidate_learn_generations();
    }

    fn invalidate_service_hall_references(&mut self) {
        self.runtime.local_read_hub.bump_service_hall_phase_generation();
    }

    fn invalidate_library_references(&mut self) {
        self.runtime.local_read_hub.invalidate_library_generations();
    }

    fn invalidate_classroom_references(&mut self) {
        self.runtime.local_read_hub.invalidate_classroom_generations();
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if self.remove_cache_on_drop {
            let _ = fs::remove_dir_all(&self.cache_root);
        }
    }
}

/// Online service-hall operations borrowed from one client runtime.
pub struct ServiceHallClient<'client> {
    runtime: &'client mut CampusRuntime,
    owner: uuid::Uuid,
}

impl ServiceHallClient<'_> {
    /// Reads the pending workflow list according to the requested cache policy.
    pub async fn pending(
        &mut self,
        policy: ServiceHallReadPolicy,
    ) -> Result<ReadResult<PendingTasks>, Error> {
        match policy {
            ServiceHallReadPolicy::CacheOnly => self.runtime.cached_thos_pending(),
            ServiceHallReadPolicy::PreferFreshCache => self.runtime.read_thos_pending(false).await,
            ServiceHallReadPolicy::Refresh => self.runtime.read_thos_pending(true).await,
        }
    }

    /// Reads the complete read-only service catalogue.
    pub async fn services(
        &mut self,
        policy: ServiceHallReadPolicy,
    ) -> Result<ReadResult<ServiceDirectory>, Error> {
        let dto = match policy {
            ServiceHallReadPolicy::CacheOnly => self.runtime.cached_thos_services()?,
            ServiceHallReadPolicy::PreferFreshCache => self
                .runtime
                .load_thos_services(false)
                .await
                .map_err(|_| service_hall_failure(self.runtime))?,
            ServiceHallReadPolicy::Refresh => self
                .runtime
                .load_thos_services(true)
                .await
                .map_err(|_| service_hall_failure(self.runtime))?,
        };
        map_service_hall_directory(dto)
    }

    /// Searches and filters the online service catalogue using validated
    /// server-side category/unit filters and/or client-side keyword predicates.
    pub async fn search_services(
        &mut self,
        filter: crate::thos::ThosServiceFilter,
        force_refresh: bool,
    ) -> Result<ReadResult<ServiceDirectory>, Error> {
        let dto = self
            .runtime
            .search_thos_services(filter, force_refresh)
            .await
            .map_err(|_| service_hall_failure(self.runtime))?;
        map_service_hall_directory(dto)
    }

    /// Reads one of the fixed read-only task views.
    pub async fn tasks(
        &mut self,
        view: TaskView,
        policy: ServiceHallReadPolicy,
    ) -> Result<ReadResult<WorkflowTaskList>, Error> {
        if view == TaskView::Phases {
            let fresh_cache = self
                .runtime
                .thos_task_list_cache_is_fresh(view.runtime_key());
            if matches!(policy, ServiceHallReadPolicy::Refresh)
                || (matches!(policy, ServiceHallReadPolicy::PreferFreshCache) && !fresh_cache)
            {
                let _ = self.runtime.local_read_hub.bump_service_hall_phase_generation();
            }
        }
        let dto = match policy {
            ServiceHallReadPolicy::CacheOnly => {
                self.runtime.cached_thos_task_list(view.runtime_key())?
            }
            ServiceHallReadPolicy::PreferFreshCache => self
                .runtime
                .load_thos_task_list(view.runtime_key().to_owned(), false)
                .await
                .map_err(|_| service_hall_failure(self.runtime))?,
            ServiceHallReadPolicy::Refresh => self
                .runtime
                .load_thos_task_list(view.runtime_key().to_owned(), true)
                .await
                .map_err(|_| service_hall_failure(self.runtime))?,
        };
        let phase_gen = self.runtime.local_read_hub.service_hall_phase_generation();
        map_service_hall_tasks(dto, view, self.owner, phase_gen)
    }

    /// Reads detailed stages for a workflow selected from this Client's
    /// current complete phased-task list.
    pub async fn phase_details(
        &mut self,
        reference: &WorkflowTaskRef,
        policy: ServiceHallReadPolicy,
    ) -> Result<ReadResult<PhaseDetails>, Error> {
        if !reference.belongs_to(
            self.owner,
            self.runtime.local_read_hub.service_hall_phase_generation(),
        ) {
            return Err(Error::new(Service::ServiceHall, ErrorCode::ContextMismatch));
        }
        if self.runtime.auth_status().identity().state() != AccountAuthState::Authenticated {
            return Err(service_hall_failure(self.runtime));
        }
        if !self
            .runtime
            .thos_task_list_cache_is_fresh(TaskView::Phases.runtime_key())
        {
            return Err(Error::new(Service::ServiceHall, ErrorCode::ContextMismatch));
        }
        let dto = match policy {
            ServiceHallReadPolicy::CacheOnly => {
                self.runtime.cached_thos_phase_steps(reference.selector())?
            }
            ServiceHallReadPolicy::PreferFreshCache => self
                .runtime
                .load_thos_phase_steps(reference.selector().to_owned(), false)
                .await
                .map_err(|_| service_hall_failure(self.runtime))?,
            ServiceHallReadPolicy::Refresh => self
                .runtime
                .load_thos_phase_steps(reference.selector().to_owned(), true)
                .await
                .map_err(|_| service_hall_failure(self.runtime))?,
        };
        map_service_hall_phase_details(dto, reference)
    }

    pub async fn task_history(
        &mut self,
        proc_inst_id: String,
    ) -> Result<crate::api::thos::ThosTaskHistoryDto, Error> {
        self.runtime.load_thos_task_history(proc_inst_id).await
    }

    pub async fn collected_services(
        &mut self,
    ) -> Result<crate::api::thos::ThosCollectedServicesDto, Error> {
        self.runtime.load_thos_collected_services().await
    }

    pub async fn filter_metadata(
        &mut self,
    ) -> Result<crate::api::thos::ThosFilterMetadataDto, Error> {
        self.runtime.load_thos_filter_metadata().await
    }

    pub async fn service_reminder(
        &mut self,
        service_id: String,
    ) -> Result<crate::api::thos::ThosServiceReminderDto, Error> {
        self.runtime.load_thos_service_reminder(service_id).await
    }

    pub async fn set_service_collected(
        &mut self,
        service_id: String,
        collected: bool,
    ) -> Result<(), Error> {
        self.runtime
            .set_thos_service_collected(service_id, collected)
            .await
    }

    pub async fn abort_task(&mut self, proc_inst_id: String) -> Result<(), Error> {
        self.runtime.abort_thos_task(proc_inst_id).await
    }

    pub async fn delete_draft(&mut self, proc_inst_id: String) -> Result<(), Error> {
        self.runtime.delete_thos_draft(proc_inst_id).await
    }

    pub async fn mark_unread_read(
        &mut self,
        proc_inst_id: String,
        workitem_id: String,
    ) -> Result<(), Error> {
        self.runtime
            .mark_thos_unread_read(proc_inst_id, workitem_id)
            .await
    }

    pub async fn mark_all_unread_read(&mut self) -> Result<(), Error> {
        self.runtime.mark_all_thos_unread_read().await
    }

    pub async fn submit_service_comment(
        &mut self,
        service_id: String,
        proc_inst_id: String,
        score: u32,
        content: String,
    ) -> Result<(), Error> {
        self.runtime
            .submit_thos_service_comment(service_id, proc_inst_id, score, content)
            .await
    }
}

/// Read-only per-course score lookup.
///
/// The lookup is read live on every call and never served from a cached copy:
/// a grade can be revised by the registrar at any time, so a retained value
/// would present a superseded result as current.
///
/// The account's own student id, which the service's query also needs, is
/// derived inside the Runtime from the proven identity; it is not a parameter
/// here and never appears in the result.
pub struct CourseScoreClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl CourseScoreClient<'_> {
    /// Looks up one course result by the caller's course number.
    ///
    /// The course number is validated before any request, so a value this
    /// client will not send is reported as invalid input rather than becoming a
    /// service-side query.
    pub async fn lookup(&mut self, course_id: &str) -> Result<ReadResult<CourseScore>, Error> {
        let dto = self
            .runtime
            .load_course_score_result(course_id)
            .await
            .map_err(|_| course_score_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::CourseScore,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            false,
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(
            CourseScore::from_parts(dto.name, dto.credit, dto.grade),
            metadata,
        ))
    }
}

/// Read-only classroom operations backed by this client's shared runtime.
pub struct ClassroomsClient<'client> {
    runtime: &'client mut CampusRuntime,
    owner: uuid::Uuid,
    cache_source: ReadSource,
}

impl ClassroomsClient<'_> {
    /// Reads the validated building directory with its actual cache metadata.
    pub async fn buildings(&mut self) -> Result<ReadResult<ClassroomBuildings>, Error> {
        self.buildings_with_policy(ReadPolicy::PreferFreshCache).await
    }

    pub async fn buildings_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<ClassroomBuildings>, Error> {
        let dto = self
            .runtime
            .load_classroom_buildings_result_with_policy(to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::Classrooms, ErrorCode::CacheMiss)
                } else {
                    classrooms_failure(self.runtime)
                }
            })?;
        let metadata = cached_read_metadata(
            Service::Classrooms,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        let signature: Vec<(String, u32)> = dto
            .buildings
            .iter()
            .map(|b| (b.name.clone(), b.week_number))
            .collect();
        let generation = self
            .runtime
            .local_read_hub
            .record_classroom_generation(signature);
        let buildings = map_classroom_building_records(dto.buildings, self.owner, generation)?;
        Ok(ReadResult::new(
            ClassroomBuildings::new(buildings),
            metadata,
        ))
    }

    /// Reads one building's verified weekly matrix.
    pub async fn availability(
        &mut self,
        building: &BuildingRef,
        week: ClassroomWeekSelection,
    ) -> Result<ReadResult<ClassroomAvailability>, Error> {
        if !building.belongs_to(
            self.owner,
            self.runtime.local_read_hub.classroom_generation(),
        ) {
            return Err(Error::new(Service::Classrooms, ErrorCode::ContextMismatch));
        }
        let requested_week = match week {
            ClassroomWeekSelection::BuildingDefault => building.default_week,
            ClassroomWeekSelection::Week(week) => week,
        };
        let dto = self
            .runtime
            .load_classroom_state(building.index, requested_week.get())
            .await
            .map_err(|_| classrooms_failure(self.runtime))?;
        let availability = map_classroom_availability(dto, building.clone(), requested_week)?;
        Ok(ReadResult::new(availability, live_read_metadata()))
    }

    /// Reads the authenticated user's classroom booking applications (`我的教室借用申请`).
    pub async fn my_applications(
        &mut self,
    ) -> Result<crate::classroom_read::ClassroomApplicationList, Error> {
        self.runtime
            .load_my_classroom_applications()
            .await
            .map_err(|_| classrooms_failure(self.runtime))
    }
}

/// Read-only physical-education test results.
///
/// The service's own "no result" answer is a successful read, so an empty
/// report is reported as data rather than as an error.
pub struct PhysicalExamClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl PhysicalExamClient<'_> {
    /// Reads the validated physical-education report.
    pub async fn result(&mut self) -> Result<ReadResult<PhysicalExamReport>, Error> {
        let dto = self
            .runtime
            .load_physical_exam_result()
            .await
            .map_err(|_| physical_exam_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::PhysicalExam,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(dto.report, metadata))
    }
}

/// Read-only degree-program completion report.
///
/// The report is read live on every call and never served from a cached copy,
/// so a failed live read is reported as a failure rather than as a stale
/// report.
pub struct ProgramClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl ProgramClient<'_> {
    /// Reads the plan-wide completion report.
    pub async fn completion(&mut self) -> Result<ReadResult<ProgramCompletion>, Error> {
        let dto = self
            .runtime
            .load_program_completion_result()
            .await
            .map_err(|_| program_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Program,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(dto.report, metadata))
    }
}

/// Read-only sports-venue resources and reservation records.
///
/// Both reads go live on every call and are never served from a cached copy: a
/// venue's availability changes minute by minute and a reservation list is a
/// booking state, so a retained copy would present a taken court as free or a
/// cancelled booking as live.
pub struct SportsClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl SportsClient<'_> {
    /// Reads one venue's limits, configured phone number, and slot list for one
    /// `YYYY-MM-DD` date.
    ///
    /// `gym_id` and `item_id` must be digit strings and `date` a real calendar
    /// day; a value that is not is refused before any request, so caller text
    /// never becomes a service-side filter.
    pub async fn resources(
        &mut self,
        gym_id: &str,
        item_id: &str,
        date: &str,
    ) -> Result<ReadResult<SportsResources>, Error> {
        let dto = self
            .runtime
            .load_sports_resources_result(gym_id, item_id, date)
            .await
            .map_err(|_| sports_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Sports,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(dto.resources, metadata))
    }

    /// Reads the account's unpaid reservations followed by its paid ones.
    pub async fn records(&mut self) -> Result<ReadResult<Vec<SportsReservationRecord>>, Error> {
        let dto = self
            .runtime
            .load_sports_records_result()
            .await
            .map_err(|_| sports_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Sports,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(dto.records, metadata))
    }

    /// Reads the booking form's own image challenge.
    ///
    /// The image is a read on the already-proved venue session, so it may be
    /// repeated — a person whose first image was unreadable asks for another.
    /// Only a verified bounded raster image is returned; a login page or an
    /// error document arriving with HTTP 200 is a failure rather than an image.
    pub async fn captcha(&mut self) -> Result<SportsCaptcha, Error> {
        self.runtime.clear_sports_failure_code();
        self.runtime
            .load_sports_captcha()
            .await
            .map_err(|_| sports_failure(self.runtime))
    }

    /// Places one booking of a slot the caller's most recent slot read returned.
    ///
    /// The slot is named by the opaque selector carried on the
    /// [`crate::sports_read::SportsResource`] — never by the venue's own booking
    /// hash — so the hash, the venue and item identifiers, the date and the cost
    /// all come from that same read and must belong to one account's one slot
    /// list.  The contact number is the one the venue itself reported for the
    /// account, so a caller cannot make the venue call a third party.
    ///
    /// `captcha` is a person's own transcription of the image
    /// [`Self::captcha`] returned.  This SDK never invents, guesses, re-reads or
    /// retries one, because each attempt against the venue is a distinct order
    /// attempt.
    ///
    /// The order is dispatched **exactly once**:
    ///
    /// * the venue answered its own acceptance message — the booking is placed;
    /// * the venue worded a refusal — [`ErrorCode::AuthenticationRejected`], a
    ///   definite "nothing was booked";
    /// * the answer could not be read, or the request left without one —
    ///   [`ErrorCode::OutcomeUnconfirmed`].
    ///
    /// The last case is never resolved by calling this again: an order whose
    /// answer was lost may already be in effect.  A caller learns what the
    /// account now holds by re-reading [`Self::records`].
    pub async fn make_order(&mut self, selector: &str, captcha: &str) -> Result<(), Error> {
        self.runtime.clear_sports_failure_code();
        self.runtime
            .book_sports_slot(selector.to_owned(), captcha.to_owned())
            .await
            .map_err(|_| sports_failure(self.runtime))?;
        Ok(())
    }

    /// Withdraws one reservation the caller's most recent reservation read
    /// returned.
    ///
    /// The reservation is named by the opaque selector the read minted, never by
    /// the venue's own booking identifier.  No client has ever observed this
    /// route's refusal wording, so a readable answer that is not affirmative is
    /// [`ErrorCode::OutcomeUnconfirmed`] rather than a refusal — and, as with
    /// the order, an unconfirmed outcome is never replayed.
    pub async fn unsubscribe(&mut self, selector: &str) -> Result<(), Error> {
        self.runtime.clear_sports_failure_code();
        self.runtime
            .cancel_sports_reservation(selector.to_owned())
            .await
            .map_err(|_| sports_failure(self.runtime))?;
        Ok(())
    }

    /// Reads sports-venue v2 (`/venue/site`) period availability
    /// (`/api/reserve/current/period`).
    #[allow(clippy::too_many_arguments)]
    pub async fn read_venue_period_availability(
        &mut self,
        scene_uuid: &str,
        site_uuid: &str,
        site_type: &str,
        start_date: &str,
        end_date: &str,
        start_time: &str,
        end_time: &str,
    ) -> Result<Vec<crate::sports_read::VenuePeriodSlot>, Error> {
        self.runtime.ensure_sports_venue_ready().await?;
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        adapter
            .read_venue_period_availability(
                scene_uuid, site_uuid, site_type, start_date, end_date, start_time, end_time,
            )
            .await
            .map_err(crate::client_extra::map_sports_read_error)
    }

    /// Reads sports-venue v2 personal credit-score records
    /// (`/api/user/getUserCredit`).
    pub async fn read_venue_user_credit(
        &mut self,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<crate::sports_read::VenueCreditRecord>, Error> {
        self.runtime.ensure_sports_venue_ready().await?;
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        adapter
            .read_venue_user_credit(page_num, page_size)
            .await
            .map_err(crate::client_extra::map_sports_read_error)
    }

    /// Reads sports-venue v2 historical reservation records
    /// (`/api/reserve/historyRecord`).
    pub async fn read_venue_history_records(
        &mut self,
        year: &str,
        start_date: &str,
        end_date: &str,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<crate::sports_read::VenueHistoryRecord>, Error> {
        self.runtime.ensure_sports_venue_ready().await?;
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        adapter
            .read_venue_history_records(year, start_date, end_date, page_num, page_size)
            .await
            .map_err(crate::client_extra::map_sports_read_error)
    }

    /// Reads live sports-venue v2 `(scene_uuid, site_uuid, site_type)` samples for `date`.
    pub async fn read_venue_scene_samples(
        &mut self,
        date: &str,
    ) -> Result<Vec<(String, String, String)>, Error> {
        self.runtime.ensure_sports_venue_ready().await?;
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        adapter
            .read_venue_scene_samples(date)
            .await
            .map_err(crate::client_extra::map_sports_read_error)
    }

    /// Submits a one-shot sports-venue v2 reservation
    /// (`POST /api/reserve/addReserve`).
    pub async fn venue_add_reserve(
        &mut self,
        req: &crate::sports_write::VenueAddReserveRequest,
    ) -> Result<crate::sports_write::VenueAddReserveReceipt, Error> {
        self.runtime.ensure_sports_venue_ready().await?;
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        let token = adapter
            .venue_token()
            .map(str::to_owned)
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        let write_adapter = adapter
            .write_adapter()
            .map_err(crate::client_extra::map_sports_write_error)?;
        write_adapter
            .venue_add_reserve(&token, req)
            .await
            .map_err(crate::client_extra::map_sports_write_error)
    }

    /// Cancels a sports-venue v2 reservation
    /// (`POST /api/reserve/cancelReserve`).
    pub async fn venue_cancel_reserve(
        &mut self,
        resv_uuid: &str,
    ) -> Result<crate::sports_write::VenueCancelReserveReceipt, Error> {
        self.runtime.ensure_sports_venue_ready().await?;
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        let token = adapter
            .venue_token()
            .map(str::to_owned)
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        let write_adapter = adapter
            .write_adapter()
            .map_err(crate::client_extra::map_sports_write_error)?;
        write_adapter
            .venue_cancel_reserve(&token, resv_uuid)
            .await
            .map_err(crate::client_extra::map_sports_write_error)
    }
}

/// Read-only course-reserve textbook catalogue.
///
/// Both reads go live on every call and are never served from a cached copy: a
/// holding can change between requests, so a retained catalogue would present a
/// withdrawn book as available.  A book reference only resolves against the
/// search this client most recently completed.
pub struct ReservesClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl ReservesClient<'_> {
    /// The one-based page range the service accepts through this client.
    pub const MAX_PAGE: u32 = crate::reserves_read::MAX_RESERVES_PAGE;

    /// Searches the catalogue for one book name.
    ///
    /// `book_name` is the caller's own text; it is validated and encoded inside
    /// Rust with the service's own private escape scheme, so a value that cannot
    /// be sent is refused before any request.  A page that did not carry the
    /// service's own result counter is reported as a failure, never as an empty
    /// catalogue.
    pub async fn search(
        &mut self,
        book_name: &str,
        page: u32,
    ) -> Result<ReadResult<crate::reserves_read::ReservesSearch>, Error> {
        let dto = self
            .runtime
            .load_reserves_search_result(book_name, page)
            .await
            .map_err(|_| reserves_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Reserves,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(
            crate::reserves_read::ReservesSearch {
                books: dto.books,
                total: dto.total,
                page_count: dto.page_count,
                page: dto.page,
            },
            metadata,
        ))
    }

    /// Reads one catalogue book's detail page.
    ///
    /// The reference must come from this client's most recent [`Self::search`]
    /// result; a reference from an earlier search or a dropped session does not
    /// resolve.
    pub async fn detail(
        &mut self,
        reference: &crate::reserves_read::ReservesRef,
    ) -> Result<ReadResult<crate::reserves_read::ReservesBookDetail>, Error> {
        let dto = self
            .runtime
            .load_reserves_detail_result(reference)
            .await
            .map_err(|_| reserves_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Reserves,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(dto.book, metadata))
    }
}

/// Read-only CAB study-room catalogue and the account's own reservations.
///
/// Both reads go live on every call and are never served from a cached copy: a
/// room can be withdrawn or reopened between requests, so a retained catalogue
/// would present an unusable room as reservable.  The reference reaches this
/// application through a campus identity login whose application id it takes
/// from a response; this client performs no such login, so an expired session is
/// reported as an authentication failure rather than answered with an empty
/// catalogue.
pub struct LibraryRoomClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl LibraryRoomClient<'_> {
    /// The widest reservation window this client will read, in days.
    pub const MAX_WINDOW_DAYS: i64 = crate::library_room_read::LIBRARY_ROOM_MAX_WINDOW_DAYS;

    /// Reads the reservable study-room catalogue.
    ///
    /// A response that did not carry the service's own envelope is reported as
    /// a failure, never as an empty catalogue.
    pub async fn catalog(
        &mut self,
    ) -> Result<ReadResult<crate::library_room_read::LibraryRoomCatalog>, Error> {
        let dto = self
            .runtime
            .load_library_room_catalog_result()
            .await
            .map_err(|_| library_room_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::LibraryRoom,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(
            crate::library_room_read::LibraryRoomCatalog {
                kinds: dto
                    .kinds
                    .into_iter()
                    .map(|kind| crate::library_room_read::LibraryRoomKind {
                        kind_id: kind.kind_id,
                        kind_name: kind.kind_name,
                        rooms: kind
                            .rooms
                            .into_iter()
                            .map(|room| crate::library_room_read::LibraryRoom {
                                device_id: room.device_id,
                                name: room.name,
                                min_reserve_minutes: room.min_reserve_minutes,
                            })
                            .collect(),
                    })
                    .collect(),
            },
            metadata,
        ))
    }

    /// Reads the account's own reservations for one bounded window.
    ///
    /// Both dates are `YYYY-MM-DD`.  The window is validated inside Rust before
    /// any request, so a reversed, malformed, or over-wide window is refused
    /// without costing a handoff.  An empty list is only ever the service's own
    /// answer that the window holds nothing.
    pub async fn records(
        &mut self,
        begin: &str,
        end: &str,
    ) -> Result<ReadResult<Vec<crate::library_room_read::LibraryRoomRecord>>, Error> {
        let dto = self
            .runtime
            .load_library_room_records_result(begin, end)
            .await
            .map_err(|_| library_room_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::LibraryRoom,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(
            dto.records
                .into_iter()
                .map(|record| crate::library_room_read::LibraryRoomRecord {
                    name: record.name,
                    device_name: record.device_name,
                    kind_name: record.kind_name,
                    date: record.date,
                    begin_time: record.begin_time,
                    end_time: record.end_time,
                    members: record
                        .members
                        .into_iter()
                        .map(|member| crate::library_room_read::LibraryRoomMember {
                            name: member.name,
                        })
                        .collect(),
                    uuid: record.uuid,
                    resv_id: record.resv_id,
                    status: record.status,
                })
                .collect(),
            metadata,
        ))
    }

    /// Reads the signed-in CAB account profile (`GET /ic-web/auth/userInfo`),
    /// including the numeric `acc_no` required for bookings and email binding status.
    pub async fn account_info(
        &mut self,
    ) -> Result<crate::library_room_read::LibraryRoomAccountProfile, Error> {
        self.runtime
            .load_library_room_account_profile()
            .await
            .map_err(|_| library_room_failure(self.runtime))
    }

    /// Reads real-time study-room availability and existing bookings for a date
    /// (`GET /ic-web/reserve`).
    pub async fn availability(
        &mut self,
        date: &str,
        kind_id: Option<u64>,
        device_id: Option<u64>,
    ) -> Result<Vec<crate::library_room_read::LibraryRoomAvailability>, Error> {
        self.runtime
            .load_library_room_availability(
                date,
                kind_id,
                device_id,
                crate::library_room_write::LIBRARY_ROOM_DEFAULT_SYS_KIND,
            )
            .await
            .map_err(|_| library_room_failure(self.runtime))
    }

    /// Searches CAB member accounts by name or student ID (`GET /ic-web/account/getMembers`).
    pub async fn search_members(
        &mut self,
        query: &str,
    ) -> Result<Vec<crate::library_room_read::LibraryRoomMemberCandidate>, Error> {
        self.runtime
            .search_library_room_members(query)
            .await
            .map_err(|_| library_room_failure(self.runtime))
    }

    /// Updates the signed-in CAB account's email and/or phone (`POST /ic-web/account/update`).
    pub async fn update_contact(
        &mut self,
        request: &crate::library_room_write::LibraryRoomUpdateContactRequest,
    ) -> Result<(), Error> {
        let adapter = self
            .runtime
            .ensure_library_room_write_ready()
            .await
            .map_err(crate::client_extra::map_library_room_write_error)?;
        adapter
            .update_contact(request)
            .await
            .map_err(crate::client_extra::map_library_room_write_error)
    }

    /// Submits a one-shot CAB study-room reservation (`POST /ic-web/reserve`).
    ///
    /// When `request.applicant_acc_no == 0`, the authenticated account's `accNo`
    /// from `/ic-web/auth/userInfo` is populated automatically.
    pub async fn book_room(
        &mut self,
        request: &crate::library_room_write::LibraryRoomBookRequest,
    ) -> Result<crate::library_room_write::LibraryRoomBookReceipt, Error> {
        let adapter = self
            .runtime
            .ensure_library_room_write_ready()
            .await
            .map_err(crate::client_extra::map_library_room_write_error)?;
        let mut effective = request.clone();
        if effective.applicant_acc_no == 0 {
            let acc_no = match self.runtime.cached_library_room_acc_no().filter(|&n| n > 0) {
                Some(n) => n,
                None => self.account_info().await?.acc_no,
            };
            effective.applicant_acc_no = acc_no;
            if effective.member_acc_nos.is_empty() {
                effective.member_acc_nos.push(acc_no);
            } else if !effective.member_acc_nos.contains(&acc_no) {
                effective.member_acc_nos.insert(0, acc_no);
            }
        }
        adapter
            .book_room(&effective)
            .await
            .map_err(crate::client_extra::map_library_room_write_error)
    }

    /// Cancels an existing CAB study-room reservation
    /// (`POST /ic-web/reserve/delete`).
    pub async fn cancel_room_reservation(
        &mut self,
        request: &crate::library_room_write::LibraryRoomCancelRequest,
    ) -> Result<crate::library_room_write::LibraryRoomCancelReceipt, Error> {
        let adapter = self
            .runtime
            .ensure_library_room_write_ready()
            .await
            .map_err(crate::client_extra::map_library_room_write_error)?;
        adapter
            .cancel_room_reservation(request)
            .await
            .map_err(crate::client_extra::map_library_room_write_error)
    }
}

/// Maps one study-room failure to its stable code.
///
/// The adapter's own diagnostic is checked first so an expired session is
/// distinguishable from a changed deployment.  A response that did not carry
/// the service's envelope, or a record missing a field the service sent, is
/// `InvalidResponse` rather than an empty catalogue — the reference answers
/// that shape from a mock, which is exactly what must not happen here.
fn identity_state_failure_code(
    runtime: &CampusRuntime,
    target: Option<crate::api::runtime::ServiceSecondFactorTarget>,
    authenticated_fallback: ErrorCode,
) -> ErrorCode {
    if runtime.has_pending_service_second_factor_for(target) {
        return ErrorCode::InteractionRequired;
    }
    match runtime.auth_status().identity().state() {
        AccountAuthState::SignedOut | AccountAuthState::RestoredUnverified => {
            ErrorCode::SessionRequired
        }
        AccountAuthState::Expired => ErrorCode::SessionExpired,
        AccountAuthState::NeedsInteraction => ErrorCode::InteractionRequired,
        AccountAuthState::Authenticating => ErrorCode::InteractionInProgress,
        AccountAuthState::Authenticated => authenticated_fallback,
    }
}

fn library_room_failure(runtime: &CampusRuntime) -> Error {
    if runtime.has_pending_service_second_factor_for(Some(
        crate::api::runtime::ServiceSecondFactorTarget::LibraryRoom,
    )) {
        return Error::new(Service::LibraryRoom, ErrorCode::InteractionRequired);
    }
    if let Some(diagnostic) = runtime.last_library_room_failure_code() {
        let code = match diagnostic {
            "library_room_auth_required" => ErrorCode::SessionExpired,
            "library_room_config" | "library_room_window" => ErrorCode::InvalidInput,
            "library_room_network" => ErrorCode::NetworkUnavailable,
            "library_room_origin" | "library_room_path" => ErrorCode::RedirectRefused,
            "library_room_http" | "library_room_deployment" => ErrorCode::ServiceUnavailable,
            "library_room_mapping_rejected" => ErrorCode::RedirectRefused,
            "library_room_size" => ErrorCode::IncompleteResult,
            // The service's own envelope refusal comes with its own status
            // number.  It is a real answer, so the capability is closed for this
            // account rather than the service being unreachable.
            "library_room_rejected" => ErrorCode::NotAvailable,
            _ => ErrorCode::InvalidResponse,
        };
        return Error::new(Service::LibraryRoom, code);
    }
    Error::new(
        Service::LibraryRoom,
        identity_state_failure_code(
            runtime,
            Some(crate::api::runtime::ServiceSecondFactorTarget::LibraryRoom),
            ErrorCode::ServiceUnavailable,
        ),
    )
}

/// Read-only teaching-evaluation questionnaire list.
///
/// The list is read live on every call and never served from a cached copy: it
/// is only rendered while the questionnaire window is open, so a retained list
/// would present a closed window as outstanding work.
pub struct AssessmentClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl AssessmentClient<'_> {
    /// Reads the courses awaiting a teaching evaluation.
    pub async fn list(&mut self) -> Result<ReadResult<AssessmentList>, Error> {
        let dto = self
            .runtime
            .load_assessment_list_result()
            .await
            .map_err(|_| assessment_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Assessment,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        let items = dto
            .items
            .into_iter()
            .map(|item| AssessmentItem {
                name: item.name,
                evaluated: item.evaluated,
                reference: item.reference,
            })
            .collect();
        Ok(ReadResult::new(AssessmentList { items }, metadata))
    }

    /// Reads one questionnaire's questions and current answers.
    ///
    /// `reference` must come from this Client's latest [`AssessmentClient::list`]
    /// result.  The service's submission state stays inside the runtime: what
    /// comes back is a display copy, and what a caller sends back later is an
    /// answer set, never a body.
    pub async fn form(&mut self, reference: &AssessmentRef) -> Result<AssessmentFormView, Error> {
        self.runtime
            .load_assessment_form_result(reference)
            .await
            .map(|dto| crate::api::runtime::form_view_from_dto(dto))
            .map_err(|_| assessment_failure(self.runtime))
    }

    /// Reads historical completed teaching evaluations (`历史评估查询`).
    pub async fn history_evaluations(
        &mut self,
    ) -> Result<crate::assessment_read::HistoryEvaluationList, Error> {
        self.runtime
            .load_history_evaluations()
            .await
            .map_err(|_| assessment_failure(self.runtime))
    }
}

/// Read-only e-invoice list and document reads.
///
/// The page is read live on every call and never served from a cached copy: a
/// retained page would present a superseded reimbursement state as the current
/// one.  A document reference is only resolvable against the list this client
/// most recently read through the same runtime.
pub struct InvoiceClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl InvoiceClient<'_> {
    /// The one-based page range the service accepts through this client.
    pub const MAX_PAGE: u32 = MAX_INVOICE_PAGE;

    /// The page size this client requests from the service.
    pub const PAGE_SIZE: u32 = INVOICE_PAGE_SIZE;

    /// Reads one page of issued e-invoices.
    ///
    /// `page` is one-based and bounded by [`InvoiceClient::MAX_PAGE`]; a page
    /// outside that range is refused before any request.
    pub async fn list(&mut self, page: u32) -> Result<ReadResult<InvoicePage>, Error> {
        let dto = self
            .runtime
            .load_invoice_list_result(page)
            .await
            .map_err(|_| invoice_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Invoice,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        let records = dto
            .records
            .into_iter()
            .map(|record| InvoiceRecord {
                business_no: record.business_no,
                title: record.title,
                issuer_department: record.issuer_department,
                payment_item: record.payment_item,
                invoice_no: record.invoice_no,
                issued_on: record.issued_on,
                note: record.note,
                kind: record.kind,
                reimbursable: record.reimbursable,
                red_letter: record.red_letter,
                bill_amount_cents: record.bill_amount_cents,
                invoice_amount_cents: record.invoice_amount_cents,
                tax_amount_cents: record.tax_amount_cents,
                reference: record.reference,
            })
            .collect();
        Ok(ReadResult::new(
            InvoicePage {
                records,
                total: dto.total,
            },
            metadata,
        ))
    }

    /// Reads one page of issued e-invoices together with extended metadata
    /// (invoice code, payer/seller, check code, status, payment date/channel, etc.).
    pub async fn list_detailed(
        &mut self,
        page: u32,
    ) -> Result<
        ReadResult<(InvoicePage, Vec<crate::invoice_read::InvoiceExtendedDetails>)>,
        Error,
    > {
        let (dto, details) = self
            .runtime
            .load_invoice_list_detailed_result(page)
            .await
            .map_err(|_| invoice_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Invoice,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        let records = dto
            .records
            .into_iter()
            .map(|record| InvoiceRecord {
                business_no: record.business_no,
                title: record.title,
                issuer_department: record.issuer_department,
                payment_item: record.payment_item,
                invoice_no: record.invoice_no,
                issued_on: record.issued_on,
                note: record.note,
                kind: record.kind,
                reimbursable: record.reimbursable,
                red_letter: record.red_letter,
                bill_amount_cents: record.bill_amount_cents,
                invoice_amount_cents: record.invoice_amount_cents,
                tax_amount_cents: record.tax_amount_cents,
                reference: record.reference,
            })
            .collect();
        Ok(ReadResult::new(
            (
                InvoicePage {
                    records,
                    total: dto.total,
                },
                details,
            ),
            metadata,
        ))
    }

    /// Reads one invoice's document.
    ///
    /// The reference must come from this client's most recent [`Self::list`]
    /// result; a reference from an earlier page or from a dropped session does
    /// not resolve.
    pub async fn document(
        &mut self,
        reference: &InvoiceRef,
    ) -> Result<ReadResult<InvoiceDocument>, Error> {
        let dto = self
            .runtime
            .load_invoice_document_result(reference)
            .await
            .map_err(|_| invoice_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::Invoice,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        Ok(ReadResult::new(
            InvoiceDocument { bytes: dto.bytes },
            metadata,
        ))
    }
}

/// Read-only bank payroll and graduate-income statements.
///
/// Both are money statements, so every amount crosses this boundary as exact
/// integer cents and never through a floating-point type.  Each statement is
/// read live on every call and never served from a cached copy: a retained
/// statement would present a superseded disbursement as the current one.
pub struct BankClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl BankClient<'_> {
    /// Reads one payroll ledger: the years the service offers this account,
    /// then every receipt those years hold.
    ///
    /// The two ledgers are two path families on one campus host, so each needs
    /// its own read here; one ledger's read never reports the other's receipts.
    pub async fn ledger(
        &mut self,
        ledger: BankLedger,
    ) -> Result<ReadResult<BankPaymentLedger>, Error> {
        let dto = self
            .runtime
            .load_bank_payment_ledger_result(ledger)
            .await
            .map_err(|_| bank_payment_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::BankPayment,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        let months = dto
            .months
            .into_iter()
            .map(|month| crate::bank_read::BankReceiptMonth {
                month: month.month,
                receipts: month
                    .receipts
                    .into_iter()
                    .map(|receipt| BankReceiptRow {
                        department: receipt.department,
                        project: receipt.project,
                        usage: receipt.usage,
                        description: receipt.description,
                        bank: receipt.bank,
                        time: receipt.time,
                        total_cents: receipt.total_cents,
                        deduction_cents: receipt.deduction_cents,
                        actual_cents: receipt.actual_cents,
                        deposit_cents: receipt.deposit_cents,
                        cash_cents: receipt.cash_cents,
                    })
                    .collect(),
            })
            .collect();
        Ok(ReadResult::new(BankPaymentLedger { months }, metadata))
    }

    /// Reads one page of graduate-income records for a `YYYYMMDD` date range.
    ///
    /// Both bounds must be eight digits; a range that is not is refused before
    /// any request, so caller text never becomes a service-side filter.
    pub async fn graduate_income(
        &mut self,
        begin: &str,
        end: &str,
    ) -> Result<ReadResult<GraduateIncomePage>, Error> {
        let dto = self
            .runtime
            .load_graduate_income_result(begin, end)
            .await
            .map_err(|_| graduate_income_failure(self.runtime))?;
        let metadata = cached_read_metadata(
            Service::GraduateIncome,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            ReadSource::Live,
        )?;
        let records = dto
            .records
            .into_iter()
            .map(|record| GraduateIncomeRecord {
                id: record.id,
                year: record.year,
                month: record.month,
                date: record.date,
                year_month: record.year_month,
                name: record.name,
                department: record.department,
                before_tax_cents: record.before_tax_cents,
                after_tax_cents: record.after_tax_cents,
                tax_cents: record.tax_cents,
            })
            .collect();
        Ok(ReadResult::new(
            GraduateIncomePage {
                records,
                total: dto.total,
            },
            metadata,
        ))
    }

    /// Reads tuition payment information (`交费信息查询`).
    pub async fn tuition_payment_info(
        &mut self,
    ) -> Result<crate::bank_read::TuitionPaymentInfo, Error> {
        self.runtime
            .load_tuition_payment_info()
            .await
            .map_err(|_| bank_payment_failure(self.runtime))
    }

    /// Reads bound bank account information (`银行账号查询`, masked card numbers).
    pub async fn bank_account_info(
        &mut self,
    ) -> Result<crate::bank_read::BankAccountInfo, Error> {
        self.runtime
            .load_bank_account_info()
            .await
            .map_err(|_| bank_payment_failure(self.runtime))
    }

    /// Reads dormitory fee records (`住宿费查询`).
    pub async fn dorm_fee_info(&mut self) -> Result<crate::bank_read::DormFeeInfo, Error> {
        self.runtime
            .load_dorm_fee_info()
            .await
            .map_err(|_| bank_payment_failure(self.runtime))
    }

    /// Reads graduate income summary (`研究生收入汇总`).
    pub async fn graduate_income_summary(
        &mut self,
    ) -> Result<crate::bank_read::GraduateIncomeSummary, Error> {
        self.runtime
            .load_graduate_income_summary()
            .await
            .map_err(|_| bank_payment_failure(self.runtime))
    }

    /// Reads comprehensive finance portal summary (`财务信息综合查询`).
    pub async fn finance_comprehensive_summary(
        &mut self,
    ) -> Result<crate::bank_read::FinanceComprehensiveSummary, Error> {
        self.runtime
            .load_finance_comprehensive_summary()
            .await
            .map_err(|_| bank_payment_failure(self.runtime))
    }
}

/// Read-only campus-card reads and its explicit one-shot SSO password step.
/// The card password is a target-service interaction, not an Auth account.
pub struct CampusCardClient<'client> {
    runtime: &'client mut CampusRuntime,
    cache_source: ReadSource,
}

impl CampusCardClient<'_> {
    /// Returns the current card-specific interaction, if a read explicitly
    /// requested one. A card two-factor challenge is exposed through
    /// `client.auth().identity().interaction()` instead.
    pub fn pending_interaction(&self) -> Option<CampusCardInteraction> {
        self.runtime
            .has_campus_card_password_challenge()
            .then_some(CampusCardInteraction::PasswordRequired)
    }

    /// Reads the current card account and preserves verified cache metadata.
    /// This may return `InteractionRequired`; inspect [`Self::pending_interaction`]
    /// before asking the caller for the card-service password.
    pub async fn account(&mut self) -> Result<ReadResult<CampusCardAccount>, Error> {
        self.account_with_policy(ReadPolicy::PreferFreshCache).await
    }

    pub async fn account_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<CampusCardAccount>, Error> {
        let dto = self
            .runtime
            .load_campus_card_account_result_with_policy(to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::CampusCard, ErrorCode::CacheMiss)
                } else {
                    campus_card_failure(self.runtime)
                }
            })?;
        let metadata = cached_read_metadata(
            Service::CampusCard,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        let account = CampusCardAccount::from_runtime(dto.account)?;
        Ok(ReadResult::new(account, metadata))
    }

    /// Reads a complete, at-most-31-day transaction range. Transaction IDs
    /// remain inside Rust and are used only to verify that pages contain no
    /// duplicate records.
    pub async fn transactions(
        &mut self,
        range: CampusCardTransactionRange,
    ) -> Result<ReadResult<CampusCardTransactions>, Error> {
        self.transactions_with_policy(range, ReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn transactions_with_policy(
        &mut self,
        range: CampusCardTransactionRange,
        policy: ReadPolicy,
    ) -> Result<ReadResult<CampusCardTransactions>, Error> {
        let dto = self
            .runtime
            .load_campus_card_transactions_result_with_policy(
                range.start_date().to_owned(),
                range.end_date().to_owned(),
                range.transaction_type().wire_value().to_owned(),
                to_runtime_read_policy(policy),
            )
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::CampusCard, ErrorCode::CacheMiss)
                } else {
                    campus_card_failure(self.runtime)
                }
            })?;
        let metadata = cached_read_metadata(
            Service::CampusCard,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        let transactions = CampusCardTransactions::from_runtime(dto, range)?;
        Ok(ReadResult::new(transactions, metadata))
    }

    /// Submits the one-shot target password after this Client's previous
    /// card read reported `PasswordRequired`. The Rust runtime consumes the
    /// challenge before I/O and never retries an ambiguous submission.
    pub async fn submit_password(
        &mut self,
        mut request: CampusCardPasswordRequest,
    ) -> Result<(), Error> {
        if !request.is_valid() {
            return Err(Error::new(Service::CampusCard, ErrorCode::InvalidInput));
        }
        if !self.runtime.has_campus_card_password_challenge() {
            return Err(Error::new(
                Service::CampusCard,
                ErrorCode::InteractionRequired,
            ));
        }
        self.runtime
            .submit_campus_card_password(request.take_password())
            .await
            .map_err(|_| campus_card_failure(self.runtime))
    }

    /// Declines the outstanding target-password prompt without sending a
    /// request. Returns whether a challenge was cancelled.
    pub fn cancel_password_challenge(&mut self) -> bool {
        if !self.runtime.has_campus_card_password_challenge() {
            return false;
        }
        self.runtime.cancel_campus_card_password_challenge();
        true
    }

    /// Applies one card state change: reporting the card lost, reversing that,
    /// changing the transaction password, changing the spending limits, or
    /// topping the card up from its own bound bank account.
    ///
    /// The request is validated before anything else, and the request value is
    /// consumed by this call: a caller cannot keep a copy and ask for the same
    /// change twice from one value.  The change is then dispatched **exactly
    /// once** through the shared transport's exclusive gate, which returns the
    /// first response without following a redirect.
    ///
    /// The three possible answers are deliberately distinct:
    ///
    /// * the service confirmed the change — the call succeeds;
    /// * the service declined it — [`ErrorCode::AuthenticationRejected`], and
    ///   nothing was applied;
    /// * the answer could not be read, or the request left without one —
    ///   [`ErrorCode::OutcomeUnconfirmed`].
    ///
    /// An unconfirmed outcome is **never** resolved by sending the request again,
    /// and this call does not re-authenticate and retry either, because a state
    /// change that may already have been applied must not be replayed.  A caller
    /// in that position reads the account, the transactions or the card's status
    /// to learn what happened — through [`Self::account`], not by calling this
    /// again.
    ///
    /// The transaction password is the card's own service secret. It is not the
    /// account password and not the card-service SSO password
    /// [`Self::submit_password`] carries; this call never stores it, never logs
    /// it, and drops it zeroized.
    pub async fn apply_write(&mut self, request: CampusCardWriteRequest) -> Result<(), Error> {
        self.runtime.clear_campus_card_failure_code();
        self.runtime
            .apply_campus_card_write(request)
            .await
            .map_err(|_| campus_card_failure(self.runtime))?;
        Ok(())
    }
}

/// Read-only dorm-electricity queries with account-bound cache provenance.
pub struct ElectricityClient<'client> {
    runtime: &'client mut CampusRuntime,
    cache_source: ReadSource,
}

impl ElectricityClient<'_> {
    /// Reads the electricity remainder, retaining the source's numeric value
    /// without inventing an undocumented unit.
    pub async fn remainder(&mut self) -> Result<ReadResult<ElectricityRemainder>, Error> {
        self.remainder_with_policy(ReadPolicy::PreferFreshCache).await
    }

    pub async fn remainder_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<ElectricityRemainder>, Error> {
        let dto: ElectricityRemainderResultDto = self
            .runtime
            .load_electricity_remainder_result_with_policy(to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::Electricity, ErrorCode::CacheMiss)
                } else {
                    electricity_failure(self.runtime)
                }
            })?;
        let metadata = cached_read_metadata(
            Service::Electricity,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        let value = ElectricityRemainder::from_runtime(ElectricityRemainderDto {
            remainder: dto.remainder,
            update_time: dto.update_time,
        })?;
        Ok(ReadResult::new(value, metadata))
    }

    /// Reads the complete, structurally validated payment-history response.
    /// The legacy service's unlabeled columns are kept inside Rust.
    pub async fn payment_history(
        &mut self,
    ) -> Result<ReadResult<ElectricityPaymentHistory>, Error> {
        self.payment_history_with_policy(ReadPolicy::PreferFreshCache)
            .await
    }

    pub async fn payment_history_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<ElectricityPaymentHistory>, Error> {
        let dto: ElectricityPaymentHistoryResultDto = self
            .runtime
            .load_electricity_payment_history_result_with_policy(to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::Electricity, ErrorCode::CacheMiss)
                } else {
                    electricity_failure(self.runtime)
                }
            })?;
        let metadata = cached_read_metadata(
            Service::Electricity,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        let value = ElectricityPaymentHistory::from_runtime(ElectricityPaymentHistoryDto {
            records: dto.records,
            empty: dto.empty,
        })?;
        Ok(ReadResult::new(value, metadata))
    }
}

fn campus_card_failure(runtime: &CampusRuntime) -> Error {
    if runtime.has_campus_card_password_challenge()
        || runtime.has_pending_service_second_factor_for(Some(
            crate::api::runtime::ServiceSecondFactorTarget::CampusCard,
        ))
    {
        return Error::new(Service::CampusCard, ErrorCode::InteractionRequired);
    }
    // A recorded card failure code is this Runtime's own statement about what
    // went wrong, and it is the only place a write's outcome is decided.
    if let Some(code) = runtime.last_campus_card_failure_code() {
        return Error::new(Service::CampusCard, campus_card_error_code(code));
    }
    Error::new(
        Service::CampusCard,
        identity_state_failure_code(
            runtime,
            Some(crate::api::runtime::ServiceSecondFactorTarget::CampusCard),
            ErrorCode::ServiceUnavailable,
        ),
    )
}

fn electricity_failure(runtime: &CampusRuntime) -> Error {
    Error::new(
        Service::Electricity,
        identity_state_failure_code(
            runtime,
            Some(crate::api::runtime::ServiceSecondFactorTarget::Electricity),
            ErrorCode::ServiceUnavailable,
        ),
    )
}

fn physical_exam_failure(runtime: &CampusRuntime) -> Error {
    if runtime.last_error_is_audience_not_supported() {
        return Error::new(Service::PhysicalExam, ErrorCode::AudienceNotSupported);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::PhysicalExam, code)
}

fn program_failure(runtime: &CampusRuntime) -> Error {
    if runtime.last_error_is_audience_not_supported() {
        return Error::new(Service::Program, ErrorCode::AudienceNotSupported);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Program, code)
}

fn sports_failure(runtime: &CampusRuntime) -> Error {
    // The recorded code is checked first: a refused venue argument and the
    // venue's own deployment shape are both more specific than the account
    // state, and neither is a session problem.
    if let Some(diagnostic) = runtime.last_sports_failure_code() {
        let code = match diagnostic {
            "sports_input" => ErrorCode::InvalidInput,
            "sports_config" => ErrorCode::InvalidInput,
            "sports_auth_required" => ErrorCode::SessionExpired,
            "sports_network" => ErrorCode::NetworkUnavailable,
            "sports_origin" | "sports_path" => ErrorCode::RedirectRefused,
            "sports_http" => ErrorCode::ServiceUnavailable,
            "sports_too_large" => ErrorCode::IncompleteResult,
            // A venue state change is never retried and is never reported as a
            // failure with an unknown effect: a withdrawal or an order whose
            // answer was lost is `OutcomeUnconfirmed`, so a caller cannot be
            // tempted to repeat it.  A worded refusal is the venue's own "no",
            // and a session the write discarded needs a fresh read to recover.
            "sports_write_unconfirmed" => ErrorCode::OutcomeUnconfirmed,
            "sports_write_refused" => ErrorCode::AuthenticationRejected,
            "sports_write_session_expired" => ErrorCode::SessionExpired,
            "sports_write_request" => ErrorCode::InvalidInput,
            "sports_write_not_allowed" => ErrorCode::NotAvailable,
            "sports_write_network" => ErrorCode::NetworkUnavailable,
            "sports_write_http" => ErrorCode::ServiceUnavailable,
            // The remaining write codes are shape failures of the venue's own
            // answer, so they are reported as an unreadable response rather than
            // collapsed into one of the outcomes above.
            value if value.starts_with("sports_write_") => ErrorCode::InvalidResponse,
            _ => ErrorCode::InvalidResponse,
        };
        return Error::new(Service::Sports, code);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Sports, code)
}

/// Maps one teaching-evaluation failure to its stable code.
///
/// The evaluation service's own business states are checked first, because
/// they are more specific than the account state: a proven account can still
/// be told that the questionnaire window is closed, and that is not a read
/// failure.  Everything else falls back to the account state, so an expired
/// session is never reported as a changed page.
///
/// The two write outcomes are kept apart on purpose.  A caller-supplied answer
/// the service refuses is `InvalidInput` and may be corrected and sent again
/// with the same form; a submission whose effect is unknown is
/// `OutcomeUnconfirmed` and must never be repeated — only a fresh list read
/// can say what the service now holds.
fn assessment_failure(runtime: &CampusRuntime) -> Error {
    if let Some(diagnostic) = runtime.last_assessment_failure_code() {
        let code = match diagnostic {
            "assessment_not_open" => ErrorCode::NotAvailable,
            "assessment_auth_required" => ErrorCode::SessionExpired,
            "assessment_network" => ErrorCode::NetworkUnavailable,
            "assessment_origin" | "assessment_path" => ErrorCode::RedirectRefused,
            "assessment_http" => ErrorCode::ServiceUnavailable,
            // The row or the form a caller presented no longer matches what
            // this session holds.  It is a local state mismatch, not a service
            // answer, so a caller must re-read rather than retry.
            "assessment_form_stale" | "assessment_form_foreign" | "assessment_form_unknown" => {
                ErrorCode::ContextMismatch
            }
            "assessment_form_missing" => ErrorCode::NotAvailable,
            // Every one of these is a caller-supplied value that the service's
            // own accepted range refuses.
            "assessment_input_score"
            | "assessment_input_value"
            | "assessment_input_comment"
            | "assessment_input_question" => ErrorCode::InvalidInput,
            "assessment_submit_replayed" => ErrorCode::ContextMismatch,
            // The submission left and the service has not confirmed it.  It is
            // its own code because the outcome is unknown: not a failure the
            // caller may retry, and not a success.
            "assessment_submit_unconfirmed" => ErrorCode::OutcomeUnconfirmed,
            "assessment_submit_size" => ErrorCode::InvalidInput,
            _ => ErrorCode::InvalidResponse,
        };
        return Error::new(Service::Assessment, code);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Assessment, code)
}

/// Maps one e-invoice failure to its stable code.
///
/// The adapter's own diagnostic is checked first, because it distinguishes an
/// unauthenticated session from a deployment whose page shape changed; both can
/// happen to a proven account, and neither is a generic read failure.
/// Everything else falls back to the account state.
fn invoice_failure(runtime: &CampusRuntime) -> Error {
    if let Some(diagnostic) = runtime.last_invoice_failure_code() {
        let code = match diagnostic {
            "invoice_auth_required" => ErrorCode::SessionExpired,
            "invoice_config" => ErrorCode::InvalidInput,
            "invoice_network" => ErrorCode::NetworkUnavailable,
            "invoice_origin" | "invoice_path" => ErrorCode::RedirectRefused,
            "invoice_http" => ErrorCode::ServiceUnavailable,
            "invoice_reference" => ErrorCode::NotAvailable,
            "invoice_size" => ErrorCode::NotAvailable,
            _ => ErrorCode::InvalidResponse,
        };
        return Error::new(Service::Invoice, code);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Invoice, code)
}

/// Maps one course-reserve failure to its stable code.
///
/// The adapter's own diagnostic is checked first so an expired session is
/// distinguishable from a changed page.  A page that did not carry the
/// service's own result counter, or a record missing a field it printed, is
/// `InvalidResponse` rather than an empty catalogue — the reference answers
/// that shape from a mock, which is exactly what must not happen here.
fn reserves_failure(runtime: &CampusRuntime) -> Error {
    if runtime.has_pending_service_second_factor_for(Some(
        crate::api::runtime::ServiceSecondFactorTarget::Reserves,
    )) {
        return Error::new(Service::Reserves, ErrorCode::InteractionRequired);
    }
    if let Some(diagnostic) = runtime.last_reserves_failure_code() {
        let code = match diagnostic {
            "reserves_auth_required" => ErrorCode::SessionExpired,
            "reserves_config" | "reserves_input" => ErrorCode::InvalidInput,
            "reserves_network" => ErrorCode::NetworkUnavailable,
            "reserves_origin" | "reserves_path" => ErrorCode::RedirectRefused,
            "reserves_http" => ErrorCode::ServiceUnavailable,
            "reserves_reference" => ErrorCode::NotAvailable,
            "reserves_size" => ErrorCode::IncompleteResult,
            _ => ErrorCode::InvalidResponse,
        };
        return Error::new(Service::Reserves, code);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Reserves, code)
}

/// Maps one payroll failure to its stable code.
///
/// As with the invoice reader, the adapter's own diagnostic is checked first so
/// an expired session is distinguishable from a changed deployment.
fn bank_payment_failure(runtime: &CampusRuntime) -> Error {
    if runtime.last_error_is_audience_not_supported() {
        return Error::new(Service::BankPayment, ErrorCode::AudienceNotSupported);
    }
    if let Some(diagnostic) = runtime.last_bank_payment_failure_code() {
        let code = match diagnostic {
            "bank_auth_required" => ErrorCode::SessionExpired,
            "bank_config" => ErrorCode::InvalidInput,
            "bank_network" => ErrorCode::NetworkUnavailable,
            "bank_origin" | "bank_path" => ErrorCode::RedirectRefused,
            "bank_http" => ErrorCode::ServiceUnavailable,
            // A year form that offers nothing is the service's own statement
            // that this account has no payroll rows, which is a closed
            // capability rather than a broken read.
            "bank_years_empty" | "bank_months_empty" => ErrorCode::NotAvailable,
            "bank_size" => ErrorCode::IncompleteResult,
            _ => ErrorCode::InvalidResponse,
        };
        return Error::new(Service::BankPayment, code);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::BankPayment, code)
}

/// Maps one graduate-income failure to its stable code.
fn graduate_income_failure(runtime: &CampusRuntime) -> Error {
    if runtime.last_error_is_audience_not_supported() {
        return Error::new(Service::GraduateIncome, ErrorCode::AudienceNotSupported);
    }
    if let Some(diagnostic) = runtime.last_graduate_income_failure_code() {
        let code = match diagnostic {
            "graduate_income_auth_required" => ErrorCode::SessionExpired,
            "graduate_income_config" | "graduate_income_range" => ErrorCode::InvalidInput,
            "graduate_income_network" => ErrorCode::NetworkUnavailable,
            "graduate_income_origin" | "graduate_income_path" => ErrorCode::RedirectRefused,
            "graduate_income_http" => ErrorCode::ServiceUnavailable,
            "graduate_income_size" => ErrorCode::IncompleteResult,
            _ => ErrorCode::InvalidResponse,
        };
        return Error::new(Service::GraduateIncome, code);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::GraduateIncome, code)
}

/// Maps one course-score failure to its own service boundary.
///
/// The course number is the caller's argument, so a value this client refuses
/// is reported as invalid input on the course-score boundary rather than as a
/// service-hall reference that expired.
fn course_score_failure(runtime: &CampusRuntime) -> Error {
    if let Some(diagnostic) = runtime.last_course_score_failure_code() {
        let code = match diagnostic {
            "course_score_input" => ErrorCode::InvalidInput,
            "course_score_auth_required" => ErrorCode::SessionExpired,
            "course_score_network" => ErrorCode::NetworkUnavailable,
            "course_score_route" => ErrorCode::RedirectRefused,
            "course_score_http" => ErrorCode::ServiceUnavailable,
            _ => ErrorCode::InvalidResponse,
        };
        return Error::new(Service::CourseScore, code);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::CourseScore, code)
}

fn classrooms_failure(runtime: &CampusRuntime) -> Error {
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Classrooms, code)
}

pub(crate) fn map_classroom_building_records(
    records: Vec<crate::api::runtime::ClassroomBuildingDto>,
    owner: uuid::Uuid,
    generation: u64,
) -> Result<Vec<ClassroomBuilding>, Error> {
    if records.len() > 4096 {
        return Err(Error::new(Service::Classrooms, ErrorCode::InvalidResponse));
    }
    let mut names = std::collections::HashSet::new();
    records
        .into_iter()
        .enumerate()
        .map(|(index, record)| {
            let Some(default_week) = ClassroomWeek::new(record.week_number) else {
                return Err(Error::new(Service::Classrooms, ErrorCode::InvalidResponse));
            };
            if !safe_classroom_label(&record.name) || !names.insert(record.name.clone()) {
                return Err(Error::new(Service::Classrooms, ErrorCode::InvalidResponse));
            }
            let index = u32::try_from(index)
                .map_err(|_| Error::new(Service::Classrooms, ErrorCode::InvalidResponse))?;
            Ok(ClassroomBuilding::new(
                Some(BuildingRef::new(owner, generation, index, default_week)),
                record.name,
                Some(default_week),
            ))
        })
        .collect()
}

fn map_classroom_availability(
    dto: ClassroomStateResultDto,
    building: BuildingRef,
    requested_week: ClassroomWeek,
) -> Result<ClassroomAvailability, Error> {
    let invalid = || Error::new(Service::Classrooms, ErrorCode::InvalidResponse);
    if dto.valid_week_numbers.is_empty() || dto.valid_week_numbers.len() > 100 {
        return Err(invalid());
    }
    let mut seen_weeks = std::collections::HashSet::new();
    let valid_weeks = dto
        .valid_week_numbers
        .into_iter()
        .map(|week| {
            let week = ClassroomWeek::new(week).ok_or_else(invalid)?;
            if !seen_weeks.insert(week) {
                return Err(invalid());
            }
            Ok(week)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if dto.current_week_number != requested_week.get() || !valid_weeks.contains(&requested_week) {
        return Err(invalid());
    }
    let current_year = chrono::Utc::now().date_naive().format("%Y").to_string();
    let parse_classroom_date = |value: &str| -> Result<chrono::NaiveDate, Error> {
        let trimmed = value.trim();
        chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
            .or_else(|_| chrono::NaiveDate::parse_from_str(trimmed, "%Y/%m/%d"))
            .or_else(|_| chrono::NaiveDate::parse_from_str(trimmed, "%Y.%m.%d"))
            .or_else(|_| chrono::NaiveDate::parse_from_str(trimmed, "%Y年%m月%d日"))
            .or_else(|_| {
                chrono::NaiveDate::parse_from_str(&format!("{current_year}-{trimmed}"), "%Y-%m-%d")
            })
            .or_else(|_| {
                chrono::NaiveDate::parse_from_str(&format!("{current_year}/{trimmed}"), "%Y/%m/%d")
            })
            .or_else(|_| {
                chrono::NaiveDate::parse_from_str(&format!("{current_year}.{trimmed}"), "%Y.%m.%d")
            })
            .or_else(|_| {
                chrono::NaiveDate::parse_from_str(
                    &format!("{current_year}年{trimmed}"),
                    "%Y年%m月%d日",
                )
            })
            .map_err(|_| {
                tracing::warn!(raw_date = trimmed, "map_classroom_availability: unparseable date");
                invalid()
            })
    };
    let mut dates = dto
        .dates_of_current_week
        .into_iter()
        .map(|value| parse_classroom_date(&value))
        .collect::<Result<Vec<_>, _>>()?;
    // Handle year rollover when dates omit the year (e.g. 12-28 .. 01-03).
    for i in 1..dates.len() {
        if dates[i] < dates[i - 1] {
            if let Some(next_year) = dates[i].with_year(dates[i].year() + 1) {
                dates[i] = next_year;
            }
        }
    }
    let week_dates: [chrono::NaiveDate; 7] = dates.try_into().map_err(|_| invalid())?;
    let consecutive_dates = week_dates
        .windows(2)
        .all(|pair| pair[0].succ_opt() == Some(pair[1]));
    if (!dates_are_monday_first(&week_dates) && !consecutive_dates)
        || dto.classroom_states.len() > 4096
    {
        tracing::warn!(?week_dates, rooms = dto.classroom_states.len(), "map_classroom_availability: invalid dates or room count");
        return Err(invalid());
    }
    let mut names = std::collections::HashSet::new();
    let mut rooms = Vec::with_capacity(dto.classroom_states.len());
    for room in dto.classroom_states {
        let clean_name: String = room.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if !safe_classroom_label(&clean_name) || room.statuses.len() != 42 {
            return Err(invalid());
        }
        if !names.insert(clean_name.clone()) {
            continue;
        }
        let slots = room
            .statuses
            .iter()
            .map(|status| ClassroomSlotStatus::from_runtime(status).ok_or_else(invalid))
            .collect::<Result<Vec<_>, _>>()?;
        rooms.push(ClassroomRoomAvailability::new(clean_name, slots));
    }
    Ok(ClassroomAvailability::new(
        building,
        requested_week,
        valid_weeks,
        week_dates,
        rooms,
    ))
}

/// Library operations backed by this client's shared runtime.
///
/// The root directory and opening windows use the Runtime's account-bound
/// cache behavior. Floors, sections, seats, and socket states require live
/// reads. The public API accepts only context-bound references, never raw
/// service identifiers.
///
/// Reserving and cancelling a seat are the two state-changing operations
/// here. Each is dispatched exactly once and an unconfirmed outcome is never
/// replayed, so a caller learns what the account now holds by reading the
/// reservation list again rather than by asking this client to try again.
pub struct LibraryClient<'client> {
    runtime: &'client mut CampusRuntime,
    owner: uuid::Uuid,
    cache_source: ReadSource,
}

impl LibraryClient<'_> {
    /// Reads the root library directory and preserves its cache provenance.
    pub async fn directory(&mut self) -> Result<ReadResult<LibraryDirectory>, Error> {
        self.directory_with_policy(ReadPolicy::PreferFreshCache).await
    }

    pub async fn directory_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<LibraryDirectory>, Error> {
        let dto = self
            .runtime
            .load_library_area_tree_result_with_policy(to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::Library, ErrorCode::CacheMiss)
                } else {
                    library_failure(self.runtime)
                }
            })?;
        let generation = self
            .runtime
            .local_read_hub
            .library_directory_generation();
        let metadata = cached_read_metadata(
            Service::Library,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        if !validate_areas(&dto.areas) {
            return Err(invalid_library_response());
        }
        let libraries = dto
            .areas
            .into_iter()
            .map(|area| {
                LibraryPlace::new(
                    (area.is_valid != Some(false))
                        .then(|| LibraryRef::new(self.owner, generation, area.id)),
                    area.name,
                    area.english_name,
                    area.is_valid,
                    area.total_count,
                    area.available_count,
                )
            })
            .collect();
        Ok(ReadResult::new(LibraryDirectory::new(libraries), metadata))
    }

    /// Reads floors for a library returned by this Client's latest directory.
    /// The Runtime rechecks the root against the current verified directory.
    pub async fn floors(
        &mut self,
        library: &LibraryRef,
    ) -> Result<ReadResult<LibraryFloors>, Error> {
        if !library.belongs_to(
            self.owner,
            self.runtime.local_read_hub.library_directory_generation(),
        ) {
            return Err(Error::new(Service::Library, ErrorCode::ContextMismatch));
        }
        let generation = self
            .runtime
            .local_read_hub
            .bump_library_floor_and_section_generations();
        let dto = self
            .runtime
            .load_library_floors(library.id)
            .await
            .map_err(|_| library_failure(self.runtime))?;
        if !validate_areas(&dto.areas) {
            return Err(invalid_library_response());
        }
        let floors = dto
            .areas
            .into_iter()
            .map(|area| {
                LibraryFloor::new(
                    (area.is_valid != Some(false))
                        .then(|| FloorRef::new(library.clone(), generation, area.id)),
                    area.name,
                    area.is_valid,
                    area.total_count,
                    area.available_count,
                )
            })
            .collect();
        Ok(ReadResult::new(
            LibraryFloors::new(floors),
            live_read_metadata(),
        ))
    }

    /// Reads sections for today or tomorrow from a floor returned by this
    /// Client's latest floor read.
    pub async fn sections(
        &mut self,
        floor: &FloorRef,
        day: LibraryDay,
    ) -> Result<ReadResult<LibrarySections>, Error> {
        if !floor.belongs_to(
            self.owner,
            self.runtime.local_read_hub.library_directory_generation(),
            self.runtime.local_read_hub.library_floor_generation(),
        ) {
            return Err(Error::new(Service::Library, ErrorCode::ContextMismatch));
        }
        let Some(selected_day) = day.date_at(Utc::now()) else {
            return Err(Error::new(Service::Library, ErrorCode::InvalidInput));
        };
        let generation = self
            .runtime
            .local_read_hub
            .bump_library_section_generation();
        let dto = self
            .runtime
            .load_library_sections_for_campus_date(
                floor.id,
                selected_day.format("%Y-%m-%d").to_string(),
            )
            .await
            .map_err(|_| library_failure(self.runtime))?;
        if !validate_areas(&dto.areas) {
            return Err(invalid_library_response());
        }
        let sections = dto
            .areas
            .into_iter()
            .map(|area| {
                LibrarySection::new(
                    (area.is_valid != Some(false))
                        .then(|| SectionRef::new(floor.clone(), generation, area.id, selected_day)),
                    area.name,
                    area.is_valid,
                    area.total_count,
                    area.available_count,
                )
            })
            .collect();
        Ok(ReadResult::new(
            LibrarySections::new(selected_day, sections),
            live_read_metadata(),
        ))
    }

    /// Reads the selected section's opening windows for its bound campus day.
    pub async fn time_windows(
        &mut self,
        section: &SectionRef,
    ) -> Result<ReadResult<LibraryTimeWindows>, Error> {
        if !self.section_is_current(section) {
            return Err(Error::new(Service::Library, ErrorCode::ContextMismatch));
        }
        let dto = self
            .runtime
            .load_library_day_segments_for_campus_date_result(
                section.id,
                section.day.format("%Y-%m-%d").to_string(),
            )
            .await
            .map_err(|_| library_failure(self.runtime))?;
        if dto.section_id != section.id {
            return Err(invalid_library_response());
        }
        let metadata = cached_read_metadata(
            Service::Library,
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        let mut seen = std::collections::HashSet::new();
        let windows = dto
            .segments
            .into_iter()
            .map(|segment| {
                if segment.day != section.day.format("%Y-%m-%d").to_string()
                    || segment.id == 0
                    || !safe_label(&segment.start_time)
                    || !safe_label(&segment.end_time)
                    || !seen.insert(segment.id)
                {
                    return Err(invalid_library_response());
                }
                let start_time = parse_library_time(&segment.start_time)?;
                let end_time = parse_library_time(&segment.end_time)?;
                if start_time >= end_time {
                    return Err(invalid_library_response());
                }
                Ok(LibraryTimeWindow::new(SeatWindowRef::new(
                    section.clone(),
                    segment.id,
                    start_time,
                    end_time,
                )))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ReadResult::new(
            LibraryTimeWindows::new(section.clone(), windows),
            metadata,
        ))
    }

    /// Reads live seat availability using a verified opening-window reference.
    pub async fn seats(
        &mut self,
        window: &SeatWindowRef,
    ) -> Result<ReadResult<LibraryAvailability>, Error> {
        if !self.section_is_current(&window.section) {
            return Err(Error::new(Service::Library, ErrorCode::ContextMismatch));
        }
        let dto = self
            .runtime
            .load_library_seats(
                window.section.id,
                window.segment_id,
                window.section.day.format("%Y-%m-%d").to_string(),
                window.start_time.format("%H:%M").to_string(),
                window.end_time.format("%H:%M").to_string(),
            )
            .await
            .map_err(|_| library_failure(self.runtime))?;
        let mut seen = std::collections::HashSet::new();
        let seats = dto
            .seats
            .into_iter()
            .map(|seat| {
                if seat.id == 0 || !safe_label(&seat.name) || !seen.insert(seat.id) {
                    return Err(invalid_library_response());
                }
                Ok(LibrarySeat::new(
                    SeatRef::new(window.section.clone(), seat.id),
                    seat.name,
                    seat.is_valid,
                ))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ReadResult::new(
            LibraryAvailability::new(window.section.clone(), seats),
            live_read_metadata(),
        ))
    }

    /// Reads the separate socket service and joins its ids to the exact seat
    /// list returned by [`Self::seats`]. Missing records are `Unknown`; foreign
    /// and duplicate seat ids reject the response.
    pub async fn sockets(
        &mut self,
        availability: &LibraryAvailability,
    ) -> Result<ReadResult<LibrarySocketAvailability>, Error> {
        if !self.section_is_current(&availability.section) {
            return Err(Error::new(Service::Library, ErrorCode::ContextMismatch));
        }
        let dto = self
            .runtime
            .load_library_socket_status(availability.section.id)
            .await
            .map_err(|_| library_failure(self.runtime))?;
        Ok(ReadResult::new(
            merge_socket_statuses(availability, dto.records)?,
            live_read_metadata(),
        ))
    }

    /// Reads the account's own reservation list.
    ///
    /// Each row that the service still lets this account cancel is given a
    /// reference scoped to this client and this read; a reference from another
    /// client or from an earlier read is refused by [`Self::cancel`] before any
    /// request exists. A row the service printed without a cancellation
    /// control has no reference, which is the service's own statement that it
    /// can no longer be cancelled.
    pub async fn reservations(&mut self) -> Result<ReadResult<LibraryReservations>, Error> {
        let dto = self
            .runtime
            .load_library_reservations()
            .await
            .map_err(|_| library_failure(self.runtime))?;
        let generation = self
            .runtime
            .local_read_hub
            .bump_library_reservation_generation();
        let owner = self.owner;
        let reservations = dto
            .reservations
            .into_iter()
            .map(|record| {
                LibraryReservation::new(
                    record
                        .selector
                        .map(|selector| LibraryReservationRef::new(owner, generation, selector)),
                    record.position,
                    record.time,
                    record.status,
                )
            })
            .collect();
        Ok(ReadResult::new(
            LibraryReservations::new(reservations),
            live_read_metadata(),
        ))
    }

    /// Reserves the seat that `seat` names in the window `window` was read for.
    ///
    /// The seat must be one of this client's own latest availability result for
    /// that window's section, and the window must be one the Runtime confirmed
    /// for that section: both were checked before this call, and the Runtime
    /// re-checks them against its own inventory. The seat's category and the
    /// account's student id are read inside Rust and never passed here.
    ///
    /// The reservation is dispatched at most once. An outcome the service does
    /// not confirm is reported as [`ErrorCode::OutcomeUnconfirmed`] and is
    /// never resolved by sending it again, so the caller must read
    /// [`Self::reservations`] to learn what the account now holds.
    pub async fn reserve(&mut self, window: &SeatWindowRef, seat: &SeatRef) -> Result<(), Error> {
        if !self.section_is_current(&window.section) || !seat.belongs_to(&window.section) {
            return Err(Error::new(Service::Library, ErrorCode::ContextMismatch));
        }
        let section_id = window.section.id;
        let segment_id = window.segment_id;
        let seat_id = seat.id;
        self.runtime.clear_library_failure_code();
        self.runtime
            .book_library_seat(section_id, segment_id, seat_id)
            .await
            .map_err(|_| library_failure(self.runtime))?;
        Ok(())
    }

    /// Cancels the reservation that `reference` names.
    ///
    /// A reference from another client or from an earlier reservation read is
    /// refused before any request. The cancellation is dispatched at most once
    /// and an unconfirmed outcome is never replayed, exactly as
    /// [`Self::reserve`] is not.
    pub async fn cancel(&mut self, reference: &LibraryReservationRef) -> Result<(), Error> {
        if !reference.belongs_to(
            self.owner,
            self.runtime.local_read_hub.library_reservation_generation(),
        ) {
            return Err(Error::new(Service::Library, ErrorCode::ContextMismatch));
        }
        let selector = reference.selector().to_owned();
        self.runtime.clear_library_failure_code();
        self.runtime
            .cancel_library_booking(selector)
            .await
            .map_err(|_| library_failure(self.runtime))?;
        Ok(())
    }

    fn section_is_current(&self, section: &SectionRef) -> bool {
        section.belongs_to(
            self.owner,
            self.runtime.local_read_hub.library_directory_generation(),
            self.runtime.local_read_hub.library_floor_generation(),
            self.runtime.local_read_hub.library_section_generation(),
        )
    }
}

fn library_failure(runtime: &CampusRuntime) -> Error {
    if runtime.has_pending_service_second_factor_for(Some(
        crate::api::runtime::ServiceSecondFactorTarget::LibraryBooking,
    )) {
        return Error::new(Service::Library, ErrorCode::InteractionRequired);
    }
    // A recorded business failure code is the runtime's own statement about
    // what went wrong, and it is the only place a write's outcome is decided:
    // a refused or unreadable dispatch is unknown rather than failed, and a
    // caller must be told to check the list rather than to try again.
    if let Some(code) = runtime.last_library_failure_code() {
        return Error::new(Service::Library, library_error_code(code));
    }
    Error::new(
        Service::Library,
        identity_state_failure_code(
            runtime,
            Some(crate::api::runtime::ServiceSecondFactorTarget::LibraryBooking),
            ErrorCode::ServiceUnavailable,
        ),
    )
}

fn library_error_code(diagnostic: &str) -> ErrorCode {
    match diagnostic {
        // A booking or cancellation that left this process without a service
        // answer is unknown, not failed, and must not be repeated.
        "library_write_unconfirmed" => ErrorCode::OutcomeUnconfirmed,
        "library_session_expired" | "library_auth_required" => ErrorCode::SessionExpired,
        "library_network" | "library_news_transport" => ErrorCode::NetworkUnavailable,
        "library_account_changed" => ErrorCode::ContextMismatch,
        // A seat or a window that is no longer part of a result this Runtime
        // returned is a stale selection, not a broken service.
        "library_section_unconfirmed"
        | "library_segment_unconfirmed"
        | "library_seat_unconfirmed" => ErrorCode::ContextMismatch,
        "library_seat_unavailable" => ErrorCode::NotAvailable,
        "library_write_request" => ErrorCode::InvalidInput,
        "library_booking_token" => ErrorCode::Unsupported,
        value
            if value.starts_with("library_")
                && (value.starts_with("library_origin")
                    || value.starts_with("library_path")
                    || value.starts_with("library_request")
                    || value.starts_with("library_config")
                    || value.starts_with("library_collection")
                    || value.starts_with("library_data")
                    || value.starts_with("library_record")
                    || value.starts_with("library_segment")
                    || value.starts_with("library_booking")
                    || value.starts_with("library_parse")
                    || value.starts_with("library_html")) =>
        {
            ErrorCode::InvalidResponse
        }
        _ => ErrorCode::ServiceUnavailable,
    }
}

fn invalid_library_response() -> Error {
    Error::new(Service::Library, ErrorCode::InvalidResponse)
}

/// Maps a card write's own recorded failure code onto a public error code.
///
/// The distinction that matters here is between the service's definite refusal
/// and an answer this Runtime could not read.  A refusal means nothing was
/// applied, so the caller may correct its input and decide what to do; an
/// unreadable answer means the card's state is unknown, so the caller must look
/// at the card rather than retry.  Collapsing the two would tell a caller whose
/// password was wrong to go and check their balance, and would tell a caller
/// whose change may have gone through to simply try again.
fn campus_card_error_code(diagnostic: &str) -> ErrorCode {
    match diagnostic {
        // Dispatched once, no service answer this Runtime could read: unknown,
        // not failed, and never re-sent.
        "card_write_unconfirmed" => ErrorCode::OutcomeUnconfirmed,
        // The service answered and declined.  Its wording is deliberately absent
        // from the runtime's own code; what reaches a caller is this category.
        "card_write_refused" => ErrorCode::AuthenticationRejected,
        "card_write_session_expired" => ErrorCode::SessionExpired,
        "card_write_account_mismatch" => ErrorCode::ContextMismatch,
        "card_write_request" => ErrorCode::InvalidInput,
        // The card service has its own version gate for the payment links this
        // module does not implement; a caller that reached one has asked for
        // something this deployment does not offer.
        "card_write_not_allowed" => ErrorCode::NotAvailable,
        "card_read_transport" => ErrorCode::NetworkUnavailable,
        "card_read_http" | "card_read_probe_http" => ErrorCode::ServiceUnavailable,
        "card_read_session_expired" | "card_read_cookie_rejected" => ErrorCode::SessionExpired,
        "card_read_account_mismatch" => ErrorCode::ContextMismatch,
        "card_read_config" => ErrorCode::Internal,
        value if value.starts_with("card_read_") || value.starts_with("card_write_") => {
            ErrorCode::InvalidResponse
        }
        _ => ErrorCode::ServiceUnavailable,
    }
}

fn to_runtime_read_policy(policy: ReadPolicy) -> crate::api::runtime::RuntimeReadPolicy {
    match policy {
        ReadPolicy::CacheOnly => crate::api::runtime::RuntimeReadPolicy::CacheOnly,
        ReadPolicy::PreferFreshCache => crate::api::runtime::RuntimeReadPolicy::PreferFreshCache,
        ReadPolicy::Refresh | ReadPolicy::RefreshOrCached => {
            crate::api::runtime::RuntimeReadPolicy::Refresh
        }
    }
}

pub(crate) fn cached_read_metadata(
    service: Service,
    generated_at: &str,
    source: &str,
    status: &str,
    has_refresh_error: bool,
    cache_source: ReadSource,
) -> Result<ReadMetadata, Error> {
    let invalid = || Error::new(service, ErrorCode::InvalidResponse);
    let observed_at = chrono::DateTime::parse_from_rfc3339(generated_at)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| invalid())?;
    if observed_at > Utc::now() + chrono::Duration::minutes(5) {
        return Err(invalid());
    }
    let (source, freshness, refresh_failure) = match (source, status, has_refresh_error) {
        ("live", "ready", false) => (ReadSource::Live, CacheFreshness::NotApplicable, None),
        ("cache", "ready", false) => (cache_source, CacheFreshness::Fresh, None),
        ("cache", "stale", has_err) => (
            cache_source,
            CacheFreshness::Stale,
            has_err.then_some(ErrorCode::ServiceUnavailable),
        ),
        _ => return Err(invalid()),
    };
    Ok(ReadMetadata::new(
        source,
        freshness,
        observed_at,
        ReadCoverage::Complete,
        refresh_failure,
    ))
}

fn live_read_metadata() -> ReadMetadata {
    ReadMetadata::new(
        ReadSource::Live,
        CacheFreshness::NotApplicable,
        Utc::now(),
        ReadCoverage::Complete,
        None,
    )
}

fn parse_library_time(value: &str) -> Result<chrono::NaiveTime, Error> {
    chrono::NaiveTime::parse_from_str(value, "%H:%M")
        .or_else(|_| chrono::NaiveTime::parse_from_str(value, "%H:%M:%S"))
        .map_err(|_| invalid_library_response())
}

fn service_hall_failure(runtime: &CampusRuntime) -> Error {
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::ServiceHall, code)
}

fn invalid_service_hall_response() -> Error {
    Error::new(Service::ServiceHall, ErrorCode::InvalidResponse)
}

pub(crate) fn map_service_hall_directory(dto: ThosServicesDto) -> Result<ReadResult<ServiceDirectory>, Error> {
    map_service_hall_directory_with_source(dto, ReadSource::MemoryCache)
}

pub(crate) fn map_service_hall_directory_with_source(
    dto: ThosServicesDto,
    cache_source: ReadSource,
) -> Result<ReadResult<ServiceDirectory>, Error> {
    let metadata = service_hall_metadata_with_source(
        &dto.generated_at,
        &dto.source,
        &dto.status,
        dto.complete,
        cache_source,
    )?;
    if dto.complete != dto.error.is_none()
        || (dto.complete && usize::try_from(dto.reported_total).ok() != Some(dto.items.len()))
        || usize::try_from(dto.reported_total).is_ok_and(|total| total < dto.items.len())
    {
        return Err(invalid_service_hall_response());
    }
    let items = dto
        .items
        .into_iter()
        .map(|item| {
            if item.id.is_empty() || item.name.is_empty() {
                return Err(invalid_service_hall_response());
            }
            Ok(ServiceEntry::new(
                item.id,
                item.name,
                item.department,
                item.kind,
                item.in_open_period,
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ReadResult::new(
        ServiceDirectory::new(items, dto.reported_total, metadata.coverage()),
        metadata,
    ))
}

fn map_service_hall_tasks(
    dto: ThosTaskListDto,
    view: TaskView,
    owner: uuid::Uuid,
    generation: u64,
) -> Result<ReadResult<WorkflowTaskList>, Error> {
    let metadata =
        service_hall_metadata(&dto.generated_at, &dto.source, &dto.status, dto.complete)?;
    if dto.complete != dto.error.is_none()
        || dto.kind != view.runtime_key()
        || (dto.complete && usize::try_from(dto.reported_total).ok() != Some(dto.items.len()))
        || usize::try_from(dto.reported_total).is_ok_and(|total| total < dto.items.len())
    {
        return Err(invalid_service_hall_response());
    }
    let items = dto
        .items
        .into_iter()
        .map(|item| {
            if uuid::Uuid::parse_str(&item.id).is_err()
                || item.title.is_empty()
                || item.status.is_empty()
            {
                return Err(invalid_service_hall_response());
            }
            let reference = (view == TaskView::Phases
                && metadata.coverage() == ReadCoverage::Complete)
                .then(|| WorkflowTaskRef::new(owner, generation, view, item.id));
            Ok(WorkflowTask::new(
                reference,
                item.title,
                item.status,
                item.node,
                item.date,
                item.progress,
            )
            .with_details(
                item.proc_inst_id,
                item.service_id,
                item.workitem_id,
                item.star_rating,
                item.summary,
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ReadResult::new(
        WorkflowTaskList::new(view, items, dto.reported_total, metadata.coverage()),
        metadata,
    ))
}

fn map_service_hall_phase_details(
    dto: ThosPhaseStepsDto,
    reference: &WorkflowTaskRef,
) -> Result<ReadResult<PhaseDetails>, Error> {
    if dto.task_id != reference.selector() || dto.status != "ready" {
        return Err(invalid_service_hall_response());
    }
    let metadata = service_hall_metadata(&dto.generated_at, &dto.source, &dto.status, true)?;
    let steps = dto
        .steps
        .into_iter()
        .map(|step| {
            if step.name.is_empty() {
                return Err(invalid_service_hall_response());
            }
            let items = step
                .items
                .into_iter()
                .map(|item| {
                    if item.name.is_empty() {
                        Err(invalid_service_hall_response())
                    } else {
                        Ok(PhaseStepItem::new(item.name, item.state))
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(PhaseStep::new(step.order, step.name, step.state, items))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ReadResult::new(
        PhaseDetails::new(reference.clone(), steps),
        metadata,
    ))
}

fn service_hall_metadata(
    generated_at: &str,
    source: &str,
    status: &str,
    complete: bool,
) -> Result<ReadMetadata, Error> {
    service_hall_metadata_with_source(
        generated_at,
        source,
        status,
        complete,
        ReadSource::MemoryCache,
    )
}

fn service_hall_metadata_with_source(
    generated_at: &str,
    source: &str,
    status: &str,
    complete: bool,
    cache_source: ReadSource,
) -> Result<ReadMetadata, Error> {
    let invalid = invalid_service_hall_response;
    let observed_at = chrono::DateTime::parse_from_rfc3339(generated_at)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| invalid())?;
    let (source, freshness, coverage) = match (source, status, complete) {
        ("live", "ready", true) => (
            ReadSource::Live,
            CacheFreshness::NotApplicable,
            ReadCoverage::Complete,
        ),
        ("live", "partial", false) => (
            ReadSource::Live,
            CacheFreshness::NotApplicable,
            ReadCoverage::Partial(IncompleteReason::CompletionUnconfirmed),
        ),
        ("cache", "ready", true) => (
            cache_source,
            CacheFreshness::Fresh,
            ReadCoverage::Complete,
        ),
        ("cache", "stale", true) => (
            cache_source,
            CacheFreshness::Stale,
            ReadCoverage::Complete,
        ),
        ("cache", "partial", false) => (
            cache_source,
            CacheFreshness::Fresh,
            ReadCoverage::Partial(IncompleteReason::CompletionUnconfirmed),
        ),
        _ => return Err(invalid()),
    };
    Ok(ReadMetadata::new(
        source,
        freshness,
        observed_at,
        coverage,
        None,
    ))
}

/// Registrar reads through this client's shared Identity and service runtime.
pub struct RegistrarClient<'client> {
    runtime: &'client mut CampusRuntime,
    cache_source: ReadSource,
}

impl RegistrarClient<'_> {
    /// Reads the complete verified schedule for the Runtime-selected semester.
    /// The Runtime may return its validated cache when a live refresh is not
    /// available; source and freshness remain explicit in the result metadata.
    pub async fn semester_schedule(&mut self) -> Result<ReadResult<SemesterSchedule>, Error> {
        self.semester_schedule_with_policy(ReadPolicy::PreferFreshCache).await
    }

    pub async fn semester_schedule_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<SemesterSchedule>, Error> {
        let dto = self
            .runtime
            .load_semester_schedule_with_policy(to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::Registrar, ErrorCode::CacheMiss)
                } else {
                    registrar_failure(self.runtime)
                }
            })?;
        let metadata = registrar_metadata(
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        Ok(ReadResult::new(map_semester_schedule(dto)?, metadata))
    }

    /// Reads the current stage-specific course-grade report (default official
    /// Chinese transcript). The Runtime owns cache selection and fallback; this
    /// facade reports their provenance.
    pub async fn grades(&mut self) -> Result<ReadResult<GradeReport>, Error> {
        self.grades_by_source_with_policy(GradeSource::ChineseTranscript, ReadPolicy::PreferFreshCache).await
    }

    pub async fn grades_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<GradeReport>, Error> {
        self.grades_by_source_with_policy(GradeSource::ChineseTranscript, policy).await
    }

    /// Reads the stage-specific course-grade report from a chosen official
    /// Registrar grade source (`all_courses`, `chinese_transcript`, or
    /// `english_transcript`).
    pub async fn grades_by_source(
        &mut self,
        source: GradeSource,
    ) -> Result<ReadResult<GradeReport>, Error> {
        self.grades_by_source_with_policy(source, ReadPolicy::PreferFreshCache).await
    }

    pub async fn grades_by_source_with_policy(
        &mut self,
        source: GradeSource,
        policy: ReadPolicy,
    ) -> Result<ReadResult<GradeReport>, Error> {
        let dto = self
            .runtime
            .load_grades_with_source_and_policy(source.into(), to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::Registrar, ErrorCode::CacheMiss)
                } else {
                    registrar_failure(self.runtime)
                }
            })?;
        let metadata = registrar_optional_metadata(
            dto.generated_at.as_deref(),
            dto.source.as_deref(),
            dto.status.as_deref(),
            dto.error.is_some(),
            self.cache_source,
        )?;
        Ok(ReadResult::new(map_grade_report(dto)?, metadata))
    }

    /// Reads the complete stage-specific examination report. The Runtime uses
    /// its verified undergraduate page or graduate semester calendar and does
    /// not accept caller-supplied date filters.
    pub async fn exams(&mut self) -> Result<ReadResult<ExamReport>, Error> {
        self.exams_with_policy(ReadPolicy::PreferFreshCache).await
    }

    pub async fn exams_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<ExamReport>, Error> {
        // The legacy Runtime signature only permits empty dates. Keeping that
        // constraint here prevents arbitrary/unverified ranges reaching it.
        let dto = self
            .runtime
            .load_exams_with_policy(String::new(), String::new(), to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::Registrar, ErrorCode::CacheMiss)
                } else {
                    registrar_failure(self.runtime)
                }
            })?;
        let metadata = registrar_optional_metadata(
            dto.generated_at.as_deref(),
            dto.source.as_deref(),
            dto.status.as_deref(),
            dto.error.is_some(),
            self.cache_source,
        )?;
        let stage = academic_stage(&dto.stage)?;
        if usize::try_from(dto.exam_count).ok() != Some(dto.exams.len()) {
            return Err(invalid_registrar_response());
        }
        let exams = dto
            .exams
            .into_iter()
            .map(map_exam)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ReadResult::new(ExamReport::new(stage, exams), metadata))
    }

    /// Reads undergraduate per-course examination records for a specific
    /// course code, course sequence, and term (`YYYY-YYYY-P`).
    pub async fn fetch_exam_course(
        &mut self,
        course_code: &str,
        course_sequence: &str,
        term: &str,
    ) -> Result<ReadResult<ExamReport>, Error> {
        let parsed_term = crate::registrar_client::RegistrarExamTerm::parse(term.trim())
            .map_err(|_| Error::new(Service::Registrar, ErrorCode::InvalidInput))?;
        crate::registrar_client::RegistrarExamCourseQuery::new(
            course_code.trim(),
            course_sequence.trim(),
            parsed_term,
            "thukitExamCallback",
        )
        .map_err(|_| Error::new(Service::Registrar, ErrorCode::InvalidInput))?;

        let dto = self
            .runtime
            .fetch_exam_course(
                course_code.trim().to_owned(),
                course_sequence.trim().to_owned(),
                term.trim().to_owned(),
            )
            .await
            .map_err(|_| registrar_failure(self.runtime))?;
        let metadata = registrar_optional_metadata(
            dto.generated_at.as_deref(),
            dto.source.as_deref(),
            dto.status.as_deref(),
            dto.error.is_some(),
            self.cache_source,
        )?;
        let stage = academic_stage(&dto.stage)?;
        if usize::try_from(dto.exam_count).ok() != Some(dto.exams.len()) {
            return Err(invalid_registrar_response());
        }
        let exams = dto
            .exams
            .into_iter()
            .map(map_exam)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ReadResult::new(ExamReport::new(stage, exams), metadata))
    }
}

/// School calendar reads through the same runtime and transport as Auth.
pub struct CalendarClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl CalendarClient<'_> {
    /// Reads the current and following terms from the authenticated Learn
    /// session. This is live-only and does not substitute a course cache.
    pub async fn learn_terms(&mut self) -> Result<ReadResult<LearnTermCalendar>, Error> {
        let dto = self
            .runtime
            .load_learn_term_calendar()
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        let metadata = live_learn_metadata(&dto.source, &dto.status, &dto.generated_at)?;
        Ok(ReadResult::new(map_learn_term_calendar(dto)?, metadata))
    }

    /// Reads a verified published calendar image. The selection is typed and
    /// the Runtime fetches bytes through its shared throttled Rust transport.
    pub async fn school_calendar(
        &mut self,
        query: SchoolCalendarQuery,
    ) -> Result<ReadResult<SchoolCalendarImage>, Error> {
        let dto = self
            .runtime
            .load_school_calendar(
                query.year(),
                query.semester().as_str().to_owned(),
                query.language().as_str().to_owned(),
            )
            .await
            .map_err(|_| calendar_failure(self.runtime))?;
        let metadata = calendar_metadata(&dto.generated_at, &dto.source, &dto.status)?;
        Ok(ReadResult::new(map_school_calendar(dto, query)?, metadata))
    }
}

fn registrar_failure(runtime: &CampusRuntime) -> Error {
    if runtime.last_error_is_audience_not_supported() {
        return Error::new(Service::Registrar, ErrorCode::AudienceNotSupported);
    }
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Registrar, code)
}

fn registrar_metadata(
    generated_at: &str,
    source: &str,
    status: &str,
    has_refresh_error: bool,
    cache_source: ReadSource,
) -> Result<ReadMetadata, Error> {
    registrar_optional_metadata(
        Some(generated_at),
        Some(source),
        Some(status),
        has_refresh_error,
        cache_source,
    )
}

pub(crate) fn registrar_optional_metadata(
    generated_at: Option<&str>,
    source: Option<&str>,
    status: Option<&str>,
    has_refresh_error: bool,
    cache_source: ReadSource,
) -> Result<ReadMetadata, Error> {
    let invalid = || Error::new(Service::Registrar, ErrorCode::InvalidResponse);
    let observed_at = generated_at
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc))
        .ok_or_else(invalid)?;
    let (source, freshness, refresh_failure) = match (source, status) {
        (Some("live"), Some("ready")) => (ReadSource::Live, CacheFreshness::NotApplicable, None),
        (Some("cache"), Some("ready")) => (cache_source, CacheFreshness::Fresh, None),
        (Some("cache"), Some("stale")) => (
            cache_source,
            CacheFreshness::Stale,
            has_refresh_error.then_some(ErrorCode::ServiceUnavailable),
        ),
        _ => return Err(invalid()),
    };
    Ok(ReadMetadata::new(
        source,
        freshness,
        observed_at,
        ReadCoverage::Complete,
        refresh_failure,
    ))
}

fn academic_stage(value: &str) -> Result<AcademicStage, Error> {
    match value {
        "undergraduate" => Ok(AcademicStage::Undergraduate),
        "graduate" => Ok(AcademicStage::Graduate),
        _ => Err(invalid_registrar_response()),
    }
}

pub(crate) fn map_semester_schedule(dto: CampusSemesterScheduleDto) -> Result<SemesterSchedule, Error> {
    let stage = academic_stage(&dto.stage)?;
    let first_day = parse_campus_date(&dto.first_day)?;
    let last_day = parse_campus_date(&dto.last_day)?;
    if dto.semester.trim().is_empty()
        || dto.semester.chars().any(char::is_control)
        || first_day > last_day
        || dto.week_count == 0
        || dto.current_week > dto.week_count
    {
        return Err(invalid_registrar_response());
    }
    let events = dto
        .events
        .into_iter()
        .map(map_schedule_event)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(SemesterSchedule::new(
        dto.semester,
        stage,
        first_day,
        last_day,
        dto.week_count,
        dto.current_week,
        events,
    ))
}

pub(crate) fn map_grade_report(dto: CampusGradeReportDto) -> Result<GradeReport, Error> {
    let stage = academic_stage(&dto.stage)?;
    let kind = match dto.report_kind.as_deref() {
        Some("first_degree") => Some(GradeReportKind::FirstDegree),
        Some("second_degree") => Some(GradeReportKind::SecondDegree),
        Some("minor") => Some(GradeReportKind::Minor),
        None => None,
        Some(_) => return Err(invalid_registrar_response()),
    };
    if (stage == AcademicStage::Undergraduate) != kind.is_some() {
        return Err(invalid_registrar_response());
    }
    let courses = dto
        .courses
        .into_iter()
        .map(|course| {
            if !valid_required_text(&course.course_name)
                || !valid_text(&course.grade)
                || !valid_required_text(&course.semester)
                || !course.credit.is_finite()
                || course.credit < 0.0
                || course.grade_point.is_some_and(|value| !value.is_finite())
            {
                return Err(invalid_registrar_response());
            }
            Ok(CourseGrade::new(
                course.course_name,
                course.credit,
                course.grade,
                course.grade_point,
                course.semester,
            ))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(GradeReport::new(stage, kind, courses))
}

fn parse_campus_date(value: &str) -> Result<NaiveDate, Error> {
    let date =
        NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| invalid_registrar_response())?;
    if date.format("%Y-%m-%d").to_string() != value {
        return Err(invalid_registrar_response());
    }
    Ok(date)
}

fn map_schedule_event(dto: CampusScheduleDto) -> Result<ScheduleEvent, Error> {
    let kind = match dto.kind.as_str() {
        "course" => ScheduleEventKind::Course,
        "exam" => ScheduleEventKind::Exam,
        "event" => ScheduleEventKind::Event,
        "deadline" => ScheduleEventKind::Deadline,
        "reminder" => ScheduleEventKind::Reminder,
        _ => return Err(invalid_registrar_response()),
    };
    if !valid_required_text(&dto.title) {
        return Err(invalid_registrar_response());
    }
    let starts_at = chrono::DateTime::parse_from_rfc3339(&dto.starts_at)
        .map_err(|_| invalid_registrar_response())?
        .with_timezone(&Utc);
    let ends_at = dto
        .ends_at
        .as_deref()
        .map(|value| {
            chrono::DateTime::parse_from_rfc3339(value)
                .map(|value| value.with_timezone(&Utc))
                .map_err(|_| invalid_registrar_response())
        })
        .transpose()?;
    if ends_at.is_some_and(|end| end < starts_at) {
        return Err(invalid_registrar_response());
    }
    Ok(ScheduleEvent::new(
        dto.title,
        kind,
        starts_at,
        ends_at,
        dto.all_day,
        optional_display_text(dto.location)?,
        optional_display_text(dto.description)?,
    ))
}

pub(crate) fn map_exam(dto: CampusExamDto) -> Result<Exam, Error> {
    let weekday = match dto.exam_weekday.as_str() {
        "monday" => ExamWeekday::Monday,
        "tuesday" => ExamWeekday::Tuesday,
        "wednesday" => ExamWeekday::Wednesday,
        "thursday" => ExamWeekday::Thursday,
        "friday" => ExamWeekday::Friday,
        "saturday" => ExamWeekday::Saturday,
        "sunday" => ExamWeekday::Sunday,
        _ => return Err(invalid_registrar_response()),
    };
    if !valid_campus_month_day(dto.exam_month, dto.exam_day)
        || !valid_text(&dto.course_code)
        || !valid_text(&dto.course_sequence)
        || !valid_required_text(&dto.course_name)
        || !valid_text(&dto.exam_session)
        || !valid_text(&dto.schedule_raw)
        || !valid_text(&dto.location)
    {
        return Err(invalid_registrar_response());
    }
    let schedule_label = if dto.schedule_raw.trim().is_empty() {
        dto.exam_session.clone()
    } else {
        dto.schedule_raw.clone()
    };
    if schedule_label.trim().is_empty() {
        return Err(invalid_registrar_response());
    }
    Ok(Exam::new(
        dto.course_code,
        dto.course_sequence,
        dto.course_name,
        dto.exam_month,
        dto.exam_day,
        weekday,
        schedule_label,
        dto.location,
        optional_display_text(dto.department)?,
        optional_display_text(dto.category)?,
        optional_display_text(dto.instructor)?,
        dto.headcount,
    ))
}

fn valid_campus_month_day(month: u8, day: u8) -> bool {
    NaiveDate::from_ymd_opt(2000, u32::from(month), u32::from(day)).is_some()
}

fn valid_required_text(value: &str) -> bool {
    !value.trim().is_empty() && valid_text(value)
}

fn valid_text(value: &str) -> bool {
    value.len() <= 8192 && !value.chars().any(char::is_control)
}

fn optional_display_text(value: Option<String>) -> Result<Option<String>, Error> {
    match value {
        None => Ok(None),
        Some(value)
            if value.len() > 8192
                || value.chars().any(|character| {
                    character.is_control() && !matches!(character, '\n' | '\r' | '\t')
                }) =>
        {
            Err(invalid_registrar_response())
        }
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => Ok(Some(value)),
    }
}

fn invalid_registrar_response() -> Error {
    Error::new(Service::Registrar, ErrorCode::InvalidResponse)
}

fn map_learn_term_calendar(dto: LearnTermCalendarDto) -> Result<LearnTermCalendar, Error> {
    if dto.upcoming.len() > 8 {
        return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
    }
    let mut ids = std::collections::HashSet::with_capacity(dto.upcoming.len() + 1);
    let current = map_learn_term(dto.current, &mut ids)?;
    let upcoming = dto
        .upcoming
        .into_iter()
        .map(|term| map_learn_term(term, &mut ids))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(LearnTermCalendar::new(current, upcoming))
}

fn map_learn_term(
    dto: LearnTermDto,
    seen_ids: &mut std::collections::HashSet<String>,
) -> Result<AcademicTerm, Error> {
    let invalid = || Error::new(Service::Learn, ErrorCode::InvalidResponse);
    if !valid_required_text(&dto.id)
        || dto.id.len() > 128
        || !seen_ids.insert(dto.id)
        || !valid_required_text(&dto.label)
    {
        return Err(invalid());
    }
    let starts_on = parse_term_date(&dto.start_date)?;
    let ends_on = parse_term_date(&dto.end_date)?;
    let teaching_week_one = parse_term_date(&dto.first_day)?;
    let span = (ends_on - starts_on).num_days();
    let first_day_offset = (teaching_week_one - starts_on).num_days();
    let calculated_weeks = (ends_on - teaching_week_one).num_days().div_euclid(7) + 1;
    if starts_on > ends_on
        || !(0..=370).contains(&span)
        || !(-6..=2).contains(&first_day_offset)
        || teaching_week_one.weekday().number_from_monday() != 1
        || !(1..=80).contains(&dto.week_count)
        || i64::from(dto.week_count) != calculated_weeks
    {
        return Err(invalid());
    }
    Ok(AcademicTerm::new(
        dto.label,
        starts_on,
        ends_on,
        teaching_week_one,
        dto.week_count,
    ))
}

fn parse_term_date(value: &str) -> Result<NaiveDate, Error> {
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| Error::new(Service::Learn, ErrorCode::InvalidResponse))?;
    if date.format("%Y-%m-%d").to_string() != value {
        return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
    }
    Ok(date)
}

fn map_school_calendar(
    dto: SchoolCalendarDto,
    query: SchoolCalendarQuery,
) -> Result<SchoolCalendarImage, Error> {
    let invalid = || Error::new(Service::Calendar, ErrorCode::InvalidResponse);
    let selected_year = query.year().unwrap_or(dto.latest_year);
    if !(2000..=2100).contains(&dto.latest_year)
        || dto.year < 2000
        || dto.year > dto.latest_year
        || dto.year != selected_year
        || dto.semester != query.semester().as_str()
        || dto.language != query.language().as_str()
        || dto.image_bytes.len() < 4
        || dto.image_bytes.len() > 12 * 1024 * 1024
        || !dto.image_bytes.starts_with(&[0xff, 0xd8])
        || !dto.image_bytes.ends_with(&[0xff, 0xd9])
    {
        return Err(invalid());
    }
    if crate::captcha_image::jpeg_dimensions(&dto.image_bytes)
        .filter(|(width, height)| {
            *width > 0
                && *height > 0
                && *width <= 12_000
                && *height <= 12_000
                && u64::from(*width) * u64::from(*height) <= 80_000_000
        })
        .is_none()
    {
        return Err(invalid());
    }
    let semester = query.semester();
    let language = query.language();
    Ok(SchoolCalendarImage::new(
        dto.latest_year,
        dto.year,
        semester,
        language,
        dto.image_bytes,
    ))
}

fn calendar_failure(runtime: &CampusRuntime) -> Error {
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Calendar, code)
}

fn calendar_metadata(
    generated_at: &str,
    source: &str,
    status: &str,
) -> Result<ReadMetadata, Error> {
    if source != "live" || status != "ready" {
        return Err(Error::new(Service::Calendar, ErrorCode::InvalidResponse));
    }
    let observed_at = chrono::DateTime::parse_from_rfc3339(generated_at)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| Error::new(Service::Calendar, ErrorCode::InvalidResponse))?;
    Ok(ReadMetadata::new(
        ReadSource::Live,
        CacheFreshness::NotApplicable,
        observed_at,
        ReadCoverage::Complete,
        None,
    ))
}

/// INFO news operations borrowed from one client runtime.
pub struct NewsClient<'client> {
    runtime: &'client mut CampusRuntime,
    client_id: uuid::Uuid,
    cache_source: ReadSource,
}

impl NewsClient<'_> {
    /// Reads validated filter choices from INFO. Each successful catalog read
    /// invalidates references returned by earlier catalog reads from this
    /// Client. This is a live-only read and is not served from cache.
    pub async fn catalog(&mut self) -> Result<ReadResult<NewsCatalog>, Error> {
        self.runtime.clear_info_failure_code();
        let dto = self
            .runtime
            .load_info_news_catalog()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        if dto.source != "live" {
            return Err(Error::new(Service::News, ErrorCode::InvalidResponse));
        }
        let channel_coverage = match (dto.status.as_str(), dto.channel_error.as_deref()) {
            ("ready", None) => NewsCatalogCoverage::Complete,
            ("partial", Some(_)) => NewsCatalogCoverage::Partial,
            _ => return Err(Error::new(Service::News, ErrorCode::InvalidResponse)),
        };
        let observed_at = chrono::DateTime::parse_from_rfc3339(&dto.generated_at)
            .map(|value| value.with_timezone(&Utc))
            .map_err(|_| Error::new(Service::News, ErrorCode::InvalidResponse))?;

        let generation = self.runtime.local_read_hub.bump_news_filter_generation();
        let sources = dto
            .sources
            .into_iter()
            .map(|option| {
                NewsSource::new(
                    NewsSourceRef::new(self.client_id, generation, option.id),
                    option.label,
                )
            })
            .collect();
        let channels = dto
            .channels
            .into_iter()
            .map(|option| {
                NewsChannel::new(
                    NewsChannelRef::new(
                        self.client_id,
                        generation,
                        option.id,
                        option.label.clone(),
                    ),
                    option.label,
                )
            })
            .collect();
        let coverage = match channel_coverage {
            NewsCatalogCoverage::Complete => ReadCoverage::Complete,
            NewsCatalogCoverage::Partial => {
                ReadCoverage::Partial(IncompleteReason::CompletionUnconfirmed)
            }
        };
        let metadata = ReadMetadata::new(
            ReadSource::Live,
            CacheFreshness::NotApplicable,
            observed_at,
            coverage,
            None,
        );
        Ok(ReadResult::new(
            NewsCatalog::new(sources, channels, channel_coverage),
            metadata,
        ))
    }

    /// Reads the current account's subscription rules. Every successful read
    /// replaces the runtime selectors and invalidates earlier rule references.
    pub async fn subscriptions(&mut self) -> Result<ReadResult<NewsSubscriptions>, Error> {
        self.runtime.clear_info_failure_code();
        let dto = self
            .runtime
            .load_info_news_subscriptions()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        let metadata = news_metadata(
            self.runtime,
            Some(&dto.generated_at),
            Some(&dto.source),
            Some(&dto.status),
            None,
            self.cache_source,
        )?;
        let generation = self
            .runtime
            .local_read_hub
            .bump_news_subscription_generation();
        let rules = dto
            .rules
            .into_iter()
            .map(|rule| {
                NewsSubscription::new(
                    NewsSubscriptionRef::new(self.client_id, generation, rule.selector),
                    rule.title,
                    rule.order,
                    rule.sources,
                    rule.channels,
                    rule.keyword,
                )
            })
            .collect();
        Ok(ReadResult::new(NewsSubscriptions::new(rules), metadata))
    }

    /// Reads one page of articles for a rule selected from this client's most
    /// recent subscription result. It does not claim that later pages have
    /// been fetched.
    pub async fn subscription_articles(
        &mut self,
        reference: &NewsSubscriptionRef,
        page: u32,
    ) -> Result<ReadResult<NewsPage>, Error> {
        if !(1..=100).contains(&page) {
            return Err(Error::new(Service::News, ErrorCode::InvalidInput));
        }
        if !reference.belongs_to(self.client_id, self.runtime.local_read_hub.news_subscription_generation())
            || !self
                .runtime
                .info_news_subscription_reference_is_current(reference.selector())
        {
            return Err(Error::new(Service::News, ErrorCode::ContextMismatch));
        }
        self.runtime.clear_info_failure_code();
        let dto = self
            .runtime
            .load_info_news_subscription_page(reference.selector().to_owned(), page)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        if dto.feed != "subscription" {
            return Err(Error::new(Service::News, ErrorCode::InvalidResponse));
        }
        let metadata = news_metadata(
            self.runtime,
            dto.generated_at.as_deref(),
            dto.source.as_deref(),
            dto.status.as_deref(),
            dto.error.as_deref(),
            self.cache_source,
        )?;
        let items = self.map_news_articles(dto.items)?;
        Ok(ReadResult::new(NewsPage::new(page, items), metadata))
    }

    /// Reads the complete bounded favorites collection for the current
    /// Identity account. The Rust runtime rejects incomplete pagination.
    pub async fn favorites(&mut self) -> Result<ReadResult<NewsFavorites>, Error> {
        self.runtime.clear_info_failure_code();
        let dto = self
            .runtime
            .load_info_news_favorites()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        let metadata = news_metadata(
            self.runtime,
            Some(&dto.generated_at),
            Some(&dto.source),
            Some(&dto.status),
            None,
            self.cache_source,
        )?;
        if dto.empty != dto.items.is_empty() {
            return Err(Error::new(Service::News, ErrorCode::InvalidResponse));
        }
        let items = self.map_news_articles(dto.items)?;
        Ok(ReadResult::new(NewsFavorites::new(items), metadata))
    }

    /// Reads one validated list or search page with explicit cache behavior.
    pub async fn articles(
        &mut self,
        query: NewsQuery,
        policy: crate::read::ReadPolicy,
    ) -> Result<ReadResult<NewsPage>, Error> {
        let generation = self.runtime.local_read_hub.news_filter_generation();
        let valid_filter_refs = match query.kind() {
            NewsQueryKind::List {
                source, channel, ..
            } => {
                source
                    .as_ref()
                    .is_none_or(|reference| reference.belongs_to(self.client_id, generation))
                    && channel
                        .as_ref()
                        .is_none_or(|reference| reference.belongs_to(self.client_id, generation))
            }
            NewsQueryKind::Search { channel, .. } => channel
                .as_ref()
                .is_none_or(|reference| reference.belongs_to(self.client_id, generation)),
        };
        if !valid_filter_refs {
            return Err(Error::new(Service::News, ErrorCode::ContextMismatch));
        }
        self.runtime.clear_info_failure_code();
        let dto = match query.kind() {
            NewsQueryKind::List {
                page_size,
                source,
                channel,
            } => {
                self.runtime
                    .load_info_news_with_policy(
                        query.page(),
                        page_size.get(),
                        source.as_ref().map(|reference| reference.id().to_owned()),
                        channel.as_ref().map(|reference| reference.id().to_owned()),
                        policy,
                    )
                    .await
            }
            NewsQueryKind::Search {
                keyword,
                channel,
                exact_match,
            } => {
                self.runtime
                    .search_info_news_with_policy(
                        query.page(),
                        keyword.clone(),
                        channel
                            .as_ref()
                            .map(|reference| reference.label().to_owned()),
                        *exact_match,
                        policy,
                    )
                    .await
            }
        }
        .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;

        let metadata = news_metadata(
            self.runtime,
            dto.generated_at.as_deref(),
            dto.source.as_deref(),
            dto.status.as_deref(),
            dto.error.as_deref(),
            self.cache_source,
        )?;
        let items = self.map_news_articles(dto.items)?;
        Ok(ReadResult::new(
            NewsPage::new(query.page(), items),
            metadata,
        ))
    }

    fn map_news_articles(
        &mut self,
        items: Vec<InfoNewsItemDto>,
    ) -> Result<Vec<NewsArticle>, Error> {
        let generation = self.runtime.info_news_link_generation();
        if !self.runtime.info_news_link_snapshot_is_current(generation) {
            return Err(Error::new(Service::News, ErrorCode::ContextMismatch));
        }
        items
            .into_iter()
            .map(|item| {
                if !self
                    .runtime
                    .info_news_article_reference_is_current(generation, &item.id)
                {
                    return Err(Error::new(Service::News, ErrorCode::InvalidResponse));
                }
                Ok(NewsArticle::new(
                    ArticleRef::new(self.client_id, generation, item.id),
                    item.title,
                    item.published_at,
                    item.source,
                    item.topped,
                    item.channel,
                    item.favorited,
                ))
            })
            .collect()
    }

    /// Reads detail only for an article selected by this client's current
    /// news list or search result. A stale or foreign reference is rejected
    /// before any cache lookup, handoff, or HTTP request.
    pub async fn article(
        &mut self,
        reference: &ArticleRef,
        policy: crate::read::ReadPolicy,
    ) -> Result<ReadResult<ArticleDetail>, Error> {
        if !reference.belongs_to(self.client_id) {
            return Err(Error::new(Service::News, ErrorCode::ContextMismatch));
        }
        let (generation, article_id) = reference.selector();
        if !self.runtime.info_news_link_snapshot_is_current(generation)
            || !self
                .runtime
                .info_news_article_reference_is_current(generation, article_id)
        {
            return Err(Error::new(Service::News, ErrorCode::ContextMismatch));
        }

        self.runtime.clear_info_failure_code();
        let dto = self
            .runtime
            .load_info_news_detail_result_with_policy(article_id.to_owned(), policy)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        let metadata = news_metadata(
            self.runtime,
            Some(&dto.generated_at),
            Some(&dto.source),
            Some(&dto.status),
            dto.error.as_deref(),
            self.cache_source,
        )?;
        let detail = ArticleDetail::new(
            dto.title,
            dto.content_html,
            dto.summary,
            dto.attachments
                .into_iter()
                .map(|attachment| NewsAttachment::with_id(attachment.name, Some(attachment.id)))
                .collect(),
        );
        Ok(ReadResult::new(detail, metadata))
    }

    /// Adds one article selected from this client's current news result to the
    /// account's favorites.
    ///
    /// A foreign, stale, or replaced reference is refused before any request.
    /// The write is dispatched at most once; an outcome the service does not
    /// confirm is reported as [`ErrorCode::OutcomeUnconfirmed`] and is never
    /// resolved by sending it again, so the caller must read the favorites
    /// list to learn what the account now holds.
    pub async fn add_favorite(&mut self, reference: &ArticleRef) -> Result<(), Error> {
        let (generation, article_id) = self.require_article(reference)?;
        self.runtime.clear_info_failure_code();
        self.runtime
            .add_info_news_favorite(generation, article_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        Ok(())
    }

    /// Removes one article selected from this client's current news result
    /// from the account's favorites.
    pub async fn remove_favorite(&mut self, reference: &ArticleRef) -> Result<(), Error> {
        let (generation, article_id) = self.require_article(reference)?;
        self.runtime.clear_info_failure_code();
        self.runtime
            .remove_info_news_favorite(generation, article_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        Ok(())
    }

    fn require_article(&mut self, reference: &ArticleRef) -> Result<(u64, String), Error> {
        if !reference.belongs_to(self.client_id) {
            return Err(Error::new(Service::News, ErrorCode::ContextMismatch));
        }
        let (generation, article_id) = reference.selector();
        if !self.runtime.info_news_link_snapshot_is_current(generation)
            || !self
                .runtime
                .info_news_article_reference_is_current(generation, article_id)
        {
            return Err(Error::new(Service::News, ErrorCode::ContextMismatch));
        }
        Ok((generation, article_id.to_owned()))
    }

    /// Adds one subscription rule for a source or a channel, or both, from this
    /// client's latest catalog read.
    ///
    /// At least one of them must be given: a rule with neither condition cannot
    /// be expressed by the service, so it is refused locally and nothing is
    /// sent.  The same condition is not sent twice without a fresh subscription
    /// read in between, because the service stores a second rule rather than
    /// deduplicating it.
    pub async fn add_subscription(
        &mut self,
        channel: Option<&NewsChannelRef>,
        source: Option<&NewsSourceRef>,
        keyword: Option<&str>,
    ) -> Result<(), Error> {
        let generation = self.runtime.local_read_hub.news_filter_generation();
        let channel_id = match channel {
            Some(reference) if reference.belongs_to(self.client_id, generation) => {
                Some(reference.id().to_owned())
            }
            Some(_) => return Err(Error::new(Service::News, ErrorCode::ContextMismatch)),
            None => None,
        };
        let source_id = match source {
            Some(reference) if reference.belongs_to(self.client_id, generation) => {
                Some(reference.id().to_owned())
            }
            Some(_) => return Err(Error::new(Service::News, ErrorCode::ContextMismatch)),
            None => None,
        };
        if channel_id.is_none() && source_id.is_none() {
            return Err(Error::new(Service::News, ErrorCode::InvalidInput));
        }
        let keyword = keyword
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        self.runtime.clear_info_failure_code();
        self.runtime
            .add_info_news_subscription(channel_id, source_id, keyword)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        Ok(())
    }

    /// Removes one subscription rule selected from this client's latest
    /// subscription result.
    pub async fn remove_subscription(
        &mut self,
        reference: &NewsSubscriptionRef,
    ) -> Result<(), Error> {
        if !reference.belongs_to(self.client_id, self.runtime.local_read_hub.news_subscription_generation())
            || !self
                .runtime
                .info_news_subscription_reference_is_current(reference.selector())
        {
            return Err(Error::new(Service::News, ErrorCode::ContextMismatch));
        }
        let selector = reference.selector().to_owned();
        self.runtime.clear_info_failure_code();
        self.runtime
            .remove_info_news_subscription(selector)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))?;
        Ok(())
    }
}

fn map_course_files(
    dto: LearnFileListDto,
    course: &CourseRef,
    client_id: uuid::Uuid,
    course_generation: u64,
    file_generation: u64,
) -> Result<ReadResult<CourseFiles>, Error> {
    if dto.course_id != course.course_id() {
        return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
    }
    let metadata =
        live_learn_collection_metadata(&dto.source, &dto.status, &dto.generated_at, dto.complete)?;
    let mut seen = std::collections::HashSet::new();
    let files = dto
        .files
        .into_iter()
        .map(|file| {
            if !valid_selector(&file.id)
                || !seen.insert(file.id.clone())
                || file.title.trim().is_empty()
                || file.title.chars().any(char::is_control)
                || file.suggested_filename.trim().is_empty()
                || file.suggested_filename.chars().any(char::is_control)
                || !valid_optional_text(file.description.as_deref(), true)
                || !valid_optional_text(file.size.as_deref(), false)
                || !valid_optional_text(file.uploaded_at.as_deref(), false)
                || !valid_optional_text(file.file_type.as_deref(), false)
            {
                return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
            }
            let reference = CourseFileRef::new(
                client_id,
                course_generation,
                file_generation,
                course.course_id().to_owned(),
                file.id,
            );
            Ok(CourseFile::new(
                reference,
                file.title,
                file.suggested_filename,
                file.description,
                file.size,
                file.uploaded_at,
                file.file_type,
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ReadResult::new(CourseFiles::new(files), metadata))
}

fn map_course_file_categories(
    dto: LearnFileCategoryListDto,
    course: &CourseRef,
) -> Result<ReadResult<CourseFileCategories>, Error> {
    if dto.course_id != course.course_id() {
        return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
    }
    let metadata = live_learn_metadata(&dto.source, &dto.status, &dto.generated_at)?;
    let categories = dto
        .categories
        .into_iter()
        .map(|category| {
            if !valid_selector(&category.selector)
                || category.title.trim().is_empty()
                || category.title.chars().any(char::is_control)
            {
                return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
            }
            Ok(CourseFileCategory::new(category.title))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ReadResult::new(
        CourseFileCategories::new(categories),
        metadata,
    ))
}

fn map_course_discussions(
    dto: LearnDiscussionListDto,
    course: &CourseRef,
) -> Result<ReadResult<CourseDiscussions>, Error> {
    if dto.course_id != course.course_id() {
        return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
    }
    let metadata =
        live_learn_collection_metadata(&dto.source, &dto.status, &dto.generated_at, dto.complete)?;
    let discussions = dto
        .items
        .into_iter()
        .map(|item| {
            if !valid_selector(&item.selector)
                || item.title.trim().is_empty()
                || item.title.chars().any(char::is_control)
                || item.publisher_name.trim().is_empty()
                || item.publisher_name.chars().any(char::is_control)
                || item.published_at.trim().is_empty()
                || item.published_at.chars().any(char::is_control)
                || !valid_optional_text(item.last_reply_at.as_deref(), false)
            {
                return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
            }
            Ok(CourseDiscussion::new(
                item.selector,
                item.title,
                item.publisher_name,
                item.published_at,
                item.last_reply_at,
                item.reply_count,
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ReadResult::new(
        CourseDiscussions::new(discussions),
        metadata,
    ))
}

fn live_learn_collection_metadata(
    source: &str,
    status: &str,
    generated_at: &str,
    complete: bool,
) -> Result<ReadMetadata, Error> {
    let coverage = match (source, status, complete) {
        ("live", "ready", true) => ReadCoverage::Complete,
        ("live", "partial", false) => ReadCoverage::Partial(IncompleteReason::ReadLimitReached),
        _ => return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse)),
    };
    Ok(ReadMetadata::new(
        ReadSource::Live,
        CacheFreshness::NotApplicable,
        parse_required_time(generated_at)?,
        coverage,
        None,
    ))
}

fn valid_optional_text(value: Option<&str>, allow_multiline: bool) -> bool {
    value.is_none_or(|value| {
        value.len() <= 8192
            && !value.trim().is_empty()
            && !value.chars().any(|character| {
                character.is_control()
                    && !(allow_multiline && matches!(character, '\n' | '\r' | '\t'))
            })
    })
}

fn saved_file_matches(dto: &LearnFileDownloadDto, reference: &CourseFileRef) -> bool {
    dto.course_id == reference.course_id()
        && dto.file_id == reference.file_id()
        && dto.source == "live"
        && dto.status == "ready"
}

/// Network-learning course and assignment reads backed by this client's
/// shared Identity and Learn service sessions.
pub struct LearnClient<'client> {
    runtime: &'client mut CampusRuntime,
    client_id: uuid::Uuid,
    cache_source: ReadSource,
}

impl LearnClient<'_> {
    /// Reads the current course directory. The Runtime may use its validated
    /// account/semester cache or refresh it through the shared transport.
    pub async fn courses(&mut self) -> Result<ReadResult<CourseCatalog>, Error> {
        self.courses_with_policy(ReadPolicy::PreferFreshCache).await
    }

    pub async fn courses_with_policy(
        &mut self,
        policy: ReadPolicy,
    ) -> Result<ReadResult<CourseCatalog>, Error> {
        let dto = self
            .runtime
            .load_learn_courses_with_policy(to_runtime_read_policy(policy))
            .await
            .map_err(|_| {
                if matches!(policy, ReadPolicy::CacheOnly) {
                    Error::new(Service::Learn, ErrorCode::CacheMiss)
                } else {
                    learn_failure(self.runtime)
                }
            })?;
        let metadata = course_metadata(&dto, self.cache_source)?;
        let mut seen = std::collections::HashSet::new();
        let mut course_ids = Vec::with_capacity(dto.courses.len());
        for course in &dto.courses {
            if !valid_selector(&course.course_id)
                || course.title.trim().is_empty()
                || course.title.chars().any(char::is_control)
                || !seen.insert(course.course_id.clone())
            {
                return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
            }
            course_ids.push(course.course_id.clone());
        }
        let generation = self
            .runtime
            .local_read_hub
            .record_learn_catalog(dto.semester.clone(), course_ids);
        let courses = dto
            .courses
            .into_iter()
            .map(|course| {
                Course::new(
                    CourseRef::new(self.client_id, generation, course.course_id),
                    course.course_code,
                    course.title,
                    course.instructor,
                    course.semester,
                )
            })
            .collect();
        Ok(ReadResult::new(
            CourseCatalog::new(dto.semester, courses),
            metadata,
        ))
    }

    /// Reads the active and expired announcements for a course selected from
    /// this client's latest course directory. Fresh and eligible stale cache
    /// results retain their source and freshness metadata.
    pub async fn announcements(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<CourseAnnouncements>, Error> {
        if !course.belongs_to(self.client_id, self.runtime.local_read_hub.learn_course_generation()) {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let dto = self
            .runtime
            .load_learn_announcement_list(course.course_id().to_owned())
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        if dto.course_id != course.course_id() {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let metadata = learn_cache_metadata(
            &dto.generated_at,
            &dto.source,
            &dto.status,
            dto.error.is_some(),
            self.cache_source,
        )?;
        let items = dto
            .announcements
            .into_iter()
            .map(|announcement| map_course_announcement(announcement, course.course_id()))
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(ReadResult::new(CourseAnnouncements::new(items), metadata))
    }

    /// Reads all three student assignment buckets for a course selected from
    /// this client's latest `courses` result. The list is live-only and does
    /// not return a cache as if it were current.
    pub async fn homework(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<HomeworkList>, Error> {
        if !course.belongs_to(self.client_id, self.runtime.local_read_hub.learn_course_generation()) {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let generation = self
            .runtime
            .local_read_hub
            .ensure_learn_homework_generation();
        let selected_at = Instant::now();
        let dto = self
            .runtime
            .load_learn_homework_enriched(course.course_id().to_owned())
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        if dto.course_id != course.course_id() {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let metadata = live_learn_metadata(&dto.source, &dto.status, &dto.generated_at)?;
        let items = dto
            .items
            .into_iter()
            .map(|item| {
                if !valid_selector(&item.selector)
                    || item.title.trim().is_empty()
                    || item.title.chars().any(char::is_control)
                {
                    return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
                }
                let state = match item.state.as_str() {
                    "pending" => HomeworkState::Pending,
                    "submitted" => HomeworkState::Submitted,
                    "graded" => HomeworkState::Graded,
                    _ => return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse)),
                };
                Ok(Homework::new(
                    HomeworkRef::new_at(
                        self.client_id,
                        self.runtime.local_read_hub.learn_course_generation(),
                        generation,
                        course.course_id().to_owned(),
                        item.selector,
                        item.detail_available,
                        selected_at,
                    ),
                    item.title,
                    state,
                    parse_required_time(&item.due_at)?,
                    parse_optional_time(item.late_due_at.as_deref())?,
                    parse_optional_time(item.submitted_at.as_deref())?,
                    parse_optional_time(item.graded_at.as_deref())?,
                )
                .with_grading(
                    item.grade,
                    item.grade_level,
                    item.grader_name,
                    item.grade_content,
                    item.is_late_submission,
                ))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(ReadResult::new(HomeworkList::new(items), metadata))
    }

    /// Reads detail for an assignment selected from this client's latest
    /// homework list. Foreign, stale, or unavailable selectors are rejected
    /// before any authentication handoff or network request.
    pub async fn homework_detail(
        &mut self,
        reference: &HomeworkRef,
    ) -> Result<ReadResult<HomeworkDetail>, Error> {
        if !reference.belongs_to(
            self.client_id,
            self.runtime.local_read_hub.learn_course_generation(),
            self.runtime.local_read_hub.learn_homework_generation(),
        ) {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        if !reference.detail_available() {
            return Err(Error::new(Service::Learn, ErrorCode::InvalidInput));
        }
        let dto = self
            .runtime
            .load_learn_homework_detail_enriched(reference.selector().to_owned())
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        if dto.selector != reference.selector() {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let metadata = live_learn_metadata(&dto.source, &dto.status, &dto.generated_at)?;
        let detail = HomeworkDetail::new(
            dto.description,
            dto.answer_content,
            dto.submitted_content,
            dto.attachments
                .into_iter()
                .map(map_homework_attachment)
                .collect::<Result<Vec<_>, _>>()?,
        )
        .with_grading(
            dto.grade,
            dto.grade_level,
            dto.grader_name,
            dto.grade_content,
            parse_optional_time(dto.graded_at.as_deref())?,
        );
        Ok(ReadResult::new(detail, metadata))
    }

    /// Reads the course's homework grade summary and itemized assignments
    /// (including numeric scores, grade levels, grader names, and comments).
    pub async fn homework_grades(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<HomeworkGradeReport>, Error> {
        let result = self.homework(course).await?;
        let (list, metadata) = result.into_parts();
        let report = HomeworkGradeReport::from_items(list.items().to_vec());
        Ok(ReadResult::new(report, metadata))
    }

    /// Reads the bounded live file list for a course selected from this
    /// client's latest course directory. A list capped by the service is
    /// returned with partial coverage rather than represented as complete.
    pub async fn files(&mut self, course: &CourseRef) -> Result<ReadResult<CourseFiles>, Error> {
        if !course.belongs_to(self.client_id, self.runtime.local_read_hub.learn_course_generation()) {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let generation = self
            .runtime
            .local_read_hub
            .ensure_learn_file_generation();
        let dto = self
            .runtime
            .load_learn_files(course.course_id().to_owned())
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        map_course_files(
            dto,
            course,
            self.client_id,
            self.runtime.local_read_hub.learn_course_generation(),
            generation,
        )
    }

    /// Reads all verified category labels for a course selected from this
    /// client's latest course directory. Category IDs are not exposed because
    /// no category-specific query is currently part of the public contract.
    pub async fn file_categories(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<CourseFileCategories>, Error> {
        if !course.belongs_to(self.client_id, self.runtime.local_read_hub.learn_course_generation()) {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let dto = self
            .runtime
            .load_learn_file_categories(course.course_id().to_owned())
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        map_course_file_categories(dto, course)
    }

    /// Reads the live discussion list for a course selected from this
    /// client's latest course directory. A list capped by the service carries
    /// partial coverage metadata.
    pub async fn discussions(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<CourseDiscussions>, Error> {
        if !course.belongs_to(self.client_id, self.runtime.local_read_hub.learn_course_generation()) {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let dto = self
            .runtime
            .load_learn_discussions(course.course_id().to_owned())
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        map_course_discussions(dto, course)
    }

    /// Reads one course discussion topic and its replies from the current
    /// Learn session. `discussion_selector` matches `CourseDiscussion::selector`.
    pub async fn discussion_detail(
        &mut self,
        course_id: &str,
        discussion_selector: &str,
    ) -> Result<CourseDiscussionDetail, Error> {
        let course_id = course_id.trim();
        let selector = discussion_selector.trim();
        if course_id.is_empty() || selector.is_empty() {
            return Err(Error::new(Service::Learn, ErrorCode::InvalidInput));
        }
        let detail = self
            .runtime
            .load_learn_discussion_detail(course_id.to_owned(), selector.to_owned())
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        Ok(CourseDiscussionDetail {
            course_id: detail.course_id,
            selector: detail.selector,
            title: detail.title,
            board_name: detail.board_name,
            author_name: detail.author_name,
            published_at: detail.published_at,
            content: detail.content,
            reply_count: detail.reply_count,
            view_count: detail.view_count,
            replies: detail
                .replies
                .into_iter()
                .map(|r| CourseDiscussionReply {
                    selector: r.selector,
                    floor: r.floor,
                    author_name: r.author_name,
                    published_at: r.published_at,
                    content: r.content,
                })
                .collect(),
        })
    }

    /// Saves a file selected from this client's latest course-file observation
    /// to a caller-chosen path. The reference expires after five minutes or
    /// when the course/file list is refreshed. The Runtime re-reads the file
    /// directory and refuses to overwrite an existing destination.
    pub async fn save_file(
        &mut self,
        reference: &CourseFileRef,
        destination: impl AsRef<std::path::Path>,
    ) -> Result<SavedCourseFile, Error> {
        if !reference.belongs_to(
            self.client_id,
            self.runtime.local_read_hub.learn_course_generation(),
            self.runtime.local_read_hub.learn_file_generation(),
        ) {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        let destination = destination
            .as_ref()
            .to_str()
            .ok_or_else(|| Error::new(Service::Local, ErrorCode::InvalidInput))?;
        let dto = self
            .runtime
            .download_learn_file(
                reference.course_id().to_owned(),
                reference.file_id().to_owned(),
                destination.to_owned(),
            )
            .await
            .map_err(|_| learn_failure(self.runtime))?;
        if !saved_file_matches(&dto, reference) {
            return Err(Error::new(Service::Learn, ErrorCode::ContextMismatch));
        }
        parse_required_time(&dto.generated_at)?;
        Ok(SavedCourseFile::new(dto.bytes_written))
    }

    async fn resolve_write_context(
        &mut self,
    ) -> Result<
        (
            crate::learn_write::LearnWriteAdapter,
            crate::session::BoundCsrfToken,
        ),
        Error,
    > {
        if let Some(ctx) = self.runtime.learn_write_context() {
            return Ok(ctx);
        }
        self.runtime
            .establish_service_session("learn".to_owned())
            .await
            .map_err(|_| Error::new(Service::Learn, ErrorCode::SessionRequired))?;
        self.runtime
            .learn_write_context()
            .ok_or_else(|| Error::new(Service::Learn, ErrorCode::SessionRequired))
    }

    /// Marks a Web Learning course announcement as read.
    pub async fn mark_announcement_read(
        &mut self,
        course_id: &str,
        announcement_id: &str,
    ) -> Result<crate::learn_write::LearnAnnouncementReadReceipt, Error> {
        let (adapter, csrf) = self.resolve_write_context().await?;
        adapter
            .mark_announcement_read(&csrf, course_id, announcement_id)
            .await
            .map_err(crate::client_extra::map_learn_write_error)
    }

    /// Favorites or unfavorites a Web Learning course announcement.
    pub async fn set_announcement_favorite(
        &mut self,
        announcement_id: &str,
        favorited: bool,
    ) -> Result<bool, Error> {
        let (adapter, csrf) = self.resolve_write_context().await?;
        adapter
            .set_announcement_favorite(&csrf, announcement_id, favorited)
            .await
            .map_err(crate::client_extra::map_learn_write_error)
    }

    /// Submits a student homework assignment (text and/or file attachment) to
    /// Web Learning (`learn.tsinghua.edu.cn`).
    ///
    /// **Note:** Homework submission is a one-shot, non-idempotent write against
    /// the course assignment endpoint and is never retried automatically.
    pub async fn submit_homework(
        &mut self,
        submission: &crate::learn_write::LearnHomeworkSubmission,
    ) -> Result<crate::learn_write::LearnWriteReceipt, Error> {
        let (adapter, csrf) = self.resolve_write_context().await?;
        adapter
            .submit_homework(&csrf, submission)
            .await
            .map_err(crate::client_extra::map_learn_write_error)
    }

    /// Exports structured Web Learning events to an RFC 5545 `.ics` calendar string.
    pub fn build_learn_ics_calendar(
        &self,
        calendar_name: impl Into<String>,
        events: Vec<crate::api::extra_services::LearnIcsEventInputDto>,
    ) -> Result<String, Error> {
        crate::api::extra_services::build_learn_ics_calendar(calendar_name.into(), events)
            .map_err(|_| Error::new(Service::Learn, ErrorCode::InvalidInput))
    }
}

pub(crate) fn course_metadata(
    dto: &LearnCourseListDto,
    cache_source: ReadSource,
) -> Result<ReadMetadata, Error> {
    learn_cache_metadata(
        &dto.generated_at,
        &dto.source,
        &dto.status,
        dto.error.is_some(),
        cache_source,
    )
}

fn map_course_announcement(
    announcement: LearnAnnouncementDto,
    expected_course_id: &str,
) -> Result<CourseAnnouncement, Error> {
    if announcement.course_id != expected_course_id
        || !valid_selector(&announcement.announcement_id)
        || announcement.title.trim().is_empty()
        || announcement.title.chars().any(char::is_control)
    {
        return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
    }
    Ok(CourseAnnouncement::new(
        announcement.course_id,
        announcement.announcement_id,
        announcement.title,
        announcement.publisher,
        announcement.content,
        parse_required_time(&announcement.published_at)?,
        parse_optional_time(announcement.expires_at.as_deref())?,
        announcement.read,
        announcement.important,
        announcement.favorited,
        announcement.attachment_name,
        announcement.expired,
    ))
}

fn learn_cache_metadata(
    generated_at: &str,
    source: &str,
    status: &str,
    has_refresh_error: bool,
    cache_source: ReadSource,
) -> Result<ReadMetadata, Error> {
    let observed_at = parse_required_time(generated_at)?;
    let (source, freshness, refresh_failure) = match (source, status, has_refresh_error) {
        ("live", "ready", false) => (ReadSource::Live, CacheFreshness::NotApplicable, None),
        ("cache", "ready", false) => (cache_source, CacheFreshness::Fresh, None),
        ("cache", "stale", has_err) => (
            cache_source,
            CacheFreshness::Stale,
            has_err.then_some(ErrorCode::ServiceUnavailable),
        ),
        _ => return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse)),
    };
    Ok(ReadMetadata::new(
        source,
        freshness,
        observed_at,
        ReadCoverage::Complete,
        refresh_failure,
    ))
}

fn live_learn_metadata(
    source: &str,
    status: &str,
    generated_at: &str,
) -> Result<ReadMetadata, Error> {
    if source != "live" || status != "ready" {
        return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
    }
    Ok(ReadMetadata::new(
        ReadSource::Live,
        CacheFreshness::NotApplicable,
        parse_required_time(generated_at)?,
        ReadCoverage::Complete,
        None,
    ))
}

fn map_homework_attachment(
    attachment: crate::api::runtime::LearnHomeworkAttachmentDto,
) -> Result<HomeworkAttachment, Error> {
    let kind = match attachment.kind.as_str() {
        "assignment" => HomeworkAttachmentKind::Assignment,
        "answer" => HomeworkAttachmentKind::Answer,
        "submitted" => HomeworkAttachmentKind::Submitted,
        "grade" => HomeworkAttachmentKind::Grade,
        _ => return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse)),
    };
    if attachment.name.trim().is_empty() || attachment.name.chars().any(char::is_control) {
        return Err(Error::new(Service::Learn, ErrorCode::InvalidResponse));
    }
    Ok(HomeworkAttachment::new(
        kind,
        attachment.name,
        attachment.size,
    ))
}

fn learn_failure(runtime: &CampusRuntime) -> Error {
    let code = identity_state_failure_code(runtime, None, ErrorCode::ServiceUnavailable);
    Error::new(Service::Learn, code)
}

pub(crate) fn news_metadata(
    runtime: &CampusRuntime,
    generated_at: Option<&str>,
    source: Option<&str>,
    status: Option<&str>,
    refresh_error: Option<&str>,
    cache_source: ReadSource,
) -> Result<ReadMetadata, Error> {
    let observed_at = generated_at
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc))
        .ok_or_else(|| Error::new(Service::News, ErrorCode::InvalidResponse))?;
    let (source, freshness) = match (source, status) {
        (Some("live"), Some("ready")) => (ReadSource::Live, CacheFreshness::NotApplicable),
        (Some("cache"), Some("ready")) => (cache_source, CacheFreshness::Fresh),
        (Some("cache"), Some("stale")) => (cache_source, CacheFreshness::Stale),
        _ => return Err(Error::new(Service::News, ErrorCode::InvalidResponse)),
    };
    let refresh_failure = (status == Some("stale") && refresh_error.is_some()).then(|| {
        runtime
            .last_info_failure_code()
            .map(info_error_code)
            .unwrap_or(ErrorCode::ServiceUnavailable)
    });
    Ok(ReadMetadata::new(
        source,
        freshness,
        observed_at,
        ReadCoverage::Complete,
        refresh_failure,
    ))
}

fn news_failure(runtime: &CampusRuntime, fallback: ErrorCode) -> Error {
    if runtime.last_error_is_audience_not_supported() {
        return Error::new(Service::News, ErrorCode::AudienceNotSupported);
    }
    if let Some(code) = runtime.last_info_failure_code() {
        return Error::new(Service::News, info_error_code(code));
    }
    let code = identity_state_failure_code(runtime, None, fallback);
    Error::new(Service::News, code)
}

fn info_error_code(diagnostic: &str) -> ErrorCode {
    match diagnostic {
        "info_news_cache_miss" => ErrorCode::CacheMiss,
        "info_news_account_changed" => ErrorCode::ContextMismatch,
        // A write that left this process without a service answer is unknown,
        // not failed, and must not be repeated.  It has its own code so a
        // caller can say "check the list" instead of "try again".
        "info_news_write_unconfirmed" => ErrorCode::OutcomeUnconfirmed,
        "info_news_write_replayed" => ErrorCode::ContextMismatch,
        "info_session_expired" | "info_auth_required" => ErrorCode::SessionExpired,
        "info_transport" | "info_news_transport" => ErrorCode::NetworkUnavailable,
        "info_news_rate_limited" | "info_rate_limited" => ErrorCode::RateLimited,
        "info_news_link_conflict" | "info_news_link_limit" => ErrorCode::InvalidResponse,
        value
            if value.starts_with("info_detail_")
                || value.starts_with("info_catalog_")
                || value.starts_with("info_mapping_")
                || value.starts_with("info_origin_")
                || value.starts_with("info_news_redirect")
                || value == "info_csrf_missing" =>
        {
            ErrorCode::InvalidResponse
        }
        _ => ErrorCode::ServiceUnavailable,
    }
}

/// Operations backed by this client's independent SelfService account session.
pub struct SelfServiceClient<'client> {
    runtime: &'client mut CampusRuntime,
    client_id: uuid::Uuid,
}

impl SelfServiceClient<'_> {
    /// Reads the account summary after checking the SelfService session.
    pub async fn account(&mut self) -> Result<ReadResult<AccountProfile>, Error> {
        require_self_service_session(self.runtime)?;
        self.runtime.clear_usereg_failure_code();
        let value = self.runtime.load_usereg_account().await.map_err(|_| {
            usereg_error(
                self.runtime,
                Service::SelfService,
                ErrorCode::ServiceUnavailable,
                false,
            )
        })?;
        Ok(live_read(AccountProfile::from_runtime(value)))
    }

    /// Reads the complete currently online-device table. Each row contains an
    /// opaque reference bound to this Client and this exact list snapshot.
    pub async fn online_devices(&mut self) -> Result<ReadResult<Vec<OnlineDevice>>, Error> {
        require_self_service_session(self.runtime)?;
        self.runtime.clear_usereg_failure_code();
        let (generation, devices) =
            self.runtime
                .load_usereg_devices_for_sdk()
                .await
                .map_err(|_| {
                    usereg_error(
                        self.runtime,
                        Service::SelfService,
                        ErrorCode::ServiceUnavailable,
                        false,
                    )
                })?;
        Ok(live_read(
            devices
                .into_iter()
                .map(|device| {
                    let reference = DeviceRef::new(self.client_id, generation, device.index);
                    OnlineDevice::from_runtime(device, reference)
                })
                .collect(),
        ))
    }

    /// Reads the usage and balance table. Values retain the units and text
    /// representation supplied by the service.
    pub async fn usage(&mut self) -> Result<ReadResult<UsageBalance>, Error> {
        require_self_service_session(self.runtime)?;
        self.runtime.clear_usereg_failure_code();
        let value = self.runtime.load_usereg_balance().await.map_err(|_| {
            usereg_error(
                self.runtime,
                Service::SelfService,
                ErrorCode::ServiceUnavailable,
                false,
            )
        })?;
        Ok(live_read(UsageBalance::from_runtime(value)))
    }
}

/// Read-only campus-network observations through the shared transport.
pub struct NetworkClient<'client> {
    runtime: &'client mut CampusRuntime,
    owner: uuid::Uuid,
    profiles: &'client mut NetworkProfileStore,
}

impl NetworkClient<'_> {
    /// Borrows local connection-profile operations. These records do not
    /// create or modify either Auth account.
    pub fn profiles(&mut self) -> NetworkProfilesClient<'_> {
        NetworkProfilesClient {
            owner: self.owner,
            store: self.profiles,
        }
    }

    /// Reads the TUNet portal's registration status for the local IPv4.
    ///
    /// This request is read-only and does not log in, disconnect, or store a
    /// third account. It says nothing about general Internet reachability or
    /// system-managed Wi-Fi authentication such as Tsinghua Secure.
    pub async fn observe_portal_status(&mut self) -> Result<PortalObservation, Error> {
        let value = self
            .runtime
            .load_tunet_status()
            .await
            .map_err(|_| Error::new(Service::Network, ErrorCode::ServiceUnavailable))?;
        portal_observation(value)
    }

    /// Explicitly connects one saved Portal profile. A supplied password is
    /// used for this attempt only and is never saved; otherwise Rust uses the
    /// profile's explicitly saved password. SystemWifiEap profiles are
    /// rejected here and must be handled by a capable operating-system
    /// adapter.
    pub async fn connect_portal_profile(
        &mut self,
        prepared: &PreparedNetworkInput,
        password_override: Option<String>,
    ) -> Result<PortalConnectionResult, Error> {
        let password_override = password_override.map(zeroize::Zeroizing::new);
        let profile = self
            .profiles
            .profiles
            .get(&prepared.summary().id())
            .ok_or_else(|| Error::new(Service::Network, ErrorCode::ContextMismatch))?;
        if !prepared.belongs_to(self.owner, profile) {
            return Err(Error::new(Service::Network, ErrorCode::ContextMismatch));
        }
        if profile.method != NetworkAccessMethod::Portal {
            return Err(Error::new(Service::Network, ErrorCode::Unsupported));
        }
        let password = match password_override {
            Some(password)
                if !password.is_empty()
                    && password.len() <= 4096
                    && !password.chars().any(char::is_control) =>
            {
                password
            }
            Some(_) => return Err(Error::new(Service::Network, ErrorCode::InvalidInput)),
            None => profile
                .password
                .clone()
                .ok_or_else(|| Error::new(Service::Network, ErrorCode::InteractionRequired))?,
        };
        self.runtime
            .login_tunet(profile.username.clone(), password.to_string())
            .await
            .map_err(|failure| portal_operation_error(&failure))?;
        Ok(PortalConnectionResult::verified(
            PortalConnectionState::Connected,
            Utc::now(),
        ))
    }

    /// Explicitly disconnects the Portal connection target proven by this
    /// process. Restarting the Client, changing the local IPv4 address, or
    /// merely observing an online address does not recreate that capability.
    pub async fn disconnect_portal(&mut self) -> Result<PortalConnectionResult, Error> {
        let result = self
            .runtime
            .disconnect_tunet()
            .await
            .map_err(|failure| portal_operation_error(&failure))?;
        if result.state != "offline" || result.online || result.signal != "negative" {
            return Err(Error::new(Service::Network, ErrorCode::OutcomeUnconfirmed));
        }
        Ok(PortalConnectionResult::verified(
            PortalConnectionState::Disconnected,
            Utc::now(),
        ))
    }
}

fn portal_operation_error(failure: &str) -> Error {
    let code = match failure {
        "校园网账号或密码错误，请检查后重试" => ErrorCode::AuthenticationRejected,
        "校园网返回账号与本次登录账号不一致" => ErrorCode::ContextMismatch,
        "当前进程没有可验证的校园网断开目标" | "本机网络地址已变化，请先重新读取当前网络状态" => {
            ErrorCode::ContextMismatch
        }
        "请输入校园网账号" | "请输入校园网密码" => ErrorCode::InvalidInput,
        _ => ErrorCode::OutcomeUnconfirmed,
    };
    Error::new(Service::Network, code)
}

/// Client-lifetime local network profiles and non-secret form preparation.
pub struct NetworkProfilesClient<'client> {
    owner: uuid::Uuid,
    store: &'client mut NetworkProfileStore,
}

impl NetworkProfilesClient<'_> {
    /// Lists local profiles in stable label/identifier order.
    pub fn list(&self) -> Vec<NetworkProfileSummary> {
        let mut profiles = self
            .store
            .profiles
            .values()
            .map(StoredNetworkProfile::summary)
            .collect::<Vec<_>>();
        profiles.sort_by(|left, right| {
            left.label()
                .cmp(right.label())
                .then_with(|| left.id().as_str().cmp(&right.id().as_str()))
        });
        profiles
    }

    /// Adds a local profile. A supplied password is stored only because the
    /// input explicitly requested it; whether it survives this Client depends
    /// on the independently selected profile-storage policy.
    pub fn save(&mut self, input: NetworkProfileInput) -> Result<NetworkProfileSummary, Error> {
        let (label, username, method, password) = input.into_parts();
        let profile = StoredNetworkProfile {
            id: NetworkProfileId::new(),
            label,
            username,
            method,
            password,
            revision: 1,
        };
        let summary = profile.summary();
        let mut profiles = self.store.profiles.clone();
        profiles.insert(profile.id, profile);
        self.store.commit(profiles)?;
        Ok(summary)
    }

    /// Updates one profile. An existing password is retained only when the
    /// username and access method are unchanged; otherwise a new password
    /// must be supplied explicitly.
    pub fn update(
        &mut self,
        id: NetworkProfileId,
        input: NetworkProfileInput,
    ) -> Result<NetworkProfileSummary, Error> {
        let Some(previous) = self.store.profiles.get(&id) else {
            return Err(Error::new(Service::Network, ErrorCode::ContextMismatch));
        };
        let revision = previous
            .revision
            .checked_add(1)
            .ok_or_else(|| Error::new(Service::Network, ErrorCode::Internal))?;
        let (label, username, method, submitted_password) = input.into_parts();
        let same_credential_scope = previous.username == username && previous.method == method;
        let password = match submitted_password {
            Some(password) => Some(password),
            None if same_credential_scope => previous.password.clone(),
            None => None,
        };
        let profile = StoredNetworkProfile {
            id,
            label,
            username,
            method,
            password,
            revision,
        };
        let summary = profile.summary();
        let mut profiles = self.store.profiles.clone();
        profiles.insert(id, profile);
        self.store.commit(profiles)?;
        Ok(summary)
    }

    /// Prepares non-secret account fields for an application form. The
    /// returned password status is advisory; the password itself never leaves
    /// Rust.
    pub fn prepare_fill(&self, id: NetworkProfileId) -> Result<PreparedNetworkInput, Error> {
        let profile = self
            .store
            .profiles
            .get(&id)
            .ok_or_else(|| Error::new(Service::Network, ErrorCode::ContextMismatch))?;
        Ok(PreparedNetworkInput::new(
            self.owner,
            profile.id,
            profile.revision,
            profile.summary(),
        ))
    }

    /// Returns the saved password only for a prepared value that still points
    /// to this Client's current profile revision. The caller must explicitly
    /// expose the returned secret to a form.
    pub fn password_for_fill(
        &self,
        prepared: &PreparedNetworkInput,
    ) -> Result<Option<NetworkProfilePassword>, Error> {
        let profile = self
            .store
            .profiles
            .get(&prepared.summary().id())
            .ok_or_else(|| Error::new(Service::Network, ErrorCode::ContextMismatch))?;
        if !prepared.belongs_to(self.owner, profile) {
            return Err(Error::new(Service::Network, ErrorCode::ContextMismatch));
        }
        Ok(profile
            .password
            .as_ref()
            .map(|password| NetworkProfilePassword::new(password.to_string())))
    }

    /// Checks whether a previously prepared form still refers to this
    /// Client's current profile revision.
    pub fn is_current(&self, prepared: &PreparedNetworkInput) -> bool {
        self.store
            .profiles
            .get(&prepared.summary().id())
            .is_some_and(|profile| prepared.belongs_to(self.owner, profile))
    }

    /// Deletes a local profile and zeroizes its in-memory password. Returns
    /// `false` if that profile is no longer present, and reports persistent
    /// storage failures instead of silently treating them as success.
    pub fn delete(&mut self, id: NetworkProfileId) -> Result<bool, Error> {
        if !self.store.profiles.contains_key(&id) {
            return Ok(false);
        }
        let mut profiles = self.store.profiles.clone();
        profiles.remove(&id);
        self.store.commit(profiles)?;
        Ok(true)
    }
}

fn portal_observation(value: TunetNetworkStatusDto) -> Result<PortalObservation, Error> {
    let registration = match (value.state.as_str(), value.online, value.signal.as_str()) {
        ("online", true, "positive") => PortalAddressRegistration::Registered,
        ("offline", false, "negative") => PortalAddressRegistration::NotRegistered,
        ("unknown", false, "unknown") => PortalAddressRegistration::Unknown,
        _ => return Err(Error::new(Service::Network, ErrorCode::InvalidResponse)),
    };
    Ok(PortalObservation::verified(registration, Utc::now()))
}

fn identity_runtime_error(msg: &str, default_code: ErrorCode) -> Error {
    let code = if msg.starts_with("trusted_device_limit_reached") {
        ErrorCode::TrustedDeviceLimitReached
    } else if msg.starts_with("trusted_device_registration_failed") {
        ErrorCode::TrustedDeviceRegistrationFailed
    } else {
        default_code
    };
    Error::new(Service::Auth(AuthDomain::Identity), code)
}

fn outcome_from_status(
    runtime: &CampusRuntime,
    status: CampusRuntimeStatusDto,
) -> Result<IdentityLoginOutcome, Error> {
    match status.state.as_str() {
        "authenticated" => Ok(IdentityLoginOutcome::Authenticated(
            runtime.auth_status().identity().clone(),
        )),
        "requires_second_factor" | "authenticating" => {
            let methods = status
                .second_factor_methods
                .iter()
                .map(|method| SecondFactorMethod::from_backend(method))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| {
                    Error::new(
                        Service::Auth(AuthDomain::Identity),
                        ErrorCode::InvalidResponse,
                    )
                })?;
            Ok(IdentityLoginOutcome::NeedsInteraction {
                methods,
                masked_phone: status.masked_phone,
            })
        }
        _ => Err(Error::new(
            Service::Auth(AuthDomain::Identity),
            ErrorCode::InvalidResponse,
        )),
    }
}

fn identity_access_error(runtime: &CampusRuntime) -> Option<Error> {
    let state = runtime.auth_status().identity().state();
    let code = match state {
        crate::auth::AccountAuthState::Authenticated => return None,
        crate::auth::AccountAuthState::SignedOut => ErrorCode::SessionRequired,
        crate::auth::AccountAuthState::Expired => ErrorCode::SessionExpired,
        crate::auth::AccountAuthState::RestoredUnverified => ErrorCode::SessionRequired,
        crate::auth::AccountAuthState::NeedsInteraction => ErrorCode::InteractionRequired,
        crate::auth::AccountAuthState::Authenticating => ErrorCode::InteractionInProgress,
    };
    Some(Error::new(Service::Auth(AuthDomain::Identity), code))
}

fn require_self_service_session(runtime: &CampusRuntime) -> Result<(), Error> {
    let status = runtime.auth_status().self_service().state();
    let code = match status {
        AccountAuthState::Authenticated => return Ok(()),
        AccountAuthState::SignedOut | AccountAuthState::RestoredUnverified => {
            ErrorCode::SessionRequired
        }
        AccountAuthState::Expired => ErrorCode::SessionExpired,
        AccountAuthState::NeedsInteraction => ErrorCode::InteractionRequired,
        AccountAuthState::Authenticating => ErrorCode::InteractionInProgress,
    };
    Err(Error::new(Service::Auth(AuthDomain::SelfService), code))
}

fn live_read<T>(value: T) -> ReadResult<T> {
    ReadResult::new(
        value,
        ReadMetadata::new(
            ReadSource::Live,
            CacheFreshness::NotApplicable,
            Utc::now(),
            ReadCoverage::Complete,
            None,
        ),
    )
}

fn usereg_error(
    runtime: &CampusRuntime,
    service: Service,
    fallback: ErrorCode,
    authentication_flow: bool,
) -> Error {
    let code = runtime
        .last_usereg_failure_code()
        .map(|diagnostic| usereg_error_code(diagnostic, authentication_flow))
        .unwrap_or(fallback);
    Error::new(service, code)
}

fn usereg_error_code(diagnostic: &str, authentication_flow: bool) -> ErrorCode {
    match diagnostic {
        "usereg_rate_limited" => ErrorCode::RateLimited,
        "usereg_transport" => ErrorCode::NetworkUnavailable,
        "usereg_http_unavailable" => ErrorCode::ServiceUnavailable,
        "usereg_account_mismatch" => ErrorCode::ContextMismatch,
        "usereg_action_unconfirmed" => ErrorCode::OutcomeUnconfirmed,
        "usereg_session_expired" => ErrorCode::SessionExpired,
        "usereg_http_auth_rejected" if !authentication_flow => ErrorCode::SessionExpired,
        "usereg_http_auth_rejected" if authentication_flow => ErrorCode::AuthenticationRejected,
        "usereg_session_unproven" => ErrorCode::SessionRequired,
        value
            if value.starts_with("usereg_")
                && (value.contains("invalid")
                    || value.contains("missing")
                    || value.contains("unproven")
                    || value.contains("changed")) =>
        {
            ErrorCode::InvalidResponse
        }
        _ => ErrorCode::ServiceUnavailable,
    }
}

fn set_private_directory_permissions(path: &std::path::Path) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|_| Error::new(Service::Local, ErrorCode::StorageUnavailable))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

impl Default for ClientBuilder {
    fn default() -> Self {
        Self {
            cache_policy: ClientCachePolicy::Ephemeral,
            network_profile_storage: NetworkProfileStoragePolicy::MemoryOnly,
            identity_session_storage: IdentitySessionStoragePolicy::MemoryOnly,
            credential_storage: CredentialStoragePolicy::MemoryOnly,
            device_identity_seed: None,
        }
    }
}

/// INFO Portal workbench, campus events, portal apps, department guide,
/// news enhancements, and graduate `zhjw` read-only client.
pub struct InfoPortalClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl InfoPortalClient<'_> {
    pub async fn workbench_summary(
        &mut self,
    ) -> Result<crate::info_workbench::InfoWorkbenchSummary, Error> {
        self.runtime
            .load_info_workbench_summary()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_messages(
        &mut self,
        read_only_flag: bool,
        page: u32,
    ) -> Result<crate::info_workbench::InfoPortalMessagePage, Error> {
        self.runtime
            .load_info_portal_messages(read_only_flag, page)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_message_detail(
        &mut self,
        msg_id: &str,
    ) -> Result<crate::info_workbench::InfoPortalMessageDetail, Error> {
        self.runtime
            .load_info_portal_message_detail(msg_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn mark_portal_message_read(&mut self, msg_id: &str) -> Result<(), Error> {
        self.runtime
            .mark_info_portal_message_read(msg_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn workbench_apps(
        &mut self,
    ) -> Result<
        (
            Vec<crate::info_workbench::InfoWorkbenchApp>,
            Vec<crate::info_workbench::InfoWorkbenchApp>,
        ),
        Error,
    > {
        self.runtime
            .load_info_workbench_apps()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn login_logs(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoLoginLogEntry>, Error> {
        self.runtime
            .load_info_login_logs()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn events(
        &mut self,
        category: Option<&str>,
        department: Option<&str>,
        page: u32,
    ) -> Result<crate::info_events::InfoEventPage, Error> {
        self.runtime
            .load_info_events(category, department, page)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn event_filters(
        &mut self,
    ) -> Result<
        (
            Vec<crate::info_events::InfoEventCategoryOption>,
            Vec<crate::info_events::InfoEventDepartmentOption>,
        ),
        Error,
    > {
        self.runtime
            .load_info_event_filters()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn event_detail(
        &mut self,
        event_id: &str,
    ) -> Result<crate::info_events::InfoEventDetail, Error> {
        self.runtime
            .load_info_event_detail(event_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn favorite_events(
        &mut self,
        past: bool,
        page: u32,
    ) -> Result<crate::info_events::InfoEventPage, Error> {
        self.runtime
            .load_info_favorite_events(past, page)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn set_event_favorite(&mut self, event_id: &str, favorited: bool) -> Result<(), Error> {
        self.runtime
            .set_info_event_favorite(event_id, favorited)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub fn export_event_ics(&self, event: &crate::info_events::InfoEventItem) -> String {
        self.runtime.export_info_event_ics(event)
    }

    pub async fn portal_app_filters(
        &mut self,
    ) -> Result<crate::info_portal_apps::PortalAppFilters, Error> {
        self.runtime
            .load_info_portal_app_filters()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_apps_all(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryGroup>, Error> {
        self.runtime
            .load_info_portal_apps_all()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn set_portal_app_favorite(
        &mut self,
        yyfw_id: &str,
        favorited: bool,
    ) -> Result<(), Error> {
        self.runtime
            .set_info_portal_app_favorite(yyfw_id, favorited)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_suggestions(
        &mut self,
        query: Option<&str>,
    ) -> Result<crate::info_portal_apps::PortalSearchSuggestions, Error> {
        self.runtime
            .load_info_search_suggestions(query)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_guide_units(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::DepartmentGuideUnit>, Error> {
        self.runtime
            .load_department_guide_units()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_phonebook(
        &mut self,
        unit_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::DepartmentPhoneEntry>, Error> {
        self.runtime
            .load_department_phonebook(unit_code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn campus_headlines(
        &mut self,
    ) -> Result<Vec<crate::info_extras_read::CampusHeadlineItem>, Error> {
        self.runtime
            .load_campus_headlines()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn student_news_channels(
        &mut self,
    ) -> Result<Vec<crate::info_extras_read::InfoStudentNewsChannel>, Error> {
        self.runtime
            .load_student_news_channels()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn set_news_like(&mut self, xxid: &str, liked: bool) -> Result<(), Error> {
        self.runtime
            .set_info_news_like(xxid, liked)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn graduate_progress_overview(
        &mut self,
    ) -> Result<crate::info_extras_read::GraduateProgressOverview, Error> {
        self.runtime
            .load_graduate_progress_overview()
            .await
            .map_err(|_| program_failure(self.runtime))
    }

    pub async fn self_print_applications(
        &mut self,
        kind: &str,
    ) -> Result<Vec<crate::info_extras_read::SelfPrintApplication>, Error> {
        self.runtime
            .load_self_print_applications(kind)
            .await
            .map_err(|_| program_failure(self.runtime))
    }

    pub async fn workbench_todos_more(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchTodoGroup>, Error> {
        self.runtime
            .load_info_workbench_todos_more()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn workbench_todos_done(
        &mut self,
        page: u32,
    ) -> Result<crate::info_workbench::InfoWorkbenchDonePage, Error> {
        self.runtime
            .load_info_workbench_todos_done(page)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn workbench_favorite_departments(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoFavoriteDepartment>, Error> {
        self.runtime
            .load_info_workbench_favorite_departments()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn clear_workbench_todo_cache(&mut self) -> Result<(), Error> {
        self.runtime
            .clear_info_workbench_todo_cache()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn update_workbench_favorite_sort(&mut self, scids: &[&str]) -> Result<(), Error> {
        self.runtime
            .update_info_workbench_favorite_sort(scids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn events_month_calendar(
        &mut self,
        year: u32,
        month: u32,
    ) -> Result<Vec<crate::info_events::InfoEventMonthDay>, Error> {
        self.runtime
            .load_info_events_month_calendar(year, month)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn events_day(
        &mut self,
        date: &str,
    ) -> Result<Vec<crate::info_events::InfoEventItem>, Error> {
        self.runtime
            .load_info_events_day(date)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn subscribed_events(
        &mut self,
        past: bool,
        page: u32,
    ) -> Result<crate::info_events::InfoEventPage, Error> {
        self.runtime
            .load_info_subscribed_events(past, page)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn event_subscription_rules(
        &mut self,
    ) -> Result<Vec<crate::info_events::InfoEventSubscriptionRule>, Error> {
        self.runtime
            .load_info_event_subscription_rules()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn add_event_subscription(
        &mut self,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<crate::info_events::InfoEventWriteResult, Error> {
        self.runtime
            .add_info_event_subscription(category_code, department_code, keyword)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn delete_event_subscription(&mut self, rule_id: &str) -> Result<(), Error> {
        self.runtime
            .delete_info_event_subscription(rule_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn set_event_like(&mut self, event_id: &str, liked: bool) -> Result<(), Error> {
        self.runtime
            .set_info_event_like(event_id, liked)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_apps(
        &mut self,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.runtime
            .load_info_portal_apps(category_code, department_code, keyword, page, page_size)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_suggested_apps(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.runtime
            .load_info_portal_suggested_apps()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_self_favorite_app_ids(&mut self) -> Result<Vec<String>, Error> {
        self.runtime
            .load_info_portal_self_favorite_app_ids()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn set_portal_app_like(
        &mut self,
        yyfw_id: &str,
        liked: bool,
    ) -> Result<(), Error> {
        self.runtime
            .set_info_portal_app_like(yyfw_id, liked)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn unified_search_counts(
        &mut self,
        keyword: &str,
    ) -> Result<crate::info_portal_apps::PortalUnifiedSearchCounts, Error> {
        self.runtime
            .load_info_unified_search_counts(keyword)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn unified_search(
        &mut self,
        keyword: &str,
        page: u32,
        page_size: u32,
    ) -> Result<crate::info_portal_apps::PortalUnifiedSearchPage, Error> {
        self.runtime
            .search_info_unified(keyword, page, page_size)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_service_items(
        &mut self,
        unit_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::DepartmentServiceItem>, Error> {
        self.runtime
            .load_department_service_items(unit_code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_department_service_items(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<crate::info_portal_apps::DepartmentServiceItem>, Error> {
        self.runtime
            .search_department_service_items(keyword)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn home_news(
        &mut self,
        channel_id: &str,
    ) -> Result<Vec<crate::info_extras_read::InfoHomeNewsItem>, Error> {
        self.runtime
            .load_info_home_news(channel_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_is_like(&mut self, xxid: &str) -> Result<bool, Error> {
        self.runtime
            .check_info_news_is_like(xxid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn download_news_attachment(
        &mut self,
        file_id: &str,
    ) -> Result<crate::info_extras_read::InfoDownloadedFile, Error> {
        self.runtime
            .download_info_news_attachment(file_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn download_self_print_transcript_pdf(
        &mut self,
        sqid: &str,
    ) -> Result<Vec<u8>, Error> {
        self.runtime
            .download_self_print_transcript_pdf(sqid)
            .await
            .map_err(|_| program_failure(self.runtime))
    }

    pub async fn graduate_english_transcript(
        &mut self,
    ) -> Result<crate::registrar_academic::RegistrarGradeReport, Error> {
        self.runtime
            .load_graduate_english_transcript()
            .await
            .map_err(|_| program_failure(self.runtime))
    }

    pub async fn user_profile(&mut self) -> Result<crate::info_session::InfoUserProfile, Error> {
        self.runtime
            .load_info_user_profile()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn resolve_app_redirect_url(
        &mut self,
        yyfw_id_or_roaming_url: &str,
    ) -> Result<String, Error> {
        self.runtime
            .resolve_info_app_redirect_url(yyfw_id_or_roaming_url)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_hall_count(
        &mut self,
    ) -> Result<crate::info_service_hall::InfoServiceHallCount, Error> {
        self.runtime
            .load_info_service_hall_count()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_hall_list(
        &mut self,
        query: &crate::info_service_hall::InfoServiceHallQuery,
    ) -> Result<crate::info_service_hall::InfoServiceHallPage, Error> {
        self.runtime
            .load_info_service_hall_list(query)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_hall_init_codes(
        &mut self,
    ) -> Result<crate::info_service_hall::InfoServiceHallInitCodes, Error> {
        self.runtime
            .load_info_service_hall_init_codes()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_hall_common_list(
        &mut self,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceHallItem>, Error> {
        self.runtime
            .load_info_service_hall_common_list()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_hall_favorites_list(
        &mut self,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceHallItem>, Error> {
        self.runtime
            .load_info_service_hall_favorites_list()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_search_history(
        &mut self,
    ) -> Result<crate::info_service_hall::InfoPortalSearchHistory, Error> {
        self.runtime
            .load_info_portal_search_history()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_filter_tree(
        &mut self,
    ) -> Result<crate::info_service_hall::InfoPortalFilterTree, Error> {
        self.runtime
            .load_info_portal_filter_tree()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 1 Extended INFO News ---

    pub async fn ai_translate_news(
        &mut self,
        xxid: &str,
    ) -> Result<crate::info_news::NewsTranslation, Error> {
        self.runtime
            .load_info_news_ai_translate(xxid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_departments(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsDepartmentOption>, Error> {
        self.runtime
            .load_info_news_departments(lmid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_subcategories(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsSubcategoryOption>, Error> {
        self.runtime
            .load_info_news_subcategories(lmid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_banner(
        &mut self,
        lmid: Option<&str>,
    ) -> Result<Vec<crate::info_news::NewsBannerItem>, Error> {
        self.runtime
            .load_info_news_banner(lmid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_media(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<crate::info_news::NewsMediaItem>, Error> {
        self.runtime
            .load_info_news_media(xxids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 1 Extended INFO Events ---

    pub async fn event_week_calendar(
        &mut self,
        date_str: &str,
    ) -> Result<Vec<crate::info_events::InfoEventWeekDay>, Error> {
        self.runtime
            .load_info_event_week_calendar(date_str)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn event_attachment_url(
        &mut self,
        wjid: &str,
        event_id: Option<&str>,
    ) -> Result<crate::info_events::InfoEventAttachmentUrl, Error> {
        self.runtime
            .load_info_event_attachment_url(wjid, event_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn event_media(
        &mut self,
        hdrc_ids: &[&str],
    ) -> Result<Vec<crate::info_events::InfoEventMediaItem>, Error> {
        self.runtime
            .load_info_event_media(hdrc_ids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn favorite_events_by_day(
        &mut self,
        day: &str,
    ) -> Result<Vec<crate::info_events::InfoEventItem>, Error> {
        self.runtime
            .load_info_favorite_events_by_day(day)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn favorite_events_by_month(
        &mut self,
        month: &str,
    ) -> Result<Vec<crate::info_events::InfoEventItem>, Error> {
        self.runtime
            .load_info_favorite_events_by_month(month)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 1 Extended Portal Apps ---

    pub async fn recommended_apps(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.runtime
            .load_info_recommended_apps()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn hot_apps(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.runtime
            .load_info_hot_apps()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn dept_hot_apps(
        &mut self,
        dwnm: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.runtime
            .load_info_dept_hot_apps(dwnm)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn record_search_history(
        &mut self,
        keyword: &str,
    ) -> Result<crate::info_portal_apps::PortalWriteResult, Error> {
        self.runtime
            .record_info_search_history(keyword)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 1 Extended Service Hall ---

    pub async fn service_search_tips(
        &mut self,
        query: &str,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceSearchTip>, Error> {
        self.runtime
            .load_info_service_search_tips(query)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_departments(
        &mut self,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceDepartment>, Error> {
        self.runtime
            .load_info_service_departments()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_hall_notices(
        &mut self,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceHallNotice>, Error> {
        self.runtime
            .load_info_service_hall_notices()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 1 Extended Workbench ---

    pub async fn set_profile_preference(&mut self, key: &str, value: &str) -> Result<(), Error> {
        self.runtime
            .set_info_profile_preference(key, value)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn set_portal_language(&mut self, lang: &str) -> Result<(), Error> {
        self.runtime
            .set_info_portal_language(lang)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn common_services_list(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchApp>, Error> {
        self.runtime
            .load_info_common_services_list()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 1 Department Sub-Sites ---

    pub async fn department_info(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentInfo, Error> {
        self.runtime
            .load_info_department_info(code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_rotations(
        &mut self,
        code: &str,
    ) -> Result<Vec<crate::info_department::DepartmentRotationItem>, Error> {
        self.runtime
            .load_info_department_rotations(code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_columns(
        &mut self,
        dwh: &str,
    ) -> Result<Vec<crate::info_department::DepartmentColumn>, Error> {
        self.runtime
            .load_info_department_columns(dwh)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn is_department_favorite(&mut self, code: &str) -> Result<bool, Error> {
        self.runtime
            .load_info_department_is_favorite(code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn add_department_favorite(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentWriteResult, Error> {
        self.runtime
            .add_info_department_favorite(code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn remove_department_favorite(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentWriteResult, Error> {
        self.runtime
            .remove_info_department_favorite(code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 1 Extended ZHJW Info Extras ---

    pub async fn all_completed_grades(
        &mut self,
    ) -> Result<crate::info_extras_read::CompletedGradesReport, Error> {
        self.runtime
            .load_all_completed_grades()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn student_status_info(
        &mut self,
    ) -> Result<crate::info_extras_read::StudentStatusInfo, Error> {
        self.runtime
            .load_student_status_info()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn student_photo_bytes(
        &mut self,
    ) -> Result<crate::info_extras_read::StudentPhotoBytes, Error> {
        self.runtime
            .load_student_photo_bytes()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn open_office_hours(
        &mut self,
    ) -> Result<crate::info_extras_read::OpenOfficeHoursPage, Error> {
        self.runtime
            .load_open_office_hours()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn cet_ticket_info(
        &mut self,
    ) -> Result<crate::info_extras_read::CetTicketInfo, Error> {
        self.runtime
            .load_cet_ticket_info()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn major_training_plan(
        &mut self,
    ) -> Result<crate::info_extras_read::MajorTrainingPlan, Error> {
        self.runtime
            .load_major_training_plan()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn thesis_review_status(
        &mut self,
    ) -> Result<crate::info_extras_read::ThesisReviewStatus, Error> {
        self.runtime
            .load_thesis_review_status()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn thesis_defense_info(
        &mut self,
    ) -> Result<crate::info_extras_read::ThesisDefenseInfo, Error> {
        self.runtime
            .load_thesis_defense_info()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn graduation_pre_apply_status(
        &mut self,
    ) -> Result<crate::info_extras_read::GraduationPreApplyStatus, Error> {
        self.runtime
            .load_graduation_pre_apply_status()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn graduation_clearance_status(
        &mut self,
    ) -> Result<crate::info_extras_read::GraduationClearanceStatus, Error> {
        self.runtime
            .load_graduation_clearance_status()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn degree_application_checklist(
        &mut self,
    ) -> Result<crate::info_extras_read::DegreeApplicationChecklist, Error> {
        self.runtime
            .load_degree_application_checklist()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 2 INFO Portal P1 additions ---

    pub async fn service_hall_detail(
        &mut self,
        sxid: &str,
    ) -> Result<crate::info_service_hall::InfoServiceHallDetail, Error> {
        self.runtime
            .load_info_service_hall_detail(sxid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_service_hall(
        &mut self,
        keyword: &str,
        page: u32,
        rows: u32,
    ) -> Result<crate::info_service_hall::InfoServiceHallPage, Error> {
        self.runtime
            .search_info_service_hall(keyword, page, rows)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn set_service_hall_favorite(
        &mut self,
        sxid: &str,
        favorite: bool,
    ) -> Result<(), Error> {
        self.runtime
            .set_info_service_hall_favorite(sxid, favorite)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn download_service_hall_file(&mut self, wjid: &str) -> Result<Vec<u8>, Error> {
        self.runtime
            .download_info_service_hall_file(wjid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_department_name(&mut self, dwh: &str) -> Result<String, Error> {
        self.runtime
            .load_info_service_department_name(dwh)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn service_departments_filtered(
        &mut self,
        query: &crate::info_service_hall::InfoServiceHallQuery,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceDepartment>, Error> {
        self.runtime
            .load_info_service_departments_filtered(query)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn edit_subscribe_condition(
        &mut self,
        rule_id: &str,
        module_id: &str,
        dygz: &str,
    ) -> Result<(), Error> {
        self.runtime
            .edit_info_subscribe_condition(rule_id, module_id, dygz)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn ic_card_picture_bytes(&mut self) -> Result<Vec<u8>, Error> {
        self.runtime
            .load_info_ic_card_picture_bytes()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn favorite_apps_grouped(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchApp>, Error> {
        self.runtime
            .load_info_favorite_apps_grouped()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn check_event_is_like(&mut self, event_id: &str) -> Result<bool, Error> {
        self.runtime
            .check_info_event_is_like(event_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn event_ai_translate(&mut self, event_id: &str) -> Result<String, Error> {
        self.runtime
            .load_info_event_ai_translate(event_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn event_summaries(
        &mut self,
        event_ids: &[String],
    ) -> Result<std::collections::BTreeMap<String, String>, Error> {
        self.runtime
            .load_info_event_summaries(event_ids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_subcategory_children(
        &mut self,
        parent_id: &str,
    ) -> Result<Vec<crate::info_news::NewsSubcategoryOption>, Error> {
        self.runtime
            .load_info_news_subcategory_children(parent_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_focus_status(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<(String, bool)>, Error> {
        self.runtime
            .load_info_news_focus_status(xxids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_top_status(&mut self, xxids: &[&str]) -> Result<Vec<(String, bool)>, Error> {
        self.runtime
            .load_info_news_top_status(xxids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn news_summaries(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<(String, String)>, Error> {
        self.runtime
            .load_info_news_summaries(xxids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_app_subcategories(
        &mut self,
        category_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryOption>, Error> {
        self.runtime
            .load_info_portal_app_subcategories(category_code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_app_departments_by_category(
        &mut self,
        category_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppDepartmentOption>, Error> {
        self.runtime
            .load_info_portal_app_departments_by_category(category_code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_app_menu_list(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryGroup>, Error> {
        self.runtime
            .load_info_portal_app_menu_list()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_personal_apps(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.runtime
            .search_info_personal_apps(keyword)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_personal_favorite_departments(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppDepartmentOption>, Error> {
        self.runtime
            .search_info_personal_favorite_departments(keyword)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_directory(
        &mut self,
    ) -> Result<Vec<crate::info_department::DepartmentDirectoryEntry>, Error> {
        self.runtime
            .load_info_department_directory()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    // --- Wave 2 Full INFO Portal Additions ---

    pub async fn unified_search_counts_filtered(
        &mut self,
        keyword: &str,
        fbdw: Option<&str>,
        search_type: Option<&str>,
        match_exact: Option<bool>,
        dwnm: Option<&str>,
        date_type: Option<&str>,
    ) -> Result<crate::info_portal_apps::PortalUnifiedSearchCounts, Error> {
        self.runtime
            .load_info_unified_search_counts_filtered(
                keyword,
                fbdw,
                search_type,
                match_exact,
                dwnm,
                date_type,
            )
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn xjg_departments(
        &mut self,
    ) -> Result<Vec<crate::xjgfwxx_read::XjgDepartmentSummary>, Error> {
        self.runtime
            .load_xjg_departments()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn xjg_department_detail(
        &mut self,
        dwbh: &str,
    ) -> Result<crate::xjgfwxx_read::XjgDepartmentDetail, Error> {
        self.runtime
            .load_xjg_department_detail(dwbh)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn xjg_department_directory(
        &mut self,
        dwbh: &str,
    ) -> Result<crate::xjgfwxx_read::XjgDepartmentDirectory, Error> {
        self.runtime
            .load_xjg_department_directory(dwbh)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_xjg_services(
        &mut self,
        condition: &str,
    ) -> Result<crate::xjgfwxx_read::XjgServiceSearchResult, Error> {
        self.runtime
            .search_xjg_services(condition)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn graduate_personal_plan(
        &mut self,
    ) -> Result<crate::program_read::GraduatePersonalPlan, Error> {
        self.runtime
            .load_graduate_personal_plan()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn official_info_school_calendar(
        &mut self,
    ) -> Result<crate::school_calendar::OfficialSchoolCalendarInfo, Error> {
        self.runtime
            .load_official_info_school_calendar()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_app_size(
        &mut self,
        query: &crate::info_portal_apps::PortalAppListQuery,
    ) -> Result<usize, Error> {
        self.runtime
            .load_info_portal_app_size(query)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn portal_app_detail_info(
        &mut self,
        yyfw_id: &str,
    ) -> Result<crate::info_portal_apps::PortalAppDetailInfo, Error> {
        self.runtime
            .load_info_portal_app_detail_info(yyfw_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn check_portal_login(&mut self) -> Result<bool, Error> {
        self.runtime
            .check_info_portal_login()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn common_apps_by_category(
        &mut self,
        ywlbm: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryGroup>, Error> {
        self.runtime
            .load_info_common_apps_by_category(ywlbm)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn record_service_hall_detail_log(
        &mut self,
        sxid: &str,
        url: Option<&str>,
        reqtype: Option<&str>,
    ) -> Result<(), Error> {
        self.runtime
            .record_info_service_hall_detail_log(sxid, url, reqtype)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn resolve_service_hall_online_launch(
        &mut self,
        yyfw_id: &str,
    ) -> Result<crate::info_service_hall::InfoServiceHallOnlineLaunch, Error> {
        self.runtime
            .resolve_info_service_hall_online_launch(yyfw_id)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn events_month_flat(
        &mut self,
        month: &str,
        filter: &crate::info_events::InfoEventFilter,
    ) -> Result<Vec<crate::info_events::InfoEventItem>, Error> {
        self.runtime
            .load_info_events_month_flat(month, filter)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn subscribe_event_types(
        &mut self,
        department_code: Option<&str>,
    ) -> Result<Vec<crate::info_events::InfoEventCategoryOption>, Error> {
        self.runtime
            .load_info_subscribe_event_types(department_code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn subscribe_event_units(
        &mut self,
        category_code: Option<&str>,
    ) -> Result<Vec<crate::info_events::InfoEventDepartmentOption>, Error> {
        self.runtime
            .load_info_subscribe_event_units(category_code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn event_hot_tags(
        &mut self,
        category_code: Option<&str>,
    ) -> Result<Vec<String>, Error> {
        self.runtime
            .load_info_event_hot_tags(category_code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn edit_event_subscription(
        &mut self,
        dyid: &str,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<crate::info_events::InfoEventWriteResult, Error> {
        self.runtime
            .edit_info_event_subscription(dyid, category_code, department_code, keyword)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn student_main_columns(
        &mut self,
        lmids: &[&str],
    ) -> Result<Vec<crate::info_news::NewsColumnItem>, Error> {
        self.runtime
            .load_info_student_main_columns(lmids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn student_right_sections(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsStudentRightItem>, Error> {
        self.runtime
            .load_info_student_right_sections(lmid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn subscribe_departments_by_column(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsDepartmentOption>, Error> {
        self.runtime
            .load_info_subscribe_departments_by_column(lmid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn subscribe_columns_by_department(
        &mut self,
        dwh: &str,
    ) -> Result<Vec<crate::info_news::NewsColumnItem>, Error> {
        self.runtime
            .load_info_subscribe_columns_by_department(dwh)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn submit_ai_translate_feedback(
        &mut self,
        ywid: &str,
        results: &str,
        suggestion: Option<&str>,
    ) -> Result<crate::info_news::NewsWriteOutcome, Error> {
        self.runtime
            .submit_info_ai_translate_feedback(ywid, results, suggestion)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn workbench_favorite_news_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchNewsPreviewItem>, Error> {
        self.runtime
            .load_info_workbench_favorite_news_preview()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn workbench_subscribed_news_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchNewsPreviewItem>, Error> {
        self.runtime
            .load_info_workbench_subscribed_news_preview()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn workbench_favorite_event_count(
        &mut self,
        window: crate::info_workbench::InfoFavoriteEventWindow,
    ) -> Result<usize, Error> {
        self.runtime
            .load_info_workbench_favorite_event_count(window)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn workbench_subscribed_events_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchEventPreviewItem>, Error> {
        self.runtime
            .load_info_workbench_subscribed_events_preview()
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_all_sum_size(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<crate::info_workbench::InfoSearchAllSumSize, Error> {
        self.runtime
            .load_info_search_all_sum_size(query)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_facets_personal_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.runtime
            .load_info_search_facets_personal_types(query)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn search_facets_personal_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.runtime
            .load_info_search_facets_personal_departments(query)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn set_homepage_preference(
        &mut self,
        homepage: &crate::info_workbench::InfoHomepagePreference,
    ) -> Result<(), Error> {
        self.runtime
            .set_info_homepage_preference(homepage)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn resolve_department_route(
        &mut self,
        route_id_or_url: &str,
    ) -> Result<crate::info_department::DepartmentRouteResolution, Error> {
        self.runtime
            .resolve_info_department_route(route_id_or_url)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_template(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentTemplate, Error> {
        self.runtime
            .load_info_department_template(code)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_sidebar_links(
        &mut self,
        xxids: &[String],
    ) -> Result<Vec<crate::info_department::DepartmentSidebarLink>, Error> {
        self.runtime
            .load_info_department_sidebar_links(xxids)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_column_articles(
        &mut self,
        code: &str,
        lmid: &str,
        lmmc: &str,
        dwh: &str,
    ) -> Result<Vec<crate::info_department::DepartmentColumnArticle>, Error> {
        self.runtime
            .load_info_department_column_articles(code, lmid, lmmc, dwh)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_news_page(
        &mut self,
        code: &str,
        lmid: Option<&str>,
        current_page: u32,
        length: u32,
        xxflid: Option<&str>,
    ) -> Result<crate::info_department::DepartmentNewsPage, Error> {
        self.runtime
            .load_info_department_news_page(code, lmid, current_page, length, xxflid)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }

    pub async fn department_apps_page(
        &mut self,
        code: &str,
        current_page: u32,
    ) -> Result<crate::info_department::DepartmentAppsPage, Error> {
        self.runtime
            .load_info_department_apps_page(code, current_page)
            .await
            .map_err(|_| news_failure(self.runtime, ErrorCode::ServiceUnavailable))
    }
}

/// Public campus read-only client facade.
///
/// Covers:
/// - 93001 campus phonebook (`phonebook_*`)
/// - Tsinghua Hospital medicine search (`hospital_*`)
/// - Tsinghua Library electronic resources navigation (`ecollection_*`)
pub struct PublicCampusClient<'client> {
    runtime: &'client CampusRuntime,
}

fn map_phonebook_error(error: crate::phonebook_read::PhonebookAdapterError) -> Error {
    let code = match error {
        crate::phonebook_read::PhonebookAdapterError::InvalidInput(_) => ErrorCode::InvalidInput,
        crate::phonebook_read::PhonebookAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
        crate::phonebook_read::PhonebookAdapterError::Json(_)
        | crate::phonebook_read::PhonebookAdapterError::ApiError { .. }
        | crate::phonebook_read::PhonebookAdapterError::Parse(_) => ErrorCode::InvalidResponse,
    };
    Error::new(Service::ServiceHall, code)
}

fn map_hospital_medicine_error(
    error: crate::hospital_medicine_read::HospitalMedicineAdapterError,
) -> Error {
    let code = match error {
        crate::hospital_medicine_read::HospitalMedicineAdapterError::InvalidInput(_) => {
            ErrorCode::InvalidInput
        }
        crate::hospital_medicine_read::HospitalMedicineAdapterError::Transport(_) => {
            ErrorCode::NetworkUnavailable
        }
        crate::hospital_medicine_read::HospitalMedicineAdapterError::Json(_)
        | crate::hospital_medicine_read::HospitalMedicineAdapterError::ApiError { .. }
        | crate::hospital_medicine_read::HospitalMedicineAdapterError::Parse(_) => {
            ErrorCode::InvalidResponse
        }
    };
    Error::new(Service::ServiceHall, code)
}

fn map_ecollection_error(error: crate::ecollection_read::EcollectionAdapterError) -> Error {
    let code = match error {
        crate::ecollection_read::EcollectionAdapterError::InvalidInput(_) => {
            ErrorCode::InvalidInput
        }
        crate::ecollection_read::EcollectionAdapterError::Transport(_) => {
            ErrorCode::NetworkUnavailable
        }
        crate::ecollection_read::EcollectionAdapterError::Json(_)
        | crate::ecollection_read::EcollectionAdapterError::ApiError { .. }
        | crate::ecollection_read::EcollectionAdapterError::Parse(_) => ErrorCode::InvalidResponse,
    };
    Error::new(Service::Library, code)
}

impl PublicCampusClient<'_> {
    // -- 93001 Phonebook --

    pub async fn phonebook_top_units(
        &self,
    ) -> Result<Vec<crate::phonebook_read::PhonebookTopUnit>, Error> {
        self.runtime
            .phonebook_top_units()
            .await
            .map_err(map_phonebook_error)
    }

    pub async fn phonebook_sub_units(
        &self,
        one_company_name: &str,
    ) -> Result<Vec<crate::phonebook_read::PhonebookSubUnit>, Error> {
        self.runtime
            .phonebook_sub_units(one_company_name)
            .await
            .map_err(map_phonebook_error)
    }

    pub async fn phonebook_search(
        &self,
        query: &str,
        campus_card: Option<&str>,
    ) -> Result<Vec<crate::phonebook_read::PhonebookEntry>, Error> {
        self.runtime
            .phonebook_search(query, campus_card)
            .await
            .map_err(map_phonebook_error)
    }

    pub async fn phonebook_entries_by_unit(
        &self,
        one_company_name: &str,
        two_company_name: Option<&str>,
        campus_card: Option<&str>,
    ) -> Result<Vec<crate::phonebook_read::PhonebookEntry>, Error> {
        self.runtime
            .phonebook_entries_by_unit(one_company_name, two_company_name, campus_card)
            .await
            .map_err(map_phonebook_error)
    }

    // -- Tsinghua Hospital Medicine Query --

    pub async fn hospital_search_medicines(
        &self,
        query: &str,
        category: crate::hospital_medicine_read::HospitalMedicineCategory,
        page: u32,
    ) -> Result<Vec<crate::hospital_medicine_read::HospitalMedicineItem>, Error> {
        self.runtime
            .hospital_search_medicines(query, category, page)
            .await
            .map_err(map_hospital_medicine_error)
    }

    // -- Library Electronic Resources Navigation --

    pub async fn ecollection_list_journals(
        &self,
        query: &crate::ecollection_read::EcollectionJournalQuery,
    ) -> Result<crate::ecollection_read::EcollectionJournalPage, Error> {
        self.runtime
            .ecollection_list_journals(query)
            .await
            .map_err(map_ecollection_error)
    }

    pub async fn ecollection_journal_subjects(
        &self,
    ) -> Result<Vec<crate::ecollection_read::EcollectionSubject>, Error> {
        self.runtime
            .ecollection_journal_subjects()
            .await
            .map_err(map_ecollection_error)
    }

    pub async fn ecollection_journal_topbar(
        &self,
    ) -> Result<Vec<crate::ecollection_read::EcollectionTopbarItem>, Error> {
        self.runtime
            .ecollection_journal_topbar()
            .await
            .map_err(map_ecollection_error)
    }

    pub async fn ecollection_select_databases(
        &self,
        query: &crate::ecollection_read::EcollectionDatabaseQuery,
    ) -> Result<crate::ecollection_read::EcollectionDatabasePage, Error> {
        self.runtime
            .ecollection_select_databases(query)
            .await
            .map_err(map_ecollection_error)
    }

    pub async fn ecollection_database_detail(
        &self,
        mmsid: &str,
    ) -> Result<crate::ecollection_read::EcollectionDatabaseDetail, Error> {
        self.runtime
            .ecollection_database_detail(mmsid)
            .await
            .map_err(map_ecollection_error)
    }

    pub async fn ecollection_database_types(
        &self,
    ) -> Result<Vec<crate::ecollection_read::EcollectionDatabaseType>, Error> {
        self.runtime
            .ecollection_database_types()
            .await
            .map_err(map_ecollection_error)
    }

    pub async fn ecollection_database_subjects(
        &self,
    ) -> Result<Vec<crate::ecollection_read::EcollectionSubject>, Error> {
        self.runtime
            .ecollection_database_subjects()
            .await
            .map_err(map_ecollection_error)
    }

    pub async fn ecollection_database_tools(
        &self,
    ) -> Result<Vec<crate::ecollection_read::EcollectionToolItem>, Error> {
        self.runtime
            .ecollection_database_tools()
            .await
            .map_err(map_ecollection_error)
    }

    pub async fn ecollection_database_count(
        &self,
        mmsid: &str,
    ) -> Result<crate::ecollection_read::EcollectionDatabaseCount, Error> {
        self.runtime
            .ecollection_database_count(mmsid)
            .await
            .map_err(map_ecollection_error)
    }


}

#[cfg(test)]
mod metadata_tests {
    use super::*;

    #[test]
    fn cached_read_metadata_accepts_stale_cache_only_without_refresh_error() {
        let observed = (Utc::now() - chrono::Duration::hours(2)).to_rfc3339();
        let meta = cached_read_metadata(
            Service::Electricity,
            &observed,
            "cache",
            "stale",
            false,
            ReadSource::PersistentCache,
        )
        .expect("CacheOnly stale snapshot without refresh error must be valid");
        assert_eq!(meta.source(), ReadSource::PersistentCache);
        assert_eq!(meta.freshness(), CacheFreshness::Stale);
        assert_eq!(meta.refresh_failure(), None);

        let fallback = cached_read_metadata(
            Service::CampusCard,
            &observed,
            "cache",
            "stale",
            true,
            ReadSource::PersistentCache,
        )
        .expect("stale fallback with refresh error must carry ServiceUnavailable");
        assert_eq!(fallback.freshness(), CacheFreshness::Stale);
        assert_eq!(fallback.refresh_failure(), Some(ErrorCode::ServiceUnavailable));

        assert_eq!(
            cached_read_metadata(
                Service::Electricity,
                &observed,
                "live",
                "stale",
                false,
                ReadSource::PersistentCache,
            )
            .unwrap_err()
            .code(),
            ErrorCode::InvalidResponse
        );
        assert_eq!(
            cached_read_metadata(
                Service::Electricity,
                &observed,
                "cache",
                "ready",
                true,
                ReadSource::PersistentCache,
            )
            .unwrap_err()
            .code(),
            ErrorCode::InvalidResponse
        );
    }

    #[test]
    fn learn_cache_metadata_accepts_stale_cache_only_without_refresh_error() {
        let observed = (Utc::now() - chrono::Duration::hours(10)).to_rfc3339();
        let meta = learn_cache_metadata(
            &observed,
            "cache",
            "stale",
            false,
            ReadSource::PersistentCache,
        )
        .expect("Learn CacheOnly stale snapshot without refresh error must be valid");
        assert_eq!(meta.source(), ReadSource::PersistentCache);
        assert_eq!(meta.freshness(), CacheFreshness::Stale);
        assert_eq!(meta.refresh_failure(), None);
    }
}
