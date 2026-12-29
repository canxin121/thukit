//! Flutter bridge adapters over the curated public Rust SDK.
//!
//! All bridge DTOs are defined in this crate. FRB-generated trait
//! implementations therefore remain local to the bridge package instead of
//! being implemented for types owned by the SDK or protocol engine.

use std::{collections::HashMap, fmt, path::PathBuf};

use crate::sdk::{
    Client as SdkClient, ClientBuilder, Error as SdkError,
    assessment::{
        AssessmentAnswers, AssessmentFormView, AssessmentList, AssessmentPersonAnswers,
        AssessmentPersonRole, AssessmentPersonView, AssessmentQuestionAnswer, AssessmentRef,
    },
    auth::{
        AccountAuthState, AccountAuthStatus, AuthStatus, IdentityLoginOutcome,
        IdentityLoginRequest, LoginStage, SecondFactorMethod, SelfServiceLoginOutcome,
        SelfServiceLoginPhase, SelfServiceLoginRequest,
    },
    bank::{BankLedger, BankPaymentLedger, GraduateIncomePage},
    calendar::{
        AcademicTerm, LearnTermCalendar, SchoolCalendarImage, SchoolCalendarLanguage,
        SchoolCalendarQuery, SchoolCalendarSemester,
    },
    campus_card::{
        CampusCardAccount, CampusCardInteraction, CampusCardPasswordRequest,
        CampusCardTransactionRange, CampusCardTransactionType, CampusCardTransactions,
        CampusCardWriteRequest,
    },
    classrooms::{
        BuildingRef, ClassroomAvailability, ClassroomBuildings, ClassroomSlotStatus, ClassroomWeek,
        ClassroomWeekSelection,
    },
    config::{
        CacheTtlConfig, ClientCachePolicy, CredentialStoragePolicy, IdentitySessionStoragePolicy,
        NetworkProfileStoragePolicy,
    },
    course_score::CourseScore,
    electricity::{ElectricityPaymentHistory, ElectricityRemainder},
    experience::{
        DormitoryLocationPreferenceDto as SdkDormitoryLocationPreferenceDto,
        ExperiencePreferencesDto as SdkExperiencePreferencesDto,
        LaundryBuildingPreferenceDto as SdkLaundryBuildingPreferenceDto,
    },
    invoice::{InvoiceDocument, InvoicePage, InvoiceRef},
    laundry::{
        LAUNDRY_PROVIDERS, LaundryBuilding, LaundryBuildingGroup, LaundryError, LaundryMachine,
        LaundryRoom, LaundryRoomsReport,
    },
    learn::{
        CourseAnnouncements, CourseCatalog, CourseDiscussions, CourseFileCategories, CourseFileRef,
        CourseFiles, CourseRef, HomeworkAttachmentKind, HomeworkDetail, HomeworkGradeReport, HomeworkList, HomeworkRef,
        HomeworkState, SavedCourseFile,
    },
    library::{
        FloorRef, LibraryAvailability, LibraryDay, LibraryDirectory, LibraryRef,
        LibraryReservationRef, LibraryReservations, LibrarySocketAvailability, LibrarySocketState,
        LibraryTimeWindows, SeatRef, SeatWindowRef, SectionRef,
    },
    library_room::{LibraryRoomCatalog, LibraryRoomRecord},
    network::{
        NetworkAccessMethod, NetworkProfileId, NetworkProfileInput, NetworkProfilePassword,
        NetworkProfileSummary, PortalAddressRegistration, PortalConnectionResult,
        PortalConnectionState, PreparedNetworkInput,
    },
    news::{
        ArticleDetail, ArticleRef, NewsArticle, NewsCatalog, NewsCatalogCoverage, NewsChannelRef,
        NewsFavorites, NewsPage, NewsQuery, NewsSourceRef, NewsSubscriptionRef, NewsSubscriptions,
    },
    overview::{DailyOverview, OverviewSchedule, OverviewScheduleKind, OverviewTodo},
    physical_exam::PhysicalExamReport,
    program::{CourseSetKind, CourseState, ProgramCompletion},
    read::{
        CacheFreshness, IncompleteReason, ReadCoverage, ReadMetadata, ReadPolicy, ReadResult,
        ReadSource,
    },
    registrar::{
        AcademicStage, ExamReport, ExamWeekday, GradeReport, GradeReportKind, GradeSource,
        ScheduleEvent,
        ScheduleEventKind, SemesterSchedule,
    },
    reserves::{ReservesBookDetail, ReservesRef, ReservesSearch},
    self_service::{AccountProfile, DeviceRef, OnlineDevice, UsageBalance},
    service_hall::{
        PendingTasks, PhaseDetails, ServiceDirectory, ServiceHallReadPolicy, TaskView,
        WorkflowTaskList, WorkflowTaskRef,
    },
    sports::{SportsReservationRecord, SportsResources},
    water::{WATER_BRANDS, WaterLookupError, read_water_user as sdk_read_water_user},
};

/// The account state of one of the two independent Auth domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountStateDto {
    SignedOut,
    RestoredUnverified,
    Authenticated,
    NeedsInteraction,
    Authenticating,
    Expired,
    Unknown,
}

/// Redacted status for one account domain.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountStatusDto {
    pub state: AccountStateDto,
    pub username: Option<String>,
}

impl fmt::Debug for AccountStatusDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AccountStatusDto")
            .field("state", &self.state)
            .field("account_selected", &self.username.is_some())
            .finish()
    }
}

/// Independent unified Identity and network SelfService account status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthStatusDto {
    pub identity: AccountStatusDto,
    pub self_service: AccountStatusDto,
    pub trusted_device_status: Option<String>,
    pub automatic_recovery_enabled: bool,
    pub login_required: bool,
    pub recovery_retry_after_seconds: Option<u32>,
}

/// A stable, credential-free error crossing the Flutter bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdkErrorDto {
    pub service: String,
    pub code: String,
    pub retry_after_ms: Option<u64>,
    pub diagnostic_id: String,
}

impl fmt::Display for SdkErrorDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.service, self.code)
    }
}

impl std::error::Error for SdkErrorDto {}

impl From<SdkError> for SdkErrorDto {
    fn from(error: SdkError) -> Self {
        Self {
            service: error.service().as_str().to_owned(),
            code: error.code().as_str().to_owned(),
            retry_after_ms: error
                .retry_after()
                .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64),
            diagnostic_id: error.diagnostic_id().to_string(),
        }
    }
}

/// Identity academic-stage preference for a single explicit login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStageDto {
    Auto,
    Undergraduate,
    Graduate,
}

impl From<LoginStageDto> for LoginStage {
    fn from(value: LoginStageDto) -> Self {
        match value {
            LoginStageDto::Auto => Self::Auto,
            LoginStageDto::Undergraduate => Self::Undergraduate,
            LoginStageDto::Graduate => Self::Graduate,
        }
    }
}

/// Suggests the Identity login-stage preference without creating a Client or
/// performing authentication/network I/O.
pub fn suggest_identity_login_stage(username: String) -> Option<LoginStageDto> {
    crate::sdk::auth::suggest_login_stage(&username).and_then(|stage| match stage {
        LoginStage::Auto => Some(LoginStageDto::Auto),
        LoginStage::Undergraduate => Some(LoginStageDto::Undergraduate),
        LoginStage::Graduate => Some(LoginStageDto::Graduate),
        _ => None,
    })
}

/// Result of an explicit Identity login or second-factor step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityLoginResultDto {
    pub status: AuthStatusDto,
    pub requires_interaction: bool,
    pub methods: Vec<String>,
    pub masked_phone: Option<String>,
}

/// Supported Identity second-factor method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondFactorMethodDto {
    Sms,
    Wechat,
    Mobile,
    Totp,
}

impl From<SecondFactorMethodDto> for SecondFactorMethod {
    fn from(value: SecondFactorMethodDto) -> Self {
        match value {
            SecondFactorMethodDto::Sms => Self::Sms,
            SecondFactorMethodDto::Wechat => Self::Wechat,
            SecondFactorMethodDto::Mobile => Self::Mobile,
            SecondFactorMethodDto::Totp => Self::Totp,
        }
    }
}

/// Image challenge for an explicit SelfService login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfServiceCaptchaDto {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Result of submitting the SelfService image challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfServiceLoginResultDto {
    pub status: AuthStatusDto,
    pub requires_interaction: bool,
    pub credentials_saved: bool,
}

/// Current local phase of an explicit SelfService captcha login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfServiceLoginPhaseDto {
    CaptchaReady,
    RefreshRequired,
    RestartRequired,
    Unknown,
}

impl From<SelfServiceLoginPhase> for SelfServiceLoginPhaseDto {
    fn from(value: SelfServiceLoginPhase) -> Self {
        match value {
            SelfServiceLoginPhase::CaptchaReady => Self::CaptchaReady,
            SelfServiceLoginPhase::RefreshRequired => Self::RefreshRequired,
            SelfServiceLoginPhase::RestartRequired => Self::RestartRequired,
            _ => Self::Unknown,
        }
    }
}

/// Cache policy for a news read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadPolicyDto {
    CacheOnly,
    PreferFreshCache,
    Refresh,
    RefreshOrCached,
}

impl From<ReadPolicyDto> for ReadPolicy {
    fn from(value: ReadPolicyDto) -> Self {
        match value {
            ReadPolicyDto::CacheOnly => Self::CacheOnly,
            ReadPolicyDto::PreferFreshCache => Self::PreferFreshCache,
            ReadPolicyDto::Refresh => Self::Refresh,
            ReadPolicyDto::RefreshOrCached => Self::RefreshOrCached,
        }
    }
}

/// Cache behavior for an explicit service-hall read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceHallReadPolicyDto {
    CacheOnly,
    PreferFreshCache,
    Refresh,
}

impl From<ServiceHallReadPolicyDto> for ServiceHallReadPolicy {
    fn from(value: ServiceHallReadPolicyDto) -> Self {
        match value {
            ServiceHallReadPolicyDto::CacheOnly => Self::CacheOnly,
            ServiceHallReadPolicyDto::PreferFreshCache => Self::PreferFreshCache,
            ServiceHallReadPolicyDto::Refresh => Self::Refresh,
        }
    }
}

/// Stable origin categories for data returned by the SDK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadSourceDto {
    Live,
    MemoryCache,
    ClientCache,
    PersistentCache,
    Unknown,
}

impl From<ReadSource> for ReadSourceDto {
    fn from(value: ReadSource) -> Self {
        match value {
            ReadSource::Live => Self::Live,
            ReadSource::MemoryCache => Self::MemoryCache,
            ReadSource::ClientCache => Self::ClientCache,
            ReadSource::PersistentCache => Self::PersistentCache,
            _ => Self::Unknown,
        }
    }
}

/// Freshness classification for a cache-backed read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheFreshnessDto {
    Fresh,
    Stale,
    NotApplicable,
    Unknown,
}

impl From<CacheFreshness> for CacheFreshnessDto {
    fn from(value: CacheFreshness) -> Self {
        match value {
            CacheFreshness::Fresh => Self::Fresh,
            CacheFreshness::Stale => Self::Stale,
            CacheFreshness::NotApplicable => Self::NotApplicable,
            _ => Self::Unknown,
        }
    }
}

/// Completeness categories for bounded collection reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadCoverageDto {
    Complete,
    PartialReadLimitReached,
    PartialSourceChanged,
    PartialCompletionUnconfirmed,
    Unknown,
}

impl From<ReadCoverage> for ReadCoverageDto {
    fn from(value: ReadCoverage) -> Self {
        match value {
            ReadCoverage::Complete => Self::Complete,
            ReadCoverage::Partial(IncompleteReason::ReadLimitReached) => {
                Self::PartialReadLimitReached
            }
            ReadCoverage::Partial(IncompleteReason::SourceChanged) => Self::PartialSourceChanged,
            ReadCoverage::Partial(IncompleteReason::CompletionUnconfirmed) => {
                Self::PartialCompletionUnconfirmed
            }
            ReadCoverage::Partial(_) => Self::Unknown,
            _ => Self::Unknown,
        }
    }
}

/// Source, freshness, observation time, and completeness of a successful read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadMetadataDto {
    pub source: ReadSourceDto,
    pub freshness: CacheFreshnessDto,
    pub observed_at_utc: String,
    pub coverage: ReadCoverageDto,
    pub refresh_failure_code: Option<String>,
}

impl From<&ReadMetadata> for ReadMetadataDto {
    fn from(value: &ReadMetadata) -> Self {
        Self {
            source: value.source().into(),
            freshness: value.freshness().into(),
            observed_at_utc: value
                .observed_at()
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            coverage: value.coverage().into(),
            refresh_failure_code: value.refresh_failure().map(|code| code.as_str().to_owned()),
        }
    }
}

/// The account's saved campus and dormitory location. Debug output omits the
/// location strings because they identify a residence.
#[derive(Clone, PartialEq, Eq)]
pub struct DormitoryLocationPreferenceDto {
    pub campus: Option<String>,
    pub building: Option<String>,
    pub floor: Option<String>,
    pub room: Option<String>,
}

impl fmt::Debug for DormitoryLocationPreferenceDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DormitoryLocationPreferenceDto")
            .field("campus_present", &self.campus.is_some())
            .field("building_present", &self.building.is_some())
            .field("floor_present", &self.floor.is_some())
            .field("room_present", &self.room.is_some())
            .finish()
    }
}

/// Provider-bound laundry selection. The building ID is omitted from Debug.
#[derive(Clone, PartialEq, Eq)]
pub struct LaundryBuildingPreferenceDto {
    pub provider: String,
    pub building_id: String,
}

impl fmt::Debug for LaundryBuildingPreferenceDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LaundryBuildingPreferenceDto")
            .field("provider", &self.provider)
            .field("building_id_present", &!self.building_id.is_empty())
            .finish()
    }
}

/// Account-scoped dashboard and location preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExperiencePreferencesDto {
    pub compact: bool,
    pub auto_refresh: bool,
    pub preload: bool,
    pub section_order: Vec<String>,
    pub hidden_sections: Vec<String>,
    pub pinned_services: Vec<String>,
    pub dormitory: Option<DormitoryLocationPreferenceDto>,
    pub laundry_building: Option<LaundryBuildingPreferenceDto>,
}

impl From<SdkExperiencePreferencesDto> for ExperiencePreferencesDto {
    fn from(value: SdkExperiencePreferencesDto) -> Self {
        Self {
            compact: value.compact,
            auto_refresh: value.auto_refresh,
            preload: value.preload,
            section_order: value.section_order,
            hidden_sections: value.hidden_sections,
            pinned_services: value.pinned_services,
            dormitory: value
                .dormitory
                .map(|location| DormitoryLocationPreferenceDto {
                    campus: location.campus,
                    building: location.building,
                    floor: location.floor,
                    room: location.room,
                }),
            laundry_building: value.laundry_building.map(|selection| {
                LaundryBuildingPreferenceDto {
                    provider: selection.provider,
                    building_id: selection.building_id,
                }
            }),
        }
    }
}

impl From<ExperiencePreferencesDto> for SdkExperiencePreferencesDto {
    fn from(value: ExperiencePreferencesDto) -> Self {
        Self {
            compact: value.compact,
            auto_refresh: value.auto_refresh,
            preload: value.preload,
            section_order: value.section_order,
            hidden_sections: value.hidden_sections,
            pinned_services: value.pinned_services,
            dormitory: value
                .dormitory
                .map(|location| SdkDormitoryLocationPreferenceDto {
                    campus: location.campus,
                    building: location.building,
                    floor: location.floor,
                    room: location.room,
                }),
            laundry_building: value.laundry_building.map(|selection| {
                SdkLaundryBuildingPreferenceDto {
                    provider: selection.provider,
                    building_id: selection.building_id,
                }
            }),
        }
    }
}

/// Stable categories for a verified daily overview schedule row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverviewScheduleKindDto {
    Course,
    Exam,
    Event,
    Deadline,
    Reminder,
    Unknown,
}

impl From<OverviewScheduleKind> for OverviewScheduleKindDto {
    fn from(value: OverviewScheduleKind) -> Self {
        match value {
            OverviewScheduleKind::Course => Self::Course,
            OverviewScheduleKind::Exam => Self::Exam,
            OverviewScheduleKind::Event => Self::Event,
            OverviewScheduleKind::Deadline => Self::Deadline,
            OverviewScheduleKind::Reminder => Self::Reminder,
            _ => Self::Unknown,
        }
    }
}

/// One schedule row supplied by the Rust overview resolver.
#[derive(Clone, PartialEq, Eq)]
pub struct OverviewScheduleDto {
    pub title: String,
    pub kind: OverviewScheduleKindDto,
    pub starts_at_utc: String,
    pub ends_at_utc: Option<String>,
    pub all_day: bool,
    pub location: Option<String>,
}

impl fmt::Debug for OverviewScheduleDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OverviewScheduleDto")
            .field("kind", &self.kind)
            .field("title_present", &!self.title.is_empty())
            .finish()
    }
}

/// One current Learn assignment in the daily overview.
#[derive(Clone, PartialEq, Eq)]
pub struct OverviewTodoDto {
    pub title: String,
    pub due_at_utc: Option<String>,
}

impl fmt::Debug for OverviewTodoDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OverviewTodoDto")
            .field("title_present", &!self.title.is_empty())
            .field("due_at_present", &self.due_at_utc.is_some())
            .finish()
    }
}

/// Section-level failure flags; a partial summary is never labeled complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverviewSectionFailuresDto {
    pub courses: bool,
    pub schedule: bool,
    pub todos: bool,
    pub services: bool,
    pub updates: bool,
}

/// One account-bound daily summary without protocol selectors.
#[derive(Clone, PartialEq, Eq)]
pub struct DailyOverviewDto {
    pub date: String,
    pub semester: Option<String>,
    pub course_count: u32,
    pub pending_todo_count: u32,
    pub completed_todo_count: u32,
    pub today_schedule: Vec<OverviewScheduleDto>,
    pub upcoming_todos: Vec<OverviewTodoDto>,
    pub next_schedule: Option<OverviewScheduleDto>,
    pub section_failures: OverviewSectionFailuresDto,
}

impl fmt::Debug for DailyOverviewDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DailyOverviewDto")
            .field("date", &self.date)
            .field("schedule_count", &self.today_schedule.len())
            .field("todo_count", &self.upcoming_todos.len())
            .field("section_failures", &self.section_failures)
            .finish()
    }
}

/// A daily summary with source, freshness, and completeness evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyOverviewResultDto {
    pub data: DailyOverviewDto,
    pub metadata: ReadMetadataDto,
}

fn overview_schedule_dto(value: &OverviewSchedule) -> OverviewScheduleDto {
    OverviewScheduleDto {
        title: value.title().to_owned(),
        kind: value.kind().into(),
        starts_at_utc: value.starts_at().to_rfc3339(),
        ends_at_utc: value.ends_at().map(|instant| instant.to_rfc3339()),
        all_day: value.is_all_day(),
        location: value.location().map(ToOwned::to_owned),
    }
}

fn overview_todo_dto(value: &OverviewTodo) -> OverviewTodoDto {
    OverviewTodoDto {
        title: value.title().to_owned(),
        due_at_utc: value.due_at().map(|instant| instant.to_rfc3339()),
    }
}

fn daily_overview_result(value: ReadResult<DailyOverview>) -> DailyOverviewResultDto {
    let (overview, metadata) = value.into_parts();
    let failures = overview.section_failures();
    DailyOverviewResultDto {
        data: DailyOverviewDto {
            date: overview.date().to_string(),
            semester: overview.semester().map(ToOwned::to_owned),
            course_count: overview.course_count(),
            pending_todo_count: overview.pending_todo_count(),
            completed_todo_count: overview.completed_todo_count(),
            today_schedule: overview
                .today_schedule()
                .iter()
                .map(overview_schedule_dto)
                .collect(),
            upcoming_todos: overview
                .upcoming_todos()
                .iter()
                .map(overview_todo_dto)
                .collect(),
            next_schedule: overview.next_schedule().map(overview_schedule_dto),
            section_failures: OverviewSectionFailuresDto {
                courses: failures.courses,
                schedule: failures.schedule,
                todos: failures.todos,
                services: failures.services,
                updates: failures.updates,
            },
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Academic stage established by this Client's Registrar proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcademicStageDto {
    Undergraduate,
    Graduate,
    Unknown,
}

impl From<AcademicStage> for AcademicStageDto {
    fn from(value: AcademicStage) -> Self {
        match value {
            AcademicStage::Undergraduate => Self::Undergraduate,
            AcademicStage::Graduate => Self::Graduate,
            _ => Self::Unknown,
        }
    }
}

/// The selected undergraduate grade curriculum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradeReportKindDto {
    FirstDegree,
    SecondDegree,
    Minor,
    Unknown,
}

impl From<GradeReportKind> for GradeReportKindDto {
    fn from(value: GradeReportKind) -> Self {
        match value {
            GradeReportKind::FirstDegree => Self::FirstDegree,
            GradeReportKind::SecondDegree => Self::SecondDegree,
            GradeReportKind::Minor => Self::Minor,
            _ => Self::Unknown,
        }
    }
}

/// Which official Tsinghua Registrar grade report source to fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradeSourceDto {
    AllCourses,
    ChineseTranscript,
    EnglishTranscript,
}

impl From<GradeSourceDto> for GradeSource {
    fn from(value: GradeSourceDto) -> Self {
        match value {
            GradeSourceDto::AllCourses => Self::AllCourses,
            GradeSourceDto::ChineseTranscript => Self::ChineseTranscript,
            GradeSourceDto::EnglishTranscript => Self::EnglishTranscript,
        }
    }
}

/// A normalized category for one semester-schedule event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleEventKindDto {
    Course,
    Exam,
    Event,
    Deadline,
    Reminder,
    Unknown,
}

impl From<ScheduleEventKind> for ScheduleEventKindDto {
    fn from(value: ScheduleEventKind) -> Self {
        match value {
            ScheduleEventKind::Course => Self::Course,
            ScheduleEventKind::Exam => Self::Exam,
            ScheduleEventKind::Event => Self::Event,
            ScheduleEventKind::Deadline => Self::Deadline,
            ScheduleEventKind::Reminder => Self::Reminder,
            _ => Self::Unknown,
        }
    }
}

/// A validated weekday in an examination report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExamWeekdayDto {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
    Unknown,
}

impl From<ExamWeekday> for ExamWeekdayDto {
    fn from(value: ExamWeekday) -> Self {
        match value {
            ExamWeekday::Monday => Self::Monday,
            ExamWeekday::Tuesday => Self::Tuesday,
            ExamWeekday::Wednesday => Self::Wednesday,
            ExamWeekday::Thursday => Self::Thursday,
            ExamWeekday::Friday => Self::Friday,
            ExamWeekday::Saturday => Self::Saturday,
            ExamWeekday::Sunday => Self::Sunday,
            _ => Self::Unknown,
        }
    }
}

/// A semester selector for the published school calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchoolCalendarSemesterDto {
    Autumn,
    Spring,
    Unknown,
}

/// A language selector for the published school calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchoolCalendarLanguageDto {
    Chinese,
    English,
    Unknown,
}

/// Whether INFO confirmed the complete channel directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsCatalogCoverageDto {
    Complete,
    Partial,
    Unknown,
}

impl From<NewsCatalogCoverage> for NewsCatalogCoverageDto {
    fn from(value: NewsCatalogCoverage) -> Self {
        match value {
            NewsCatalogCoverage::Complete => Self::Complete,
            NewsCatalogCoverage::Partial => Self::Partial,
            _ => Self::Unknown,
        }
    }
}

/// One source option from the latest INFO catalog.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsSourceDto {
    pub reference_id: String,
    pub name: String,
}

impl fmt::Debug for NewsSourceDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsSourceDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("name", &self.name)
            .finish()
    }
}

/// One channel option from the latest INFO catalog.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsChannelDto {
    pub reference_id: String,
    pub title: String,
}

impl fmt::Debug for NewsChannelDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsChannelDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("title", &self.title)
            .finish()
    }
}

/// Validated source and channel choices from INFO.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsCatalogDto {
    pub sources: Vec<NewsSourceDto>,
    pub channels: Vec<NewsChannelDto>,
    pub channel_coverage: NewsCatalogCoverageDto,
}

impl fmt::Debug for NewsCatalogDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsCatalogDto")
            .field("source_count", &self.sources.len())
            .field("channel_count", &self.channels.len())
            .field("channel_coverage", &self.channel_coverage)
            .finish()
    }
}

/// A catalog read with freshness and completeness evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsCatalogResultDto {
    pub data: NewsCatalogDto,
    pub metadata: ReadMetadataDto,
}

/// One article shown in an INFO page. Detail selection stays opaque.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsArticleDto {
    pub reference_id: String,
    pub title: String,
    pub published_at: String,
    pub source: String,
    pub topped: bool,
    pub channel: String,
    pub favorited: bool,
}

impl fmt::Debug for NewsArticleDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsArticleDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("title", &self.title)
            .field("published_at", &self.published_at)
            .field("source", &self.source)
            .field("topped", &self.topped)
            .field("channel", &self.channel)
            .field("favorited", &self.favorited)
            .finish()
    }
}

/// One INFO news page. It does not imply later pages were fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsPageDto {
    pub page: u32,
    pub articles: Vec<NewsArticleDto>,
}

/// A news page and its source, freshness, and query coverage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsPageResultDto {
    pub data: NewsPageDto,
    pub metadata: ReadMetadataDto,
}

/// One saved INFO subscription rule.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsSubscriptionDto {
    pub reference_id: String,
    pub title: String,
    pub order: i64,
    pub sources: Vec<String>,
    pub channels: Vec<String>,
    pub keyword: String,
}

impl fmt::Debug for NewsSubscriptionDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsSubscriptionDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("title", &self.title)
            .field("order", &self.order)
            .field("source_count", &self.sources.len())
            .field("channel_count", &self.channels.len())
            .field("keyword", &"[redacted]")
            .finish()
    }
}

/// Current Identity-account INFO subscription rules.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsSubscriptionsDto {
    pub rules: Vec<NewsSubscriptionDto>,
}

impl fmt::Debug for NewsSubscriptionsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsSubscriptionsDto")
            .field("rule_count", &self.rules.len())
            .finish()
    }
}

/// Subscription rules with provenance metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsSubscriptionsResultDto {
    pub data: NewsSubscriptionsDto,
    pub metadata: ReadMetadataDto,
}

/// All favorite news items from the complete bounded read.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsFavoritesDto {
    pub articles: Vec<NewsArticleDto>,
}

impl fmt::Debug for NewsFavoritesDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsFavoritesDto")
            .field("article_count", &self.articles.len())
            .finish()
    }
}

/// Complete bounded favorites and their provenance metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsFavoritesResultDto {
    pub data: NewsFavoritesDto,
    pub metadata: ReadMetadataDto,
}

/// One cleaned attachment name without an upstream URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsAttachmentDto {
    pub id: Option<String>,
    pub name: String,
}

/// Read-only article detail selected by a current opaque article reference.
#[derive(Clone, PartialEq, Eq)]
pub struct ArticleDetailDto {
    pub title: String,
    pub content_html: String,
    pub summary: String,
    pub attachments: Vec<NewsAttachmentDto>,
}

impl fmt::Debug for ArticleDetailDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ArticleDetailDto")
            .field("title", &self.title)
            .field("content_html", &"[redacted]")
            .field("summary", &"[redacted]")
            .field("attachment_count", &self.attachments.len())
            .finish()
    }
}

/// Article detail and its source/freshness metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArticleDetailResultDto {
    pub data: ArticleDetailDto,
    pub metadata: ReadMetadataDto,
}

fn news_catalog_result(
    value: ReadResult<NewsCatalog>,
    source_references: &mut HashMap<String, NewsSourceRef>,
    channel_references: &mut HashMap<String, NewsChannelRef>,
) -> NewsCatalogResultDto {
    let (catalog, metadata) = value.into_parts();
    let mut next_source_references = HashMap::new();
    let mut next_channel_references = HashMap::new();
    let sources = catalog
        .sources()
        .iter()
        .map(|source| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_source_references.insert(reference_id.clone(), source.reference().clone());
            NewsSourceDto {
                reference_id,
                name: source.name().to_owned(),
            }
        })
        .collect();
    let channels = catalog
        .channels()
        .iter()
        .map(|channel| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_channel_references.insert(reference_id.clone(), channel.reference().clone());
            NewsChannelDto {
                reference_id,
                title: channel.title().to_owned(),
            }
        })
        .collect();
    *source_references = next_source_references;
    *channel_references = next_channel_references;
    NewsCatalogResultDto {
        data: NewsCatalogDto {
            sources,
            channels,
            channel_coverage: catalog.channel_coverage().into(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn news_article_dto(
    value: &NewsArticle,
    references: &mut HashMap<String, ArticleRef>,
) -> NewsArticleDto {
    let reference_id = uuid::Uuid::new_v4().to_string();
    references.insert(reference_id.clone(), value.reference().clone());
    NewsArticleDto {
        reference_id,
        title: value.title().to_owned(),
        published_at: value.published_at().to_owned(),
        source: value.source().to_owned(),
        topped: value.is_topped(),
        channel: value.channel().to_owned(),
        favorited: value.is_favorited(),
    }
}

fn news_page_result(
    value: ReadResult<NewsPage>,
    references: &mut HashMap<String, ArticleRef>,
) -> NewsPageResultDto {
    let (page, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let articles = page
        .items()
        .iter()
        .map(|article| news_article_dto(article, &mut next_references))
        .collect();
    *references = next_references;
    NewsPageResultDto {
        data: NewsPageDto {
            page: page.page(),
            articles,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn news_subscriptions_result(
    value: ReadResult<NewsSubscriptions>,
    references: &mut HashMap<String, NewsSubscriptionRef>,
) -> NewsSubscriptionsResultDto {
    let (subscriptions, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let rules = subscriptions
        .rules()
        .iter()
        .map(|rule| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_references.insert(reference_id.clone(), rule.reference().clone());
            NewsSubscriptionDto {
                reference_id,
                title: rule.title().to_owned(),
                order: rule.order(),
                sources: rule.sources().to_vec(),
                channels: rule.channels().to_vec(),
                keyword: rule.keyword().to_owned(),
            }
        })
        .collect();
    *references = next_references;
    NewsSubscriptionsResultDto {
        data: NewsSubscriptionsDto { rules },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn news_favorites_result(
    value: ReadResult<NewsFavorites>,
    references: &mut HashMap<String, ArticleRef>,
) -> NewsFavoritesResultDto {
    let (favorites, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let articles = favorites
        .items()
        .iter()
        .map(|article| news_article_dto(article, &mut next_references))
        .collect();
    *references = next_references;
    NewsFavoritesResultDto {
        data: NewsFavoritesDto { articles },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn article_detail_result(value: ReadResult<ArticleDetail>) -> ArticleDetailResultDto {
    let (detail, metadata) = value.into_parts();
    ArticleDetailResultDto {
        data: ArticleDetailDto {
            title: detail.title().to_owned(),
            content_html: detail.content_html().to_owned(),
            summary: detail.summary().to_owned(),
            attachments: detail
                .attachments()
                .iter()
                .map(|attachment| NewsAttachmentDto {
                    id: attachment.id().map(ToOwned::to_owned),
                    name: attachment.name().to_owned(),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn campus_card_account_result(value: ReadResult<CampusCardAccount>) -> CampusCardAccountResultDto {
    let (account, metadata) = value.into_parts();
    CampusCardAccountResultDto {
        data: CampusCardAccountDto {
            display_name: account.display_name().to_owned(),
            display_name_latin: account.display_name_latin().map(str::to_owned),
            department_name: account.department_name().to_owned(),
            department_name_latin: account.department_name_latin().map(str::to_owned),
            department_id: account.department_id(),
            gender: account.gender().map(str::to_owned),
            effective_at: account.effective_at().to_owned(),
            valid_until: account.valid_until().to_owned(),
            balance_cents: account.balance_cents(),
            card_status: account.card_status().to_owned(),
            last_transaction_at: account.last_transaction_at().to_owned(),
            daily_limit_cents: account.daily_limit_cents(),
            one_time_limit_cents: account.one_time_limit_cents(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn campus_card_transactions_result(
    value: ReadResult<CampusCardTransactions>,
) -> CampusCardTransactionsResultDto {
    let (transactions, metadata) = value.into_parts();
    let range = transactions.range();
    CampusCardTransactionsResultDto {
        data: CampusCardTransactionsDto {
            start_date: range.start_date().to_owned(),
            end_date: range.end_date().to_owned(),
            transaction_type: range.transaction_type().into(),
            items: transactions
                .items()
                .iter()
                .map(|transaction| CampusCardTransactionDto {
                    summary: transaction.summary().to_owned(),
                    occurred_at: transaction.occurred_at().to_owned(),
                    post_balance_cents: transaction.post_balance_cents(),
                    amount_cents: transaction.amount_cents(),
                    merchant_address: transaction.merchant_address().to_owned(),
                    merchant_name: transaction.merchant_name().map(str::to_owned),
                    transaction_name: transaction.transaction_name().to_owned(),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn electricity_remainder_result(
    value: ReadResult<ElectricityRemainder>,
) -> ElectricityRemainderResultDto {
    let (remainder, metadata) = value.into_parts();
    ElectricityRemainderResultDto {
        data: ElectricityRemainderDto {
            value: remainder.value(),
            update_time: remainder.update_time().to_owned(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn electricity_payment_history_result(
    value: ReadResult<ElectricityPaymentHistory>,
) -> ElectricityPaymentHistoryResultDto {
    let (history, metadata) = value.into_parts();
    ElectricityPaymentHistoryResultDto {
        data: ElectricityPaymentHistoryDto {
            empty: history.is_empty(),
            records: history
                .records()
                .iter()
                .map(|record| ElectricityPaymentRecordDto {
                    occurred_at: record.occurred_at().to_owned(),
                    amount: record.amount(),
                    status: record.status().to_owned(),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens the validated report into bridge-safe scalars.  The reference
/// total keeps its label so a bridge consumer cannot present a local
/// recomputation as a service score.
fn physical_exam_result(value: ReadResult<PhysicalExamReport>) -> PhysicalExamResultDto {
    let (report, metadata) = value.into_parts();
    let items = report.items();
    let mut item_dtos = Vec::new();
    for (key, item) in items.reported() {
        item_dtos.push(PhysicalExamItemDto {
            key: key.to_owned(),
            measurement: item.measurement.clone(),
            score: item.score.clone(),
        });
    }
    PhysicalExamResultDto {
        data: PhysicalExamDataDto {
            no_result: report.no_result(),
            exemption: report.exemption().map(str::to_owned),
            exemption_reason: report.exemption_reason().map(str::to_owned),
            total: report.total().map(str::to_owned),
            standard_score: report.standard_score().map(str::to_owned),
            bonus_score: report.bonus_score().map(str::to_owned),
            long_run_bonus_score: report.long_run_bonus_score().map(str::to_owned),
            height: report.height().map(str::to_owned),
            weight: report.weight().map(str::to_owned),
            physical_education_grade: report.physical_education_grade().map(str::to_owned),
            reference_total: report.reference_total(),
            reference_total_label: PhysicalExamReport::REFERENCE_TOTAL_LABEL.to_owned(),
            items: item_dtos,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one course-score lookup into bridge-safe scalars.  Every field is
/// the service's own answer about this account and course; nothing in it
/// identifies the account.
fn course_score_result(value: ReadResult<CourseScore>) -> CourseScoreResultDto {
    let (score, metadata) = value.into_parts();
    CourseScoreResultDto {
        data: CourseScoreDto {
            name: score.name().to_owned(),
            credit: score.credit(),
            grade: score.grade().to_owned(),
            empty: score.is_empty(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens the completion report into bridge-safe rows.  Course state and
/// course-set kind are stringified so a bridge consumer never has to map a
/// generated enum; the plan's own credit targets are passed through unchanged.
fn program_completion_result(value: ReadResult<ProgramCompletion>) -> ProgramCompletionResultDto {
    let (report, metadata) = value.into_parts();
    let course_sets = report
        .course_sets
        .into_iter()
        .map(|set| ProgramCourseSetDto {
            name: set.name,
            kind: match set.kind {
                CourseSetKind::Compulsory => "compulsory",
                CourseSetKind::Restricted => "restricted",
                CourseSetKind::Elective => "elective",
                CourseSetKind::Excluded => "excluded",
            }
            .to_owned(),
            required_credit: set.required_credit,
            completed_credit: set.completed_credit,
            required_course_count: set.required_course_count,
            completed_course_count: set.completed_course_count,
            full_completed: set.full_completed,
            courses: set
                .courses
                .into_iter()
                .map(|course| ProgramCourseDto {
                    course_id: course.course_id,
                    name: course.name,
                    credit: course.credit,
                    point: course.point,
                    grade: course.grade,
                    state: match course.state {
                        CourseState::Completed => "completed",
                        CourseState::Elected => "elected",
                        CourseState::NotCompleted => "not_completed",
                    }
                    .to_owned(),
                })
                .collect(),
        })
        .collect();
    ProgramCompletionResultDto {
        data: ProgramCompletionDataDto {
            completed_credit: report.completed_credit,
            compulsory_credit: report.compulsory_credit,
            restricted_credit: report.restricted_credit,
            elective_credit: report.elective_credit,
            duplicated_courses: report.duplicated_courses,
            excluded_credit: report.excluded_credit,
            course_sets,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens the questionnaire list into bridge-safe rows.  Each row carries
/// the questionnaire's name, whether it was already filled in, and an opaque
/// handle; the service's own route never crosses the bridge.
fn assessment_list_result(
    value: ReadResult<AssessmentList>,
    references: &mut HashMap<String, AssessmentRef>,
) -> AssessmentListResultDto {
    let (list, metadata) = value.into_parts();
    references.clear();
    let items = list
        .items
        .iter()
        .map(|item| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            references.insert(reference_id.clone(), item.reference.clone());
            AssessmentListItemDto {
                name: item.name.clone(),
                evaluated: item.evaluated,
                reference_id,
            }
        })
        .collect();
    AssessmentListResultDto {
        data: AssessmentListDataDto { items },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one questionnaire's display copy into its bridge shape.
///
/// Only display values and the row's opaque handle cross; the handle is the
/// same one the list handed out, so the answers a caller authors name the row
/// they were read from.
fn assessment_form_dto(view: AssessmentFormView, reference_id: String) -> AssessmentFormDto {
    AssessmentFormDto {
        course: view.course().to_owned(),
        reference_id,
        score: view.score(),
        comment: view.suggestion().map(str::to_owned),
        comment_editable: view.suggestion().is_some(),
        teachers: view.teachers().iter().map(assessment_person_dto).collect(),
        assistants: view
            .assistants()
            .iter()
            .map(assessment_person_dto)
            .collect(),
        field_count: u32::try_from(view.field_count()).unwrap_or(u32::MAX),
    }
}

fn assessment_person_dto(person: &AssessmentPersonView) -> AssessmentPersonDto {
    AssessmentPersonDto {
        name: person.name().to_owned(),
        assistant: person.role() == AssessmentPersonRole::Assistant,
        questions: person
            .questions()
            .iter()
            .map(|question| AssessmentQuestionDto {
                text: question.text().to_owned(),
                score: question.score(),
                comment: question.suggestion().map(str::to_owned),
            })
            .collect(),
    }
}

/// Translates one person's bridge answers into the SDK's own answer type.
///
/// A score outside the service's accepted range is refused here rather than
/// becoming a request the service has to reject.
fn person_answers(dto: AssessmentPersonAnswersDto) -> Result<AssessmentPersonAnswers, SdkErrorDto> {
    let questions = dto
        .questions
        .into_iter()
        .map(|question| AssessmentQuestionAnswer::new(question.score, question.comment))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| invalid_input("assessment"))?;
    Ok(AssessmentPersonAnswers::new(questions))
}

/// Flattens one invoice page into bridge-safe rows.  Each row carries only the
/// display amounts and an opaque document reference id; the service's own
/// record identifier never crosses the bridge.
fn invoice_page_result(
    value: ReadResult<InvoicePage>,
    references: &mut HashMap<String, InvoiceRef>,
) -> InvoiceListResultDto {
    let (page, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let records = page
        .records
        .iter()
        .map(|record| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_references.insert(reference_id.clone(), record.reference.clone());
            InvoiceRecordDto {
                business_no: record.business_no.clone(),
                title: record.title.clone(),
                issuer_department: record.issuer_department.clone(),
                payment_item: record.payment_item.clone(),
                invoice_no: record.invoice_no.clone(),
                issued_on: record.issued_on.clone(),
                note: record.note.clone(),
                kind: record.kind.clone(),
                reimbursable: record.reimbursable,
                red_letter: record.red_letter,
                bill_amount_cents: record.bill_amount_cents,
                invoice_amount_cents: record.invoice_amount_cents,
                tax_amount_cents: record.tax_amount_cents,
                reference_id: Some(reference_id),
            }
        })
        .collect();
    *references = next_references;
    InvoiceListResultDto {
        data: InvoiceListDataDto {
            records,
            total: page.total,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one invoice document read into its bounded byte payload.
fn invoice_document_result(value: ReadResult<InvoiceDocument>) -> InvoiceDocumentResultDto {
    let (document, metadata) = value.into_parts();
    InvoiceDocumentResultDto {
        data: InvoiceDocumentDataDto {
            bytes: document.bytes,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one payroll ledger into bridge-safe month sections.
///
/// Amounts are already exact integer cents by the time they reach here, so the
/// bridge carries them without any conversion that could round.
fn bank_payment_ledger_result(value: ReadResult<BankPaymentLedger>) -> BankPaymentLedgerResultDto {
    let (ledger, metadata) = value.into_parts();
    let receipt_count = u32::try_from(ledger.receipt_count()).unwrap_or(u32::MAX);
    let months = ledger
        .months
        .into_iter()
        .map(|month| BankReceiptMonthDto {
            month: month.month,
            receipts: month
                .receipts
                .into_iter()
                .map(|receipt| BankReceiptDto {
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
    BankPaymentLedgerResultDto {
        data: BankPaymentLedgerDataDto {
            months,
            receipt_count,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one graduate-income page into bridge-safe rows.
fn graduate_income_result(value: ReadResult<GraduateIncomePage>) -> GraduateIncomeResultDto {
    let (page, metadata) = value.into_parts();
    let records = page
        .records
        .into_iter()
        .map(|record| GraduateIncomeRecordDto {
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
    GraduateIncomeResultDto {
        data: GraduateIncomeDataDto {
            records,
            total: page.total,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one sports-venue slot list into bridge-safe scalars.
fn sports_resources_result(value: ReadResult<SportsResources>) -> SportsResourcesResultDto {
    let (resources, metadata) = value.into_parts();
    SportsResourcesResultDto {
        data: SportsResourcesDto {
            count: resources.count,
            init: resources.init,
            phone: resources.phone,
            data: resources
                .data
                .into_iter()
                .map(|slot| SportsResourceDto {
                    res_id: slot.res_id,
                    res_hash: slot.res_hash,
                    time_session: slot.time_session,
                    field_name: slot.field_name,
                    overlay_size: slot.overlay_size,
                    can_net_book: slot.can_net_book,
                    cost: slot.cost,
                    book_id: slot.book_id,
                    locked: slot.locked,
                    user_type: slot.user_type,
                    payment_status: slot.payment_status,
                    selector: slot.selector,
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens the reservation list into bridge-safe scalars.
fn sports_records_result(
    value: ReadResult<Vec<SportsReservationRecord>>,
) -> SportsRecordsResultDto {
    let (records, metadata) = value.into_parts();
    SportsRecordsResultDto {
        data: SportsRecordsDataDto {
            records: records
                .into_iter()
                .map(|record| SportsReservationRecordDto {
                    name: record.name,
                    field: record.field,
                    time: record.time,
                    price: record.price,
                    method: record.method,
                    book_timestamp: record.book_timestamp,
                    book_id: record.book_id,
                    pay_id: record.pay_id,
                    selector: record.selector,
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one reserve-catalogue page into bridge-safe rows.
///
/// Every row's `reference_id` is an opaque handle into the search that produced
/// it; the service's own `bookId` never crosses the bridge.  The list is
/// replaced wholesale, so a handle from a superseded search stops resolving.
fn reserves_search_result(
    value: ReadResult<ReservesSearch>,
    references: &mut HashMap<String, ReservesRef>,
) -> ReservesSearchResultDto {
    let (search, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let books = search
        .books
        .iter()
        .map(|book| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_references.insert(reference_id.clone(), book.reference.clone());
            ReservesBookDto {
                title: book.title.clone(),
                image_url: book.image_url.clone(),
                isbn: book.isbn.clone(),
                author: book.author.clone(),
                publisher: book.publisher.clone(),
                reference_id: Some(reference_id),
            }
        })
        .collect();
    *references = next_references;
    ReservesSearchResultDto {
        data: ReservesSearchDataDto {
            books,
            total: search.total,
            page_count: search.page_count,
            page: search.page,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one book's detail page.  Chapter links stay as the service printed
/// them, rewritten onto this module's own mapping origin in Rust.
fn reserves_detail_result(value: ReadResult<ReservesBookDetail>) -> ReservesDetailResultDto {
    let (book, metadata) = value.into_parts();
    ReservesDetailResultDto {
        data: ReservesDetailDataDto {
            title: book.title,
            image_url: book.image_url,
            author: book.author,
            publisher: book.publisher,
            isbn: book.isbn,
            version: book.version,
            volume: book.volume,
            chapters: book
                .chapters
                .into_iter()
                .map(|chapter| ReservesChapterDto {
                    title: chapter.title,
                    url: chapter.url,
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn library_directory_result(
    value: ReadResult<LibraryDirectory>,
    references: &mut HashMap<String, LibraryRef>,
) -> LibraryDirectoryResultDto {
    let (directory, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let libraries = directory
        .libraries()
        .iter()
        .map(|library| {
            let reference_id = library.reference().map(|reference| {
                let reference_id = uuid::Uuid::new_v4().to_string();
                next_references.insert(reference_id.clone(), reference.clone());
                reference_id
            });
            LibraryPlaceDto {
                reference_id,
                name: library.name().to_owned(),
                english_name: library.english_name().map(str::to_owned),
                is_valid: library.is_valid(),
                total_seats: library.total_seats(),
                available_seats: library.available_seats(),
            }
        })
        .collect();
    *references = next_references;
    LibraryDirectoryResultDto {
        data: LibraryDirectoryDto { libraries },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn library_floors_result(
    value: ReadResult<crate::sdk::library::LibraryFloors>,
    references: &mut HashMap<String, FloorRef>,
) -> LibraryFloorsResultDto {
    let (floors, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let items = floors
        .floors()
        .iter()
        .map(|floor| {
            let reference_id = floor.reference().map(|reference| {
                let reference_id = uuid::Uuid::new_v4().to_string();
                next_references.insert(reference_id.clone(), reference.clone());
                reference_id
            });
            LibraryFloorDto {
                reference_id,
                name: floor.name().to_owned(),
                is_valid: floor.is_valid(),
                total_seats: floor.total_seats(),
                available_seats: floor.available_seats(),
            }
        })
        .collect();
    *references = next_references;
    LibraryFloorsResultDto {
        data: LibraryFloorsDto { items },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn library_sections_result(
    value: ReadResult<crate::sdk::library::LibrarySections>,
    references: &mut HashMap<String, SectionRef>,
) -> LibrarySectionsResultDto {
    let (sections, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let items = sections
        .sections()
        .iter()
        .map(|section| {
            let reference_id = section.reference().map(|reference| {
                let reference_id = uuid::Uuid::new_v4().to_string();
                next_references.insert(reference_id.clone(), reference.clone());
                reference_id
            });
            LibrarySectionDto {
                reference_id,
                name: section.name().to_owned(),
                is_valid: section.is_valid(),
                total_seats: section.total_seats(),
                available_seats: section.available_seats(),
            }
        })
        .collect();
    *references = next_references;
    LibrarySectionsResultDto {
        data: LibrarySectionsDto {
            day: sections.day().format("%Y-%m-%d").to_string(),
            items,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn library_time_windows_result(
    value: ReadResult<LibraryTimeWindows>,
    references: &mut HashMap<String, SeatWindowRef>,
) -> LibraryTimeWindowsResultDto {
    let (windows, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let items = windows
        .windows()
        .iter()
        .map(|window| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_references.insert(reference_id.clone(), window.reference().clone());
            LibraryTimeWindowDto {
                reference_id,
                starts_at: window.starts_at().format("%H:%M").to_string(),
                ends_at: window.ends_at().format("%H:%M").to_string(),
            }
        })
        .collect();
    *references = next_references;
    LibraryTimeWindowsResultDto {
        data: LibraryTimeWindowsDto {
            day: windows.day().format("%Y-%m-%d").to_string(),
            items,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn library_availability_result(
    value: ReadResult<LibraryAvailability>,
    references: &mut HashMap<String, LibraryAvailability>,
    seat_reference_ids: &mut HashMap<SeatRef, String>,
) -> LibraryAvailabilityResultDto {
    let (availability, metadata) = value.into_parts();
    let availability_reference_id = uuid::Uuid::new_v4().to_string();
    let mut next_seat_reference_ids = HashMap::new();
    let seats = availability
        .seats()
        .iter()
        .map(|seat| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_seat_reference_ids.insert(seat.reference().clone(), reference_id.clone());
            LibrarySeatDto {
                reference_id,
                name: seat.name().to_owned(),
                is_available: seat.is_available(),
            }
        })
        .collect();
    *seat_reference_ids = next_seat_reference_ids;
    references.clear();
    references.insert(availability_reference_id.clone(), availability.clone());
    LibraryAvailabilityResultDto {
        data: LibraryAvailabilityDto {
            reference_id: availability_reference_id,
            day: availability.day().format("%Y-%m-%d").to_string(),
            seats,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn library_sockets_result(
    value: ReadResult<LibrarySocketAvailability>,
    seat_reference_ids: &HashMap<SeatRef, String>,
) -> Result<LibrarySocketsResultDto, SdkErrorDto> {
    let (sockets, metadata) = value.into_parts();
    let statuses = sockets
        .statuses()
        .iter()
        .map(|status| {
            let reference_id = seat_reference_ids
                .get(status.seat())
                .cloned()
                .ok_or_else(|| context_mismatch("library"))?;
            Ok(LibrarySocketStatusDto {
                seat_reference_id: reference_id,
                state: status.state().into(),
            })
        })
        .collect::<Result<Vec<_>, SdkErrorDto>>()?;
    Ok(LibrarySocketsResultDto {
        data: LibrarySocketsDto { statuses },
        metadata: ReadMetadataDto::from(&metadata),
    })
}

fn classroom_buildings_result(
    value: ReadResult<ClassroomBuildings>,
    references: &mut HashMap<String, BuildingRef>,
) -> ClassroomBuildingsResultDto {
    let (buildings, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let items = buildings
        .buildings()
        .iter()
        .map(|building| {
            let reference_id = building.reference().map(|reference| {
                let reference_id = uuid::Uuid::new_v4().to_string();
                next_references.insert(reference_id.clone(), reference.clone());
                reference_id
            });
            ClassroomBuildingDto {
                reference_id,
                name: building.name().to_owned(),
                default_week: building.default_week().map(ClassroomWeek::get),
            }
        })
        .collect();
    *references = next_references;
    ClassroomBuildingsResultDto {
        data: ClassroomBuildingsDto { items },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn classroom_availability_result(
    value: ReadResult<ClassroomAvailability>,
) -> ClassroomAvailabilityResultDto {
    let (availability, metadata) = value.into_parts();
    let week_dates = availability
        .week_dates()
        .iter()
        .map(|date| date.format("%Y-%m-%d").to_string())
        .collect();
    let rooms = availability
        .rooms()
        .iter()
        .map(|room| ClassroomRoomDto {
            name: room.name().to_owned(),
            slots: room
                .slots()
                .iter()
                .map(|slot| {
                    let (status, class_name) = match slot {
                        ClassroomSlotStatus::Free => (ClassroomSlotStatusDto::Free, None),
                        ClassroomSlotStatus::Occupied => (ClassroomSlotStatusDto::Occupied, None),
                        ClassroomSlotStatus::Exam => (ClassroomSlotStatusDto::Exam, None),
                        ClassroomSlotStatus::Borrowed => (ClassroomSlotStatusDto::Borrowed, None),
                        ClassroomSlotStatus::Disabled => (ClassroomSlotStatusDto::Disabled, None),
                        ClassroomSlotStatus::Unknown { class_name } => {
                            (ClassroomSlotStatusDto::Unknown, Some(class_name.clone()))
                        }
                        _ => (ClassroomSlotStatusDto::Unknown, None),
                    };
                    ClassroomSlotDto {
                        status,
                        unknown_class_name: class_name,
                    }
                })
                .collect(),
        })
        .collect();
    ClassroomAvailabilityResultDto {
        data: ClassroomAvailabilityDto {
            week: availability.week().get(),
            valid_weeks: availability
                .valid_weeks()
                .iter()
                .map(|week| week.get())
                .collect(),
            week_dates,
            rooms,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

const MAX_RETAINED_LEARN_SUB_REFS: usize = 2000;

fn learn_course_catalog_result(
    value: ReadResult<CourseCatalog>,
    references: &mut HashMap<String, CourseRef>,
) -> LearnCourseCatalogResultDto {
    let (catalog, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let courses = catalog
        .courses()
        .iter()
        .map(|course| {
            let reference_id = references
                .iter()
                .find_map(|(existing_id, existing_ref)| {
                    (existing_ref == course.reference()).then(|| existing_id.clone())
                })
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            next_references.insert(reference_id.clone(), course.reference().clone());
            LearnCourseDto {
                reference_id,
                code: course.code().map(str::to_owned),
                title: course.title().to_owned(),
                instructor: course.instructor().map(str::to_owned),
                semester: course.semester().map(str::to_owned),
            }
        })
        .collect();
    *references = next_references;
    LearnCourseCatalogResultDto {
        data: LearnCourseCatalogDto {
            semester: catalog.semester().to_owned(),
            courses,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn retain_valid_learn_sub_references(
    course_references: &HashMap<String, CourseRef>,
    homework_references: &mut HashMap<String, HomeworkRef>,
    file_references: &mut HashMap<String, CourseFileRef>,
) {
    let valid_courses: std::collections::HashSet<(u64, &str)> = course_references
        .values()
        .map(|course| (course.generation(), course.course_id()))
        .collect();
    homework_references
        .retain(|_, hw| valid_courses.contains(&(hw.course_generation(), hw.course_id())));
    file_references
        .retain(|_, file| valid_courses.contains(&(file.course_generation(), file.course_id())));
}

fn learn_announcements_result(
    value: ReadResult<CourseAnnouncements>,
) -> LearnAnnouncementsResultDto {
    let (announcements, metadata) = value.into_parts();
    LearnAnnouncementsResultDto {
        data: LearnAnnouncementsDto {
            items: announcements
                .items()
                .iter()
                .map(|announcement| LearnAnnouncementDto {
                    course_id: announcement.course_id().to_owned(),
                    announcement_id: announcement.announcement_id().to_owned(),
                    title: announcement.title().to_owned(),
                    publisher: announcement.publisher().map(str::to_owned),
                    content: announcement.content().map(str::to_owned),
                    published_at_utc: announcement
                        .published_at()
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    expires_at_utc: announcement
                        .expires_at()
                        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                    read: announcement.is_read(),
                    important: announcement.is_important(),
                    favorited: announcement.is_favorited(),
                    attachment_name: announcement.attachment_name().map(str::to_owned),
                    expired: announcement.is_expired(),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn merge_learn_homework_references(
    references: &mut HashMap<String, HomeworkRef>,
    course: &CourseRef,
    next_references: HashMap<String, HomeworkRef>,
) {
    let course_id = course.course_id();
    let course_generation = course.generation();
    references.retain(|_, hw| {
        hw.course_generation() == course_generation && hw.course_id() != course_id
    });
    if references.len() + next_references.len() > MAX_RETAINED_LEARN_SUB_REFS {
        references.clear();
    }
    references.extend(next_references);
}

fn learn_homework_list_result(
    value: ReadResult<HomeworkList>,
    course: &CourseRef,
    references: &mut HashMap<String, HomeworkRef>,
) -> LearnHomeworkListResultDto {
    let (list, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let items = list
        .items()
        .iter()
        .map(|homework| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_references.insert(reference_id.clone(), homework.reference().clone());
            LearnHomeworkDto {
                reference_id,
                title: homework.title().to_owned(),
                state: homework.state().into(),
                due_at_utc: homework
                    .due_at()
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                late_due_at_utc: homework
                    .late_due_at()
                    .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                submitted_at_utc: homework
                    .submitted_at()
                    .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                graded_at_utc: homework
                    .graded_at()
                    .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                detail_available: homework.detail_available(),
                grade: homework.grade(),
                grade_level: homework.grade_level().map(str::to_owned),
                grade_display: homework.grade_display(),
                grader_name: homework.grader_name().map(str::to_owned),
                grade_content: homework.grade_content().map(str::to_owned),
                is_late_submission: homework.is_late_submission(),
            }
        })
        .collect();
    merge_learn_homework_references(references, course, next_references);
    LearnHomeworkListResultDto {
        data: LearnHomeworkListDto { items },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn learn_homework_detail_result(value: ReadResult<HomeworkDetail>) -> LearnHomeworkDetailResultDto {
    let (detail, metadata) = value.into_parts();
    LearnHomeworkDetailResultDto {
        data: LearnHomeworkDetailDto {
            description: detail.description().map(str::to_owned),
            answer_content: detail.answer_content().map(str::to_owned),
            submitted_content: detail.submitted_content().map(str::to_owned),
            grade: detail.grade(),
            grade_level: detail.grade_level().map(str::to_owned),
            grade_display: detail.grade_display(),
            grader_name: detail.grader_name().map(str::to_owned),
            grade_content: detail.grade_content().map(str::to_owned),
            graded_at_utc: detail
                .graded_at()
                .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
            attachments: detail
                .attachments()
                .iter()
                .map(|attachment| LearnHomeworkAttachmentDto {
                    kind: attachment.kind().into(),
                    name: attachment.name().to_owned(),
                    size: attachment.size().map(str::to_owned),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn learn_homework_grades_result(
    value: ReadResult<HomeworkGradeReport>,
    course: &CourseRef,
    references: &mut HashMap<String, HomeworkRef>,
) -> LearnHomeworkGradeReportResultDto {
    let (report, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let items = report
        .items()
        .iter()
        .map(|homework| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_references.insert(reference_id.clone(), homework.reference().clone());
            LearnHomeworkDto {
                reference_id,
                title: homework.title().to_owned(),
                state: homework.state().into(),
                due_at_utc: homework
                    .due_at()
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                late_due_at_utc: homework
                    .late_due_at()
                    .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                submitted_at_utc: homework
                    .submitted_at()
                    .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                graded_at_utc: homework
                    .graded_at()
                    .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
                detail_available: homework.detail_available(),
                grade: homework.grade(),
                grade_level: homework.grade_level().map(str::to_owned),
                grade_display: homework.grade_display(),
                grader_name: homework.grader_name().map(str::to_owned),
                grade_content: homework.grade_content().map(str::to_owned),
                is_late_submission: homework.is_late_submission(),
            }
        })
        .collect();
    merge_learn_homework_references(references, course, next_references);
    LearnHomeworkGradeReportResultDto {
        data: LearnHomeworkGradeReportDto {
            total_count: report.total_count(),
            graded_count: report.graded_count(),
            numeric_graded_count: report.numeric_graded_count(),
            average_grade: report.average_grade(),
            highest_grade: report.highest_grade(),
            lowest_grade: report.lowest_grade(),
            items,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn learn_course_files_result(
    value: ReadResult<CourseFiles>,
    course: &CourseRef,
    references: &mut HashMap<String, CourseFileRef>,
) -> LearnCourseFilesResultDto {
    let (files, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let items = files
        .items()
        .iter()
        .map(|file| {
            let reference_id = uuid::Uuid::new_v4().to_string();
            next_references.insert(reference_id.clone(), file.reference().clone());
            LearnCourseFileDto {
                reference_id,
                title: file.title().to_owned(),
                suggested_filename: file.suggested_filename().to_owned(),
                description: file.description().map(str::to_owned),
                size_label: file.size_label().map(str::to_owned),
                uploaded_at_label: file.uploaded_at_label().map(str::to_owned),
                file_type: file.file_type().map(str::to_owned),
            }
        })
        .collect();
    let course_id = course.course_id();
    let course_generation = course.generation();
    references.retain(|_, file| {
        file.course_generation() == course_generation && file.course_id() != course_id
    });
    if references.len() + next_references.len() > MAX_RETAINED_LEARN_SUB_REFS {
        references.clear();
    }
    references.extend(next_references);
    LearnCourseFilesResultDto {
        data: LearnCourseFilesDto {
            items,
            coverage: metadata.coverage().into(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn learn_course_file_categories_result(
    value: ReadResult<CourseFileCategories>,
) -> LearnCourseFileCategoriesResultDto {
    let (categories, metadata) = value.into_parts();
    LearnCourseFileCategoriesResultDto {
        data: LearnCourseFileCategoriesDto {
            items: categories
                .items()
                .iter()
                .map(|category| LearnCourseFileCategoryDto {
                    title: category.title().to_owned(),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn learn_course_discussions_result(
    value: ReadResult<CourseDiscussions>,
) -> LearnCourseDiscussionsResultDto {
    let (discussions, metadata) = value.into_parts();
    LearnCourseDiscussionsResultDto {
        data: LearnCourseDiscussionsDto {
            items: discussions
                .items()
                .iter()
                .map(|discussion| LearnCourseDiscussionDto {
                    selector: discussion.selector().to_owned(),
                    title: discussion.title().to_owned(),
                    publisher: discussion.publisher().to_owned(),
                    published_at_label: discussion.published_at_label().to_owned(),
                    last_reply_at_label: discussion.last_reply_at_label().map(str::to_owned),
                    reply_count: discussion.reply_count(),
                })
                .collect(),
            coverage: metadata.coverage().into(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

fn saved_learn_course_file(value: SavedCourseFile) -> SavedLearnCourseFileDto {
    SavedLearnCourseFileDto {
        bytes_written: value.bytes_written(),
    }
}

/// One course returned by the current Learn course directory.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCourseDto {
    pub reference_id: String,
    pub code: Option<String>,
    pub title: String,
    pub instructor: Option<String>,
    pub semester: Option<String>,
}

impl fmt::Debug for LearnCourseDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnCourseDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("code_present", &self.code.is_some())
            .field("title_present", &!self.title.is_empty())
            .field("instructor_present", &self.instructor.is_some())
            .field("semester_present", &self.semester.is_some())
            .finish()
    }
}

/// The verified current course directory.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCourseCatalogDto {
    pub semester: String,
    pub courses: Vec<LearnCourseDto>,
}

impl fmt::Debug for LearnCourseCatalogDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnCourseCatalogDto")
            .field("semester_present", &!self.semester.is_empty())
            .field("course_count", &self.courses.len())
            .finish()
    }
}

/// The current Learn directory with source and freshness metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnCourseCatalogResultDto {
    pub data: LearnCourseCatalogDto,
    pub metadata: ReadMetadataDto,
}

/// One announcement associated with a Learn course.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnAnnouncementDto {
    pub course_id: String,
    pub announcement_id: String,
    pub title: String,
    pub publisher: Option<String>,
    pub content: Option<String>,
    pub published_at_utc: String,
    pub expires_at_utc: Option<String>,
    pub read: Option<bool>,
    pub important: Option<bool>,
    pub favorited: Option<bool>,
    pub attachment_name: Option<String>,
    pub expired: bool,
}

impl fmt::Debug for LearnAnnouncementDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnAnnouncementDto")
            .field("course_id_present", &!self.course_id.is_empty())
            .field("announcement_id_present", &!self.announcement_id.is_empty())
            .field("title_present", &!self.title.is_empty())
            .field("publisher_present", &self.publisher.is_some())
            .field("content_present", &self.content.is_some())
            .field("published_at_utc", &self.published_at_utc)
            .field("expires_at_present", &self.expires_at_utc.is_some())
            .field("read", &self.read)
            .field("important", &self.important)
            .field("favorited", &self.favorited)
            .field("attachment_name_present", &self.attachment_name.is_some())
            .field("expired", &self.expired)
            .finish()
    }
}

/// Active and expired announcements from one course read.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnAnnouncementsDto {
    pub items: Vec<LearnAnnouncementDto>,
}

impl fmt::Debug for LearnAnnouncementsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnAnnouncementsDto")
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// Course announcements and their cache metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnAnnouncementsResultDto {
    pub data: LearnAnnouncementsDto,
    pub metadata: ReadMetadataDto,
}

/// The normalized state of one Learn assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnHomeworkStateDto {
    Pending,
    Submitted,
    Graded,
    Unknown,
}

impl From<HomeworkState> for LearnHomeworkStateDto {
    fn from(value: HomeworkState) -> Self {
        match value {
            HomeworkState::Pending => Self::Pending,
            HomeworkState::Submitted => Self::Submitted,
            HomeworkState::Graded => Self::Graded,
            _ => Self::Unknown,
        }
    }
}

/// One assignment in a complete Learn homework response.
#[derive(Clone, PartialEq)]
pub struct LearnHomeworkDto {
    pub reference_id: String,
    pub title: String,
    pub state: LearnHomeworkStateDto,
    pub due_at_utc: String,
    pub late_due_at_utc: Option<String>,
    pub submitted_at_utc: Option<String>,
    pub graded_at_utc: Option<String>,
    pub detail_available: bool,
    pub grade: Option<f64>,
    pub grade_level: Option<String>,
    pub grade_display: Option<String>,
    pub grader_name: Option<String>,
    pub grade_content: Option<String>,
    pub is_late_submission: bool,
}

impl fmt::Debug for LearnHomeworkDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnHomeworkDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("title_present", &!self.title.is_empty())
            .field("state", &self.state)
            .field("due_at_utc", &self.due_at_utc)
            .field("late_due_at_present", &self.late_due_at_utc.is_some())
            .field("submitted_at_present", &self.submitted_at_utc.is_some())
            .field("graded_at_present", &self.graded_at_utc.is_some())
            .field("detail_available", &self.detail_available)
            .finish()
    }
}

/// One complete live homework list for a selected course.
#[derive(Clone, PartialEq)]
pub struct LearnHomeworkListDto {
    pub items: Vec<LearnHomeworkDto>,
}

impl fmt::Debug for LearnHomeworkListDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnHomeworkListDto")
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// A complete homework list and its provenance metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct LearnHomeworkListResultDto {
    pub data: LearnHomeworkListDto,
    pub metadata: ReadMetadataDto,
}

/// A type of attachment associated with a homework detail section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnHomeworkAttachmentKindDto {
    Assignment,
    Answer,
    Submitted,
    Grade,
    Unknown,
}

impl From<HomeworkAttachmentKind> for LearnHomeworkAttachmentKindDto {
    fn from(value: HomeworkAttachmentKind) -> Self {
        match value {
            HomeworkAttachmentKind::Assignment => Self::Assignment,
            HomeworkAttachmentKind::Answer => Self::Answer,
            HomeworkAttachmentKind::Submitted => Self::Submitted,
            HomeworkAttachmentKind::Grade => Self::Grade,
            _ => Self::Unknown,
        }
    }
}

/// Read-only attachment metadata without a download URL.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnHomeworkAttachmentDto {
    pub kind: LearnHomeworkAttachmentKindDto,
    pub name: String,
    pub size: Option<String>,
}

impl fmt::Debug for LearnHomeworkAttachmentDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnHomeworkAttachmentDto")
            .field("kind", &self.kind)
            .field("name_present", &!self.name.is_empty())
            .field("size_present", &self.size.is_some())
            .finish()
    }
}

/// Read-only assignment body, grading info, and attachment metadata.
#[derive(Clone, PartialEq)]
pub struct LearnHomeworkDetailDto {
    pub description: Option<String>,
    pub answer_content: Option<String>,
    pub submitted_content: Option<String>,
    pub grade: Option<f64>,
    pub grade_level: Option<String>,
    pub grade_display: Option<String>,
    pub grader_name: Option<String>,
    pub grade_content: Option<String>,
    pub graded_at_utc: Option<String>,
    pub attachments: Vec<LearnHomeworkAttachmentDto>,
}

/// Course-level homework grade summary and itemized assignments.
#[derive(Clone, PartialEq)]
pub struct LearnHomeworkGradeReportDto {
    pub total_count: u32,
    pub graded_count: u32,
    pub numeric_graded_count: u32,
    pub average_grade: Option<f64>,
    pub highest_grade: Option<f64>,
    pub lowest_grade: Option<f64>,
    pub items: Vec<LearnHomeworkDto>,
}

impl fmt::Debug for LearnHomeworkGradeReportDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnHomeworkGradeReportDto")
            .field("total_count", &self.total_count)
            .field("graded_count", &self.graded_count)
            .field("numeric_graded_count", &self.numeric_graded_count)
            .field("average_grade", &self.average_grade)
            .finish()
    }
}

/// Homework grade summary and provenance metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct LearnHomeworkGradeReportResultDto {
    pub data: LearnHomeworkGradeReportDto,
    pub metadata: ReadMetadataDto,
}

impl fmt::Debug for LearnHomeworkDetailDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnHomeworkDetailDto")
            .field("description_present", &self.description.is_some())
            .field("answer_content_present", &self.answer_content.is_some())
            .field(
                "submitted_content_present",
                &self.submitted_content.is_some(),
            )
            .field("attachment_count", &self.attachments.len())
            .finish()
    }
}

/// Homework detail and its live-source metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct LearnHomeworkDetailResultDto {
    pub data: LearnHomeworkDetailDto,
    pub metadata: ReadMetadataDto,
}

/// One file from a bounded Learn course-file read.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCourseFileDto {
    pub reference_id: String,
    pub title: String,
    pub suggested_filename: String,
    pub description: Option<String>,
    pub size_label: Option<String>,
    pub uploaded_at_label: Option<String>,
    pub file_type: Option<String>,
}

impl fmt::Debug for LearnCourseFileDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnCourseFileDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("title_present", &!self.title.is_empty())
            .field(
                "suggested_filename_present",
                &!self.suggested_filename.is_empty(),
            )
            .field("description_present", &self.description.is_some())
            .field("size_present", &self.size_label.is_some())
            .field("uploaded_at_present", &self.uploaded_at_label.is_some())
            .field("file_type_present", &self.file_type.is_some())
            .finish()
    }
}

/// One verified course-file list and its completeness state.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCourseFilesDto {
    pub items: Vec<LearnCourseFileDto>,
    pub coverage: ReadCoverageDto,
}

impl fmt::Debug for LearnCourseFilesDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnCourseFilesDto")
            .field("item_count", &self.items.len())
            .field("coverage", &self.coverage)
            .finish()
    }
}

/// Course files with provenance and completeness metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnCourseFilesResultDto {
    pub data: LearnCourseFilesDto,
    pub metadata: ReadMetadataDto,
}

/// One category label from the Learn course files page.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCourseFileCategoryDto {
    pub title: String,
}

impl fmt::Debug for LearnCourseFileCategoryDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnCourseFileCategoryDto")
            .field("title_present", &!self.title.is_empty())
            .finish()
    }
}

/// Course file category labels from one live read.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCourseFileCategoriesDto {
    pub items: Vec<LearnCourseFileCategoryDto>,
}

impl fmt::Debug for LearnCourseFileCategoriesDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnCourseFileCategoriesDto")
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// Course file categories and live-source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnCourseFileCategoriesResultDto {
    pub data: LearnCourseFileCategoriesDto,
    pub metadata: ReadMetadataDto,
}

/// One topic from the live course discussion list.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCourseDiscussionDto {
    pub selector: String,
    pub title: String,
    pub publisher: String,
    pub published_at_label: String,
    pub last_reply_at_label: Option<String>,
    pub reply_count: u32,
}

/// One reply inside a Learn course discussion thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnDiscussionReplyDto {
    pub selector: String,
    pub floor: Option<u32>,
    pub author_name: String,
    pub published_at: String,
    pub content: String,
}

/// Full detail and replies for one Learn course discussion topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnDiscussionDetailDto {
    pub course_id: String,
    pub selector: String,
    pub title: String,
    pub board_name: Option<String>,
    pub author_name: String,
    pub published_at: String,
    pub content: String,
    pub reply_count: u32,
    pub view_count: u32,
    pub replies: Vec<LearnDiscussionReplyDto>,
}

/// Authenticated Yuketang user info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YuketangUserInfoDto {
    pub user_id: u64,
    pub name: String,
    pub school_number: Option<String>,
    pub school_name: Option<String>,
    pub avatar_url: Option<String>,
    pub email: Option<String>,
}

/// Started Yuketang WeChat / app QR code login session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YuketangQrLoginSessionDto {
    pub qr_content: String,
    pub qr_image: Option<String>,
    pub token: String,
    pub expires_at: Option<String>,
}

/// Result of one Yuketang QR login poll request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YuketangQrLoginPollDto {
    /// `"pending"`, `"authenticated"`, `"totp_required"`, or `"expired"`.
    pub status: String,
    pub user_id: Option<u64>,
    pub has_session_cookie: bool,
    pub totp_flow: Option<String>,
    pub totp_token: Option<String>,
    pub message: Option<String>,
}

/// Current Yuketang authentication state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YuketangLoginStatusDto {
    pub authenticated: bool,
    pub has_session_cookie: bool,
    pub user: Option<YuketangUserInfoDto>,
}

impl fmt::Debug for LearnCourseDiscussionDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnCourseDiscussionDto")
            .field("title_present", &!self.title.is_empty())
            .field("publisher_present", &!self.publisher.is_empty())
            .field("published_at_present", &!self.published_at_label.is_empty())
            .field("last_reply_at_present", &self.last_reply_at_label.is_some())
            .field("reply_count", &self.reply_count)
            .finish()
    }
}

/// A course discussion list with explicit completeness.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnCourseDiscussionsDto {
    pub items: Vec<LearnCourseDiscussionDto>,
    pub coverage: ReadCoverageDto,
}

impl fmt::Debug for LearnCourseDiscussionsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnCourseDiscussionsDto")
            .field("item_count", &self.items.len())
            .field("coverage", &self.coverage)
            .finish()
    }
}

/// Course discussions and their live-source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnCourseDiscussionsResultDto {
    pub data: LearnCourseDiscussionsDto,
    pub metadata: ReadMetadataDto,
}

/// Confirmation for a safely saved Learn course file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedLearnCourseFileDto {
    pub bytes_written: u64,
}

/// Target-specific interaction requested by the campus-card service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampusCardInteractionDto {
    PasswordRequired,
}

impl From<CampusCardInteraction> for CampusCardInteractionDto {
    fn from(_: CampusCardInteraction) -> Self {
        Self::PasswordRequired
    }
}

/// Fixed campus-card ledger filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampusCardTransactionTypeDto {
    Any,
    Consumption,
    Recharge,
    Subsidy,
    Unknown,
}

impl From<CampusCardTransactionType> for CampusCardTransactionTypeDto {
    fn from(value: CampusCardTransactionType) -> Self {
        match value {
            CampusCardTransactionType::Any => Self::Any,
            CampusCardTransactionType::Consumption => Self::Consumption,
            CampusCardTransactionType::Recharge => Self::Recharge,
            CampusCardTransactionType::Subsidy => Self::Subsidy,
            _ => Self::Unknown,
        }
    }
}

impl TryFrom<CampusCardTransactionTypeDto> for CampusCardTransactionType {
    type Error = SdkErrorDto;

    fn try_from(value: CampusCardTransactionTypeDto) -> Result<Self, Self::Error> {
        match value {
            CampusCardTransactionTypeDto::Any => Ok(Self::Any),
            CampusCardTransactionTypeDto::Consumption => Ok(Self::Consumption),
            CampusCardTransactionTypeDto::Recharge => Ok(Self::Recharge),
            CampusCardTransactionTypeDto::Subsidy => Ok(Self::Subsidy),
            CampusCardTransactionTypeDto::Unknown => Err(invalid_input("campus_card")),
        }
    }
}

/// Validated campus-card account display values. Debug omits personal fields.
#[derive(Clone, PartialEq, Eq)]
pub struct CampusCardAccountDto {
    pub display_name: String,
    pub display_name_latin: Option<String>,
    pub department_name: String,
    pub department_name_latin: Option<String>,
    pub department_id: i64,
    pub gender: Option<String>,
    pub effective_at: String,
    pub valid_until: String,
    pub balance_cents: i64,
    pub card_status: String,
    pub last_transaction_at: String,
    pub daily_limit_cents: i64,
    pub one_time_limit_cents: i64,
}

impl fmt::Debug for CampusCardAccountDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampusCardAccountDto")
            .field("display_name_present", &!self.display_name.is_empty())
            .field("department_name_present", &!self.department_name.is_empty())
            .field("has_balance", &true)
            .field("card_status_present", &!self.card_status.is_empty())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampusCardAccountResultDto {
    pub data: CampusCardAccountDto,
    pub metadata: ReadMetadataDto,
}

/// One validated campus-card ledger row without an upstream transaction ID.
#[derive(Clone, PartialEq, Eq)]
pub struct CampusCardTransactionDto {
    pub summary: String,
    pub occurred_at: String,
    pub post_balance_cents: i64,
    pub amount_cents: i64,
    pub merchant_address: String,
    pub merchant_name: Option<String>,
    pub transaction_name: String,
}

impl fmt::Debug for CampusCardTransactionDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampusCardTransactionDto")
            .field("summary_present", &!self.summary.is_empty())
            .field("timestamp_present", &!self.occurred_at.is_empty())
            .field("amount_present", &true)
            .field("merchant_present", &self.merchant_name.is_some())
            .finish()
    }
}

/// A complete transaction range and all its validated rows.
#[derive(Clone, PartialEq, Eq)]
pub struct CampusCardTransactionsDto {
    pub start_date: String,
    pub end_date: String,
    pub transaction_type: CampusCardTransactionTypeDto,
    pub items: Vec<CampusCardTransactionDto>,
}

impl fmt::Debug for CampusCardTransactionsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampusCardTransactionsDto")
            .field("start_date", &self.start_date)
            .field("end_date", &self.end_date)
            .field("transaction_type", &self.transaction_type)
            .field("item_count", &self.items.len())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampusCardTransactionsResultDto {
    pub data: CampusCardTransactionsDto,
    pub metadata: ReadMetadataDto,
}

/// Numeric remainder and source time label. The service has not established a unit.
#[derive(Clone, PartialEq)]
pub struct ElectricityRemainderDto {
    pub value: f64,
    pub update_time: String,
}

impl fmt::Debug for ElectricityRemainderDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ElectricityRemainderDto")
            .field("value_present", &true)
            .field("update_time_present", &!self.update_time.is_empty())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ElectricityRemainderResultDto {
    pub data: ElectricityRemainderDto,
    pub metadata: ReadMetadataDto,
}

#[derive(Clone, PartialEq)]
pub struct ElectricityPaymentRecordDto {
    pub occurred_at: String,
    pub amount: f64,
    pub status: String,
}

impl fmt::Debug for ElectricityPaymentRecordDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ElectricityPaymentRecordDto")
            .field("occurred_at_present", &!self.occurred_at.is_empty())
            .field("amount_present", &true)
            .field("status_present", &!self.status.is_empty())
            .finish()
    }
}

#[derive(Clone, PartialEq)]
pub struct ElectricityPaymentHistoryDto {
    pub empty: bool,
    pub records: Vec<ElectricityPaymentRecordDto>,
}

impl fmt::Debug for ElectricityPaymentHistoryDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ElectricityPaymentHistoryDto")
            .field("empty", &self.empty)
            .field("record_count", &self.records.len())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ElectricityPaymentHistoryResultDto {
    pub data: ElectricityPaymentHistoryDto,
    pub metadata: ReadMetadataDto,
}

/// One physical-education test item, keyed by its stable English name.
#[derive(Clone, PartialEq)]
pub struct PhysicalExamItemDto {
    pub key: String,
    pub measurement: Option<String>,
    pub score: Option<String>,
}

impl fmt::Debug for PhysicalExamItemDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PhysicalExamItemDto")
            .field("key", &self.key)
            .field("has_measurement", &self.measurement.is_some())
            .field("has_score", &self.score.is_some())
            .finish()
    }
}

/// The equipment-free measurements the service reports alongside the items.
#[derive(Clone, PartialEq)]
pub struct PhysicalExamDataDto {
    pub no_result: bool,
    pub exemption: Option<String>,
    pub exemption_reason: Option<String>,
    pub total: Option<String>,
    pub standard_score: Option<String>,
    pub bonus_score: Option<String>,
    pub long_run_bonus_score: Option<String>,
    pub height: Option<String>,
    pub weight: Option<String>,
    pub physical_education_grade: Option<String>,
    /// A local recomputation, never the service's own score.  The label below
    /// is required next to it wherever it is shown.
    pub reference_total: Option<f64>,
    pub reference_total_label: String,
    pub items: Vec<PhysicalExamItemDto>,
}

impl fmt::Debug for PhysicalExamDataDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PhysicalExamDataDto")
            .field("no_result", &self.no_result)
            .field("has_exemption", &self.exemption.is_some())
            .field("has_total", &self.total.is_some())
            .field("has_standard_score", &self.standard_score.is_some())
            .field("has_reference_total", &self.reference_total.is_some())
            .field("item_count", &self.items.len())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PhysicalExamResultDto {
    pub data: PhysicalExamDataDto,
    pub metadata: ReadMetadataDto,
}

/// One sports-venue slot as the bridge reports it.
///
/// `res_hash` and `book_id` are single-purpose booking tokens, so neither
/// appears in the `Debug` form; the bridge carries them only so a caller can
/// name a slot back, never so it can address the service with them.
#[derive(Clone, PartialEq)]
pub struct SportsResourceDto {
    pub res_id: String,
    pub res_hash: String,
    pub time_session: String,
    pub field_name: String,
    pub overlay_size: Option<u32>,
    pub can_net_book: bool,
    /// The service's own cost token, preserved verbatim.  The observed
    /// evidence does not establish a unit for it, so it is not converted into
    /// a currency amount.
    pub cost: Option<String>,
    pub book_id: Option<String>,
    pub locked: Option<bool>,
    pub user_type: Option<String>,
    pub payment_status: Option<bool>,
    /// The opaque handle that names this slot back to the venue when booking it.
    ///
    /// It is `None` exactly when the venue does not offer the slot for online
    /// booking or did not give it a booking hash, so a `null` here is the
    /// venue's own statement that the slot cannot be ordered rather than a read
    /// failure.  Handing it to `sports_make_order` is the only way to book;
    /// [`Self::res_hash`] must never be sent anywhere.
    pub selector: Option<String>,
}

impl fmt::Debug for SportsResourceDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsResourceDto")
            .field("res_id", &self.res_id)
            .field("time_session", &self.time_session)
            .field("field_name", &self.field_name)
            .field("overlay_size", &self.overlay_size)
            .field("can_net_book", &self.can_net_book)
            .field("cost", &self.cost)
            .field("has_res_hash", &!self.res_hash.is_empty())
            .field("has_book_id", &self.book_id.is_some())
            .field("locked", &self.locked)
            .field("user_type", &self.user_type)
            .field("payment_status", &self.payment_status)
            .field("bookable", &self.selector.is_some())
            .finish()
    }
}

/// One venue's slot list for one date.
#[derive(Clone, PartialEq)]
pub struct SportsResourcesDto {
    pub count: u32,
    pub init: u32,
    /// Present only when the account has configured a number.  It is personal
    /// data, so the `Debug` form prints only whether it is there.
    pub phone: Option<String>,
    pub data: Vec<SportsResourceDto>,
}

impl fmt::Debug for SportsResourcesDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsResourcesDto")
            .field("count", &self.count)
            .field("init", &self.init)
            .field("phone_present", &self.phone.is_some())
            .field("slot_count", &self.data.len())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SportsResourcesResultDto {
    pub data: SportsResourcesDto,
    pub metadata: ReadMetadataDto,
}

/// One reservation row as the bridge reports it.
#[derive(Clone, PartialEq)]
pub struct SportsReservationRecordDto {
    pub name: String,
    pub field: String,
    pub time: String,
    pub price: String,
    pub method: String,
    pub book_timestamp: Option<i64>,
    pub book_id: Option<String>,
    pub pay_id: Option<String>,
    /// The opaque handle that names this reservation back to the venue when
    /// withdrawing it.
    ///
    /// It is `None` exactly when the venue printed the row without a
    /// cancellation control, so a `null` here is the venue's own statement that
    /// this reservation can no longer be withdrawn rather than a read failure.
    pub selector: Option<String>,
}

impl fmt::Debug for SportsReservationRecordDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsReservationRecordDto")
            .field("name", &self.name)
            .field("field", &self.field)
            .field("time", &self.time)
            .field("price", &self.price)
            .field("method", &self.method)
            .field("book_timestamp", &self.book_timestamp)
            .field("has_book_id", &self.book_id.is_some())
            .field("has_pay_id", &self.pay_id.is_some())
            .field("withdrawable", &self.selector.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SportsRecordsDataDto {
    pub records: Vec<SportsReservationRecordDto>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SportsRecordsResultDto {
    pub data: SportsRecordsDataDto,
    pub metadata: ReadMetadataDto,
}

/// One slot handle held by this Client.
///
/// It carries the Runtime's own opaque selector for one row of the latest slot
/// read.  The venue's booking hash, the venue and item identifiers and the date
/// stay inside Rust: this value exists only so the handle can be handed back to
/// the Runtime, which is the only place the selector means anything.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SportsSlotRef {
    selector: String,
}

impl SportsSlotRef {
    pub(crate) fn new(selector: String) -> Self {
        Self { selector }
    }

    pub(crate) fn selector(&self) -> &str {
        &self.selector
    }
}

impl fmt::Debug for SportsSlotRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The selector is an unguessable handle to a bookable slot, so it is
        // treated as a secret: only its presence is reported.
        formatter
            .debug_struct("SportsSlotRef")
            .field("selector_len", &self.selector.len())
            .finish()
    }
}

/// One reservation handle held by this Client.
///
/// As with [`SportsSlotRef`], the value is the Runtime's own opaque selector and
/// the venue's booking identifier never leaves Rust.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SportsReservationRef {
    selector: String,
}

impl SportsReservationRef {
    pub(crate) fn new(selector: String) -> Self {
        Self { selector }
    }

    pub(crate) fn selector(&self) -> &str {
        &self.selector
    }
}

impl fmt::Debug for SportsReservationRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SportsReservationRef")
            .field("selector_len", &self.selector.len())
            .finish()
    }
}

/// One catalogue record as the bridge reports it.
///
/// The service's own `bookId` is not a field: `reference_id` is an opaque
/// handle into the search this row came from.
#[derive(Clone, PartialEq)]
pub struct ReservesBookDto {
    pub title: String,
    /// The cover image address, already rewritten onto this module's mapping
    /// origin.  It is a link, never a fetched payload.
    pub image_url: String,
    pub isbn: String,
    pub author: String,
    pub publisher: String,
    pub reference_id: Option<String>,
}

impl fmt::Debug for ReservesBookDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReservesBookDto")
            .field("reference_present", &self.reference_id.is_some())
            .field("title", &self.title)
            .field("has_image_url", &!self.image_url.is_empty())
            .field("isbn_present", &!self.isbn.is_empty())
            .field("author_present", &!self.author.is_empty())
            .field("publisher_present", &!self.publisher.is_empty())
            .finish()
    }
}

/// One validated catalogue page.
///
/// `total: 0` with no rows is the page's own "nothing matched" answer, and only
/// a page that carried its counter produces it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReservesSearchDataDto {
    pub books: Vec<ReservesBookDto>,
    pub total: u64,
    pub page_count: u64,
    pub page: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReservesSearchResultDto {
    pub data: ReservesSearchDataDto,
    pub metadata: ReadMetadataDto,
}

/// One chapter link on a book's detail page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservesChapterDto {
    pub title: String,
    pub url: String,
}

/// One book's bibliographic detail.
#[derive(Debug, Clone, PartialEq)]
pub struct ReservesDetailDataDto {
    pub title: String,
    pub image_url: String,
    pub author: String,
    pub publisher: String,
    pub isbn: String,
    pub version: String,
    pub volume: String,
    pub chapters: Vec<ReservesChapterDto>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReservesDetailResultDto {
    pub data: ReservesDetailDataDto,
    pub metadata: ReadMetadataDto,
}

/// One reservable study room as the bridge reports it.
///
/// The device identifier is the service's own and is printed on the room's page,
/// so it is not a secret; it is carried as a plain number because it is the only
/// handle a caller has for a room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomDto {
    pub device_id: u64,
    pub name: String,
    /// The shortest reservation the service accepts for this room, in minutes.
    pub min_reserve_minutes: u64,
}

/// One group of reservable rooms, with the rooms themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomKindDto {
    pub kind_id: u64,
    pub kind_name: String,
    pub rooms: Vec<LibraryRoomDto>,
}

/// One validated study-room catalogue.
///
/// An empty `kinds` list is only ever the service's own answer that nothing is
/// currently reservable; a response that did not carry the service's envelope is
/// an error, never an empty catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomCatalogDataDto {
    pub kinds: Vec<LibraryRoomKindDto>,
    /// The number of reservable rooms across every kind.
    pub room_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomCatalogResultDto {
    pub data: LibraryRoomCatalogDataDto,
    pub metadata: ReadMetadataDto,
}

/// One participant of a reservation, by printed name only.
///
/// The service also sends each participant's campus account name.  It is
/// deliberately not a field here, so it cannot reach a bridge DTO.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryRoomMemberDto {
    pub name: String,
}

impl fmt::Debug for LibraryRoomMemberDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryRoomMemberDto")
            .field("name_present", &!self.name.is_empty())
            .finish()
    }
}

/// One reservation held by the account.
///
/// The service's own cancellation handle is not a field: no cancellation is
/// reachable through this bridge, so a caller has nothing to do with it.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryRoomRecordDto {
    pub name: String,
    pub device_name: String,
    pub kind_name: String,
    pub date: String,
    pub begin_time: String,
    pub end_time: String,
    pub members: Vec<LibraryRoomMemberDto>,
    pub uuid: Option<String>,
    pub resv_id: Option<u64>,
    pub status: Option<i64>,
}

/// CAB study-room account profile returned by `GET /ic-web/auth/userInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomAccountInfoDto {
    pub acc_no: u64,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub has_email: bool,
    pub has_phone: bool,
}

/// One occupied reservation slot returned by `GET /ic-web/reserve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomSlotDto {
    pub begin_time: String,
    pub end_time: String,
    pub status: Option<i64>,
    pub title: Option<String>,
}

/// Real-time room availability and rules returned by `GET /ic-web/reserve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomAvailabilityDto {
    pub device_id: u64,
    pub device_name: String,
    pub kind_id: Option<u64>,
    pub kind_name: Option<String>,
    pub min_users: Option<u32>,
    pub max_users: Option<u32>,
    pub open_start: Option<String>,
    pub open_end: Option<String>,
    pub min_reserve_minutes: Option<u64>,
    pub max_reserve_minutes: Option<u64>,
    pub reservations: Vec<LibraryRoomSlotDto>,
}

/// One member candidate returned by `GET /ic-web/account/getMembers`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomMemberCandidateDto {
    pub acc_no: u64,
    pub name: String,
    pub disabled: bool,
}

impl fmt::Debug for LibraryRoomRecordDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryRoomRecordDto")
            .field("name_present", &!self.name.is_empty())
            .field("device_name_present", &!self.device_name.is_empty())
            .field("kind_name_present", &!self.kind_name.is_empty())
            .field("date_present", &!self.date.is_empty())
            .field("begin_time_present", &!self.begin_time.is_empty())
            .field("end_time_present", &!self.end_time.is_empty())
            .field("member_count", &self.members.len())
            .finish()
    }
}

/// One validated list of the account's own reservations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomRecordsDataDto {
    pub records: Vec<LibraryRoomRecordDto>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomRecordsResultDto {
    pub data: LibraryRoomRecordsDataDto,
    pub metadata: ReadMetadataDto,
}

/// Flattens one study-room catalogue.
///
/// The list is live on every call, so nothing is cached here; the service's own
/// envelope and its message text never cross the bridge.
fn library_room_catalog_result(
    value: ReadResult<LibraryRoomCatalog>,
) -> LibraryRoomCatalogResultDto {
    let (catalog, metadata) = value.into_parts();
    let room_count = u32::try_from(catalog.room_count()).unwrap_or(u32::MAX);
    LibraryRoomCatalogResultDto {
        data: LibraryRoomCatalogDataDto {
            kinds: catalog
                .kinds
                .into_iter()
                .map(|kind| LibraryRoomKindDto {
                    kind_id: kind.kind_id,
                    kind_name: kind.kind_name,
                    rooms: kind
                        .rooms
                        .into_iter()
                        .map(|room| LibraryRoomDto {
                            device_id: room.device_id,
                            name: room.name,
                            min_reserve_minutes: room.min_reserve_minutes,
                        })
                        .collect(),
                })
                .collect(),
            room_count,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Flattens one reservation list.
///
/// Times are carried exactly as the service wrote them: it supplies no zone, so
/// none is invented here.
fn library_room_records_result(
    value: ReadResult<Vec<LibraryRoomRecord>>,
) -> LibraryRoomRecordsResultDto {
    let (records, metadata) = value.into_parts();
    LibraryRoomRecordsResultDto {
        data: LibraryRoomRecordsDataDto {
            records: records
                .into_iter()
                .map(|record| LibraryRoomRecordDto {
                    name: record.name,
                    device_name: record.device_name,
                    kind_name: record.kind_name,
                    date: record.date,
                    begin_time: record.begin_time,
                    end_time: record.end_time,
                    members: record
                        .members
                        .into_iter()
                        .map(|member| LibraryRoomMemberDto { name: member.name })
                        .collect(),
                    uuid: record.uuid,
                    resv_id: record.resv_id,
                    status: record.status,
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One course result looked up by course number.
///
/// The account's student id the service's query also needs is never a field
/// here: it is derived inside Rust from the proven identity.  `name` and
/// `grade` are personal academic data, so the `Debug` form prints only their
/// presence and shape.
#[derive(Clone, PartialEq)]
pub struct CourseScoreDto {
    pub name: String,
    pub credit: Option<f64>,
    pub grade: String,
    /// True when the service reported no result at all for this course.
    pub empty: bool,
}

impl fmt::Debug for CourseScoreDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseScoreDto")
            .field("name_present", &!self.name.is_empty())
            .field("credit", &self.credit)
            .field("grade_present", &!self.grade.is_empty())
            .field("empty", &self.empty)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CourseScoreResultDto {
    pub data: CourseScoreDto,
    pub metadata: ReadMetadataDto,
}

/// One completed course row.  `point` and `grade` are absent for courses that
/// cannot carry a grade point or that are not finished yet.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgramCourseDto {
    pub course_id: String,
    pub name: String,
    pub credit: f64,
    pub point: Option<f64>,
    pub grade: Option<String>,
    pub state: String,
}

/// One course-attribute group with its own credit and course-count targets.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgramCourseSetDto {
    pub name: String,
    pub kind: String,
    pub required_credit: Option<f64>,
    pub completed_credit: Option<f64>,
    pub required_course_count: Option<u32>,
    pub completed_course_count: Option<u32>,
    pub full_completed: bool,
    pub courses: Vec<ProgramCourseDto>,
}

/// The plan-wide completion summary.  Course sets repeat the plan's own totals
/// at the group level, so a caller never has to re-derive them.
#[derive(Clone, PartialEq)]
pub struct ProgramCompletionDataDto {
    pub completed_credit: f64,
    pub compulsory_credit: f64,
    pub restricted_credit: f64,
    pub elective_credit: f64,
    pub duplicated_courses: Vec<String>,
    pub excluded_credit: Option<f64>,
    pub course_sets: Vec<ProgramCourseSetDto>,
}

impl fmt::Debug for ProgramCompletionDataDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let total_courses: usize = self.course_sets.iter().map(|set| set.courses.len()).sum();
        formatter
            .debug_struct("ProgramCompletionDataDto")
            .field("completed_credit", &self.completed_credit)
            .field("course_set_count", &self.course_sets.len())
            .field("course_count", &total_courses)
            .field("duplicated_count", &self.duplicated_courses.len())
            .field("has_excluded_credit", &self.excluded_credit.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProgramCompletionResultDto {
    pub data: ProgramCompletionDataDto,
    pub metadata: ReadMetadataDto,
}

/// One questionnaire row.  `reference_id` addresses the form inside the Rust
/// session that produced this list; it is not a service route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssessmentListItemDto {
    pub name: String,
    pub evaluated: bool,
    pub reference_id: String,
}

/// The questionnaires the account may currently fill in.
#[derive(Clone, PartialEq)]
pub struct AssessmentListDataDto {
    pub items: Vec<AssessmentListItemDto>,
}

impl fmt::Debug for AssessmentListDataDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let evaluated = self.items.iter().filter(|item| item.evaluated).count();
        formatter
            .debug_struct("AssessmentListDataDto")
            .field("item_count", &self.items.len())
            .field("evaluated_count", &evaluated)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentListResultDto {
    pub data: AssessmentListDataDto,
    pub metadata: ReadMetadataDto,
}

/// One questionnaire's questions and current answers, as an editor sees them.
///
/// It is a display copy: the service's submission state is not part of it, and
/// nothing here can be posted back.  The `reference_index` is the row the
/// answers must name again when they are submitted.
#[derive(Clone, PartialEq)]
pub struct AssessmentFormDto {
    pub course: String,
    /// The opaque row handle these answers must name again when submitted.
    pub reference_id: String,
    /// The overall score the service currently holds.
    pub score: u32,
    /// The overall comment the service currently holds, when it rendered one.
    pub comment: Option<String>,
    /// Whether the service rendered an overall comment field at all.
    pub comment_editable: bool,
    pub teachers: Vec<AssessmentPersonDto>,
    pub assistants: Vec<AssessmentPersonDto>,
    /// The number of name/value pairs a submission of this questionnaire will
    /// carry.  It is a shape check for the caller, not a body.
    pub field_count: u32,
}

impl fmt::Debug for AssessmentFormDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let questions = self
            .teachers
            .iter()
            .chain(self.assistants.iter())
            .map(|person| person.questions.len())
            .sum::<usize>();
        formatter
            .debug_struct("AssessmentFormDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("teacher_count", &self.teachers.len())
            .field("assistant_count", &self.assistants.len())
            .field("question_count", &questions)
            .field("comment_editable", &self.comment_editable)
            .finish()
    }
}

/// One person of one questionnaire.
#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentPersonDto {
    pub name: String,
    /// `true` for a teaching assistant, `false` for a teacher.
    pub assistant: bool,
    pub questions: Vec<AssessmentQuestionDto>,
}

/// One question and the answer the service currently holds for it.
#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentQuestionDto {
    pub text: String,
    pub score: u32,
    /// The comment the service currently holds, or `None` when this question
    /// rendered no comment field.
    pub comment: Option<String>,
}

/// One caller-supplied answer for one question.
///
/// A `None` comment leaves the value the service already holds; an empty
/// string clears it.
#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentQuestionAnswerDto {
    pub score: u32,
    pub comment: Option<String>,
}

/// One person's answers, in the order that person's questions were listed.
#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentPersonAnswersDto {
    pub questions: Vec<AssessmentQuestionAnswerDto>,
}

/// The answers a caller fills in for one questionnaire.
///
/// It carries scores and comments only: no field here names a submission
/// field, so the body a submission sends is the service's own page with these
/// answers applied.
#[derive(Clone, PartialEq)]
pub struct AssessmentAnswersDto {
    /// The row these answers are for, as the list handed it out.
    pub reference_id: String,
    pub score: u32,
    /// The overall comment, or `None` to leave the current one.
    pub comment: Option<String>,
    pub teachers: Vec<AssessmentPersonAnswersDto>,
    pub assistants: Vec<AssessmentPersonAnswersDto>,
}

impl fmt::Debug for AssessmentAnswersDto {
    /// Redacted: the handle, every comment and every per-person answer stay
    /// out of diagnostics, so only the answer's shape is printable.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let questions = self
            .teachers
            .iter()
            .chain(self.assistants.iter())
            .map(|person| person.questions.len())
            .sum::<usize>();
        formatter
            .debug_struct("AssessmentAnswersDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("score", &self.score)
            .field("has_comment", &self.comment.is_some())
            .field("teacher_count", &self.teachers.len())
            .field("assistant_count", &self.assistants.len())
            .field("question_count", &questions)
            .finish()
    }
}

/// One issued e-invoice as it crosses the bridge.
///
/// It carries only the display fields and an opaque document reference index.
/// The service's own record identifier and every payer-identifying field stay
/// inside Rust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceRecordDto {
    pub business_no: String,
    pub title: String,
    pub issuer_department: String,
    pub payment_item: String,
    pub invoice_no: String,
    pub issued_on: String,
    pub note: String,
    pub kind: String,
    pub reimbursable: bool,
    pub red_letter: bool,
    pub bill_amount_cents: i64,
    pub invoice_amount_cents: i64,
    pub tax_amount_cents: i64,
    /// Opaque handle for this row's document, valid only for the latest
    /// invoice page read on the same handle.
    pub reference_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct InvoiceListDataDto {
    pub records: Vec<InvoiceRecordDto>,
    /// The service's total record count across all pages.
    pub total: u64,
}

impl fmt::Debug for InvoiceListDataDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InvoiceListDataDto")
            .field("record_count", &self.records.len())
            .field("total", &self.total)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceListResultDto {
    pub data: InvoiceListDataDto,
    pub metadata: ReadMetadataDto,
}

/// One invoice document as it crosses the bridge.  The bytes are the service's
/// own bounded PDF; they were checked before this value was built.
#[derive(Clone, PartialEq, Eq)]
pub struct InvoiceDocumentDataDto {
    pub bytes: Vec<u8>,
}

impl fmt::Debug for InvoiceDocumentDataDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InvoiceDocumentDataDto")
            .field("byte_len", &self.bytes.len())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceDocumentResultDto {
    pub data: InvoiceDocumentDataDto,
    pub metadata: ReadMetadataDto,
}

/// One payroll receipt row as it crosses the bridge.
///
/// Amounts are exact integer cents.  Nothing here is account-identifying: the
/// row holds only the columns the service prints on the statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankReceiptDto {
    pub department: String,
    pub project: String,
    pub usage: String,
    pub description: String,
    pub bank: String,
    pub time: String,
    pub total_cents: Option<i64>,
    pub deduction_cents: Option<i64>,
    pub actual_cents: Option<i64>,
    pub deposit_cents: Option<i64>,
    pub cash_cents: Option<i64>,
}

/// One month section of payroll receipts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankReceiptMonthDto {
    pub month: String,
    pub receipts: Vec<BankReceiptDto>,
}

/// One payroll ledger as it crosses the bridge.
#[derive(Clone, PartialEq, Eq)]
pub struct BankPaymentLedgerDataDto {
    pub months: Vec<BankReceiptMonthDto>,
    /// The number of receipt rows across every month section.
    pub receipt_count: u32,
}

impl fmt::Debug for BankPaymentLedgerDataDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BankPaymentLedgerDataDto")
            .field("month_count", &self.months.len())
            .field("receipt_count", &self.receipt_count)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankPaymentLedgerResultDto {
    pub data: BankPaymentLedgerDataDto,
    pub metadata: ReadMetadataDto,
}

/// One graduate-income record as it crosses the bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraduateIncomeRecordDto {
    pub id: String,
    pub year: String,
    pub month: String,
    pub date: String,
    pub year_month: String,
    pub name: String,
    pub department: String,
    pub before_tax_cents: Option<i64>,
    pub after_tax_cents: Option<i64>,
    pub tax_cents: Option<i64>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct GraduateIncomeDataDto {
    pub records: Vec<GraduateIncomeRecordDto>,
    /// The service's total record count, when it reported one.
    pub total: Option<u64>,
}

impl fmt::Debug for GraduateIncomeDataDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GraduateIncomeDataDto")
            .field("record_count", &self.records.len())
            .field("total", &self.total)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraduateIncomeResultDto {
    pub data: GraduateIncomeDataDto,
    pub metadata: ReadMetadataDto,
}

/// Which payroll ledger a read addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BankLedgerDto {
    /// `银行代发`
    Main,
    /// `银行代发（基金会）`
    Foundation,
}

impl From<BankLedgerDto> for BankLedger {
    fn from(value: BankLedgerDto) -> Self {
        match value {
            BankLedgerDto::Main => Self::Main,
            BankLedgerDto::Foundation => Self::Foundation,
        }
    }
}

/// TUNet-only registration evidence for the current local IPv4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalAddressRegistrationDto {
    Registered,
    NotRegistered,
    Unknown,
}

impl From<PortalAddressRegistration> for PortalAddressRegistrationDto {
    fn from(value: PortalAddressRegistration) -> Self {
        match value {
            PortalAddressRegistration::Registered => Self::Registered,
            PortalAddressRegistration::NotRegistered => Self::NotRegistered,
            PortalAddressRegistration::Unknown => Self::Unknown,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalObservationDto {
    pub registration: PortalAddressRegistrationDto,
    pub observed_at_utc: String,
}

/// State explicitly confirmed by a Portal connect or disconnect operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalConnectionStateDto {
    Connected,
    Disconnected,
    Unknown,
}

impl From<PortalConnectionState> for PortalConnectionStateDto {
    fn from(value: PortalConnectionState) -> Self {
        match value {
            PortalConnectionState::Connected => Self::Connected,
            PortalConnectionState::Disconnected => Self::Disconnected,
            _ => Self::Unknown,
        }
    }
}

/// Result of one explicitly requested, positively verified Portal operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalConnectionResultDto {
    pub state: PortalConnectionStateDto,
    pub observed_at_utc: String,
}

fn portal_connection_result(value: PortalConnectionResult) -> PortalConnectionResultDto {
    PortalConnectionResultDto {
        state: value.state().into(),
        observed_at_utc: value
            .observed_at()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    }
}

/// The only dates currently accepted by the library service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryDayDto {
    Today,
    Tomorrow,
    Unknown,
}

/// Socket state for one seat from the independent library socket service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySocketStateDto {
    Available,
    Unavailable,
    Unknown,
}

impl From<LibrarySocketState> for LibrarySocketStateDto {
    fn from(value: LibrarySocketState) -> Self {
        match value {
            LibrarySocketState::Available => Self::Available,
            LibrarySocketState::Unavailable => Self::Unavailable,
            LibrarySocketState::Unknown => Self::Unknown,
        }
    }
}

/// One root location in the latest library directory.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryPlaceDto {
    pub reference_id: Option<String>,
    pub name: String,
    pub english_name: Option<String>,
    pub is_valid: Option<bool>,
    pub total_seats: Option<u64>,
    pub available_seats: Option<u64>,
}

impl fmt::Debug for LibraryPlaceDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryPlaceDto")
            .field("reference_present", &self.reference_id.is_some())
            .field("name", &self.name)
            .field("english_name_present", &self.english_name.is_some())
            .field("is_valid", &self.is_valid)
            .field("total_seats", &self.total_seats)
            .field("available_seats", &self.available_seats)
            .finish()
    }
}

/// Root library locations returned by one verified directory read.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryDirectoryDto {
    pub libraries: Vec<LibraryPlaceDto>,
}

impl fmt::Debug for LibraryDirectoryDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryDirectoryDto")
            .field("library_count", &self.libraries.len())
            .finish()
    }
}

/// Root library locations and read provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDirectoryResultDto {
    pub data: LibraryDirectoryDto,
    pub metadata: ReadMetadataDto,
}

/// One floor in a selected library.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryFloorDto {
    pub reference_id: Option<String>,
    pub name: String,
    pub is_valid: Option<bool>,
    pub total_seats: Option<u64>,
    pub available_seats: Option<u64>,
}

impl fmt::Debug for LibraryFloorDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryFloorDto")
            .field("reference_present", &self.reference_id.is_some())
            .field("name", &self.name)
            .field("is_valid", &self.is_valid)
            .field("total_seats", &self.total_seats)
            .field("available_seats", &self.available_seats)
            .finish()
    }
}

/// Floors returned for one selected library.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryFloorsDto {
    pub items: Vec<LibraryFloorDto>,
}

impl fmt::Debug for LibraryFloorsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryFloorsDto")
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// Floors and source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryFloorsResultDto {
    pub data: LibraryFloorsDto,
    pub metadata: ReadMetadataDto,
}

/// One section in a floor for the selected campus date.
#[derive(Clone, PartialEq, Eq)]
pub struct LibrarySectionDto {
    pub reference_id: Option<String>,
    pub name: String,
    pub is_valid: Option<bool>,
    pub total_seats: Option<u64>,
    pub available_seats: Option<u64>,
}

impl fmt::Debug for LibrarySectionDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibrarySectionDto")
            .field("reference_present", &self.reference_id.is_some())
            .field("name", &self.name)
            .field("is_valid", &self.is_valid)
            .field("total_seats", &self.total_seats)
            .field("available_seats", &self.available_seats)
            .finish()
    }
}

/// Sections and their verified campus-local date.
#[derive(Clone, PartialEq, Eq)]
pub struct LibrarySectionsDto {
    pub day: String,
    pub items: Vec<LibrarySectionDto>,
}

impl fmt::Debug for LibrarySectionsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibrarySectionsDto")
            .field("day", &self.day)
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// Sections and source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySectionsResultDto {
    pub data: LibrarySectionsDto,
    pub metadata: ReadMetadataDto,
}

/// One opening time window from the selected section's current read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryTimeWindowDto {
    pub reference_id: String,
    pub starts_at: String,
    pub ends_at: String,
}

/// Opening windows and their campus-local date.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryTimeWindowsDto {
    pub day: String,
    pub items: Vec<LibraryTimeWindowDto>,
}

impl fmt::Debug for LibraryTimeWindowsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryTimeWindowsDto")
            .field("day", &self.day)
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// Opening windows and source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryTimeWindowsResultDto {
    pub data: LibraryTimeWindowsDto,
    pub metadata: ReadMetadataDto,
}

/// One seat returned by a live library availability request.
#[derive(Clone, PartialEq, Eq)]
pub struct LibrarySeatDto {
    pub reference_id: String,
    pub name: String,
    pub is_available: bool,
}

impl fmt::Debug for LibrarySeatDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibrarySeatDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("name", &self.name)
            .field("is_available", &self.is_available)
            .finish()
    }
}

/// Live seats and the date selected by the returned availability.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryAvailabilityDto {
    pub reference_id: String,
    pub day: String,
    pub seats: Vec<LibrarySeatDto>,
}

impl fmt::Debug for LibraryAvailabilityDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryAvailabilityDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("day", &self.day)
            .field("seat_count", &self.seats.len())
            .finish()
    }
}

/// Seat availability and live-source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryAvailabilityResultDto {
    pub data: LibraryAvailabilityDto,
    pub metadata: ReadMetadataDto,
}

/// Socket state associated with a seat in one availability result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySocketStatusDto {
    pub seat_reference_id: String,
    pub state: LibrarySocketStateDto,
}

/// Independent socket results for an availability read.
#[derive(Clone, PartialEq, Eq)]
pub struct LibrarySocketsDto {
    pub statuses: Vec<LibrarySocketStatusDto>,
}

impl fmt::Debug for LibrarySocketsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibrarySocketsDto")
            .field("status_count", &self.statuses.len())
            .finish()
    }
}

/// Socket results and independent-source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySocketsResultDto {
    pub data: LibrarySocketsDto,
    pub metadata: ReadMetadataDto,
}

/// One reservation row of the account's own list.
///
/// `reference_id` is an opaque handle this Client minted for this read: it is
/// present only when the service's own row still carries a cancellation
/// control, so `None` means the service no longer lets this account cancel that
/// reservation rather than that the row could not be read.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryReservationDto {
    pub reference_id: Option<String>,
    pub position: String,
    pub time: String,
    pub status: String,
}

impl fmt::Debug for LibraryReservationDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryReservationDto")
            .field("cancellable", &self.reference_id.is_some())
            .field("position", &self.position)
            .field("time", &self.time)
            .field("status", &self.status)
            .finish()
    }
}

/// The account's reservation list as one read returned it.
#[derive(Clone, PartialEq, Eq)]
pub struct LibraryReservationsDto {
    pub reservations: Vec<LibraryReservationDto>,
}

impl fmt::Debug for LibraryReservationsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryReservationsDto")
            .field("reservation_count", &self.reservations.len())
            .finish()
    }
}

/// Reservation rows and live-source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryReservationsResultDto {
    pub data: LibraryReservationsDto,
    pub metadata: ReadMetadataDto,
}

fn library_reservations_result(
    value: ReadResult<LibraryReservations>,
    references: &mut HashMap<String, LibraryReservationRef>,
) -> LibraryReservationsResultDto {
    let (reservations, metadata) = value.into_parts();
    let mut next_references = HashMap::new();
    let rows = reservations
        .reservations()
        .iter()
        .map(|row| {
            let reference_id = row.reference().map(|reference| {
                let reference_id = uuid::Uuid::new_v4().to_string();
                next_references.insert(reference_id.clone(), reference.clone());
                reference_id
            });
            LibraryReservationDto {
                reference_id,
                position: row.position().to_owned(),
                time: row.time().to_owned(),
                status: row.status().to_owned(),
            }
        })
        .collect();
    *references = next_references;
    LibraryReservationsResultDto {
        data: LibraryReservationsDto { reservations: rows },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One building returned by the current classroom directory.
#[derive(Clone, PartialEq, Eq)]
pub struct ClassroomBuildingDto {
    pub reference_id: Option<String>,
    pub name: String,
    pub default_week: Option<u32>,
}

impl fmt::Debug for ClassroomBuildingDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClassroomBuildingDto")
            .field("reference_present", &self.reference_id.is_some())
            .field("name", &self.name)
            .field("default_week", &self.default_week)
            .finish()
    }
}

/// The full building directory.
#[derive(Clone, PartialEq, Eq)]
pub struct ClassroomBuildingsDto {
    pub items: Vec<ClassroomBuildingDto>,
}

impl fmt::Debug for ClassroomBuildingsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClassroomBuildingsDto")
            .field("building_count", &self.items.len())
            .finish()
    }
}

/// Building directory and cache provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassroomBuildingsResultDto {
    pub data: ClassroomBuildingsDto,
    pub metadata: ReadMetadataDto,
}

/// Normalized room-status categories. Unknown labels are carried separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassroomSlotStatusDto {
    Free,
    Occupied,
    Exam,
    Borrowed,
    Disabled,
    Unknown,
}

/// One period in a classroom's Monday-first 42-period week.
#[derive(Clone, PartialEq, Eq)]
pub struct ClassroomSlotDto {
    pub status: ClassroomSlotStatusDto,
    pub unknown_class_name: Option<String>,
}

impl fmt::Debug for ClassroomSlotDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClassroomSlotDto")
            .field("status", &self.status)
            .field(
                "unknown_class_name_present",
                &self.unknown_class_name.is_some(),
            )
            .finish()
    }
}

/// One classroom and its fixed-width weekly slot matrix.
#[derive(Clone, PartialEq, Eq)]
pub struct ClassroomRoomDto {
    pub name: String,
    pub slots: Vec<ClassroomSlotDto>,
}

impl fmt::Debug for ClassroomRoomDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClassroomRoomDto")
            .field("name", &self.name)
            .field("slot_count", &self.slots.len())
            .finish()
    }
}

/// One validated building/week matrix with Monday-first campus dates.
#[derive(Clone, PartialEq, Eq)]
pub struct ClassroomAvailabilityDto {
    pub week: u32,
    pub valid_weeks: Vec<u32>,
    pub week_dates: Vec<String>,
    pub rooms: Vec<ClassroomRoomDto>,
}

impl fmt::Debug for ClassroomAvailabilityDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClassroomAvailabilityDto")
            .field("week", &self.week)
            .field("valid_week_count", &self.valid_weeks.len())
            .field("room_count", &self.rooms.len())
            .finish()
    }
}

/// A classroom matrix and its source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassroomAvailabilityResultDto {
    pub data: ClassroomAvailabilityDto,
    pub metadata: ReadMetadataDto,
}

/// One read-only pending item returned by the online service hall.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallTaskDto {
    pub title: String,
    pub status: String,
    pub step: String,
    pub application_time: String,
    pub progress_percent: Option<u32>,
    pub proc_inst_id: Option<String>,
    pub service_id: Option<String>,
    pub workitem_id: Option<String>,
    pub star_rating: Option<u32>,
    pub summary: Option<String>,
}

impl fmt::Debug for ServiceHallTaskDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallTaskDto")
            .field("title_present", &!self.title.is_empty())
            .field("status_present", &!self.status.is_empty())
            .field("step_present", &!self.step.is_empty())
            .field(
                "application_time_present",
                &!self.application_time.is_empty(),
            )
            .field("progress_percent", &self.progress_percent)
            .finish()
    }
}

/// Pending tasks and the count reported separately by the service homepage.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallPendingDto {
    pub tasks: Vec<ServiceHallTaskDto>,
    pub reported_pending_count: u32,
    pub coverage: ReadCoverageDto,
}

impl fmt::Debug for ServiceHallPendingDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallPendingDto")
            .field("task_count", &self.tasks.len())
            .field("reported_pending_count", &self.reported_pending_count)
            .field("coverage", &self.coverage)
            .finish()
    }
}

/// A successful pending-task read with its source and completeness evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceHallPendingResultDto {
    pub data: ServiceHallPendingDto,
    pub metadata: ReadMetadataDto,
}

fn service_hall_pending_result(value: ReadResult<PendingTasks>) -> ServiceHallPendingResultDto {
    let (data, metadata) = value.into_parts();
    let coverage = data.coverage().into();
    ServiceHallPendingResultDto {
        data: ServiceHallPendingDto {
            tasks: data
                .items()
                .iter()
                .map(|task| ServiceHallTaskDto {
                    title: task.title().to_owned(),
                    status: task.status().to_owned(),
                    step: task.step().to_owned(),
                    application_time: task.application_time().to_owned(),
                    progress_percent: task.progress_percent(),
                    proc_inst_id: task.proc_inst_id().map(str::to_owned),
                    service_id: task.service_id().map(str::to_owned),
                    workitem_id: task.workitem_id().map(str::to_owned),
                    star_rating: task.star_rating(),
                    summary: task.summary().map(str::to_owned),
                })
                .collect(),
            reported_pending_count: data.reported_pending_count(),
            coverage,
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One fixed read-only service-hall task view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceHallTaskViewDto {
    Completed,
    Drafts,
    Copies,
    Phases,
    Unknown,
}

impl TryFrom<ServiceHallTaskViewDto> for TaskView {
    type Error = SdkErrorDto;

    fn try_from(value: ServiceHallTaskViewDto) -> Result<Self, Self::Error> {
        match value {
            ServiceHallTaskViewDto::Completed => Ok(Self::Completed),
            ServiceHallTaskViewDto::Drafts => Ok(Self::Drafts),
            ServiceHallTaskViewDto::Copies => Ok(Self::Copies),
            ServiceHallTaskViewDto::Phases => Ok(Self::Phases),
            ServiceHallTaskViewDto::Unknown => Err(invalid_input("service_hall")),
        }
    }
}

impl From<TaskView> for ServiceHallTaskViewDto {
    fn from(value: TaskView) -> Self {
        match value {
            TaskView::Completed => Self::Completed,
            TaskView::Drafts => Self::Drafts,
            TaskView::Copies => Self::Copies,
            TaskView::Phases => Self::Phases,
            _ => Self::Unknown,
        }
    }
}

/// A read-only catalogue entry from the online service hall.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallServiceDto {
    pub id: Option<String>,
    pub name: String,
    pub department: String,
    pub kind: Option<String>,
    pub in_open_period: Option<bool>,
}

impl fmt::Debug for ServiceHallServiceDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallServiceDto")
            .field("name_present", &!self.name.is_empty())
            .field("department_present", &!self.department.is_empty())
            .field("kind_present", &self.kind.is_some())
            .field("in_open_period", &self.in_open_period)
            .finish()
    }
}

/// The service directory and its separately reported upstream total.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallDirectoryDto {
    pub services: Vec<ServiceHallServiceDto>,
    pub reported_total: u32,
    pub coverage: ReadCoverageDto,
}

impl fmt::Debug for ServiceHallDirectoryDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallDirectoryDto")
            .field("service_count", &self.services.len())
            .field("reported_total", &self.reported_total)
            .field("coverage", &self.coverage)
            .finish()
    }
}

/// A successful service-directory read with provenance and completeness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceHallDirectoryResultDto {
    pub data: ServiceHallDirectoryDto,
    pub metadata: ReadMetadataDto,
}

fn service_hall_directory_result(
    value: ReadResult<ServiceDirectory>,
) -> ServiceHallDirectoryResultDto {
    let (data, metadata) = value.into_parts();
    ServiceHallDirectoryResultDto {
        data: ServiceHallDirectoryDto {
            services: data
                .items()
                .iter()
                .map(|service| ServiceHallServiceDto {
                    id: (!service.id().is_empty()).then(|| service.id().to_owned()),
                    name: service.name().to_owned(),
                    department: service.department().to_owned(),
                    kind: service.kind().map(str::to_owned),
                    in_open_period: service.in_open_period(),
                })
                .collect(),
            reported_total: data.reported_total(),
            coverage: data.coverage().into(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// A read-only workflow task. The optional phase handle is opaque and scoped
/// to the Client and complete phase-list generation that produced it.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallWorkflowTaskDto {
    pub title: String,
    pub status: String,
    pub step: String,
    pub application_time: String,
    pub progress_percent: Option<u32>,
    pub phase_reference_id: Option<String>,
    pub proc_inst_id: Option<String>,
    pub service_id: Option<String>,
    pub workitem_id: Option<String>,
    pub star_rating: Option<u32>,
    pub summary: Option<String>,
}

impl fmt::Debug for ServiceHallWorkflowTaskDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallWorkflowTaskDto")
            .field("title_present", &!self.title.is_empty())
            .field("status_present", &!self.status.is_empty())
            .field("step_present", &!self.step.is_empty())
            .field(
                "application_time_present",
                &!self.application_time.is_empty(),
            )
            .field("progress_percent", &self.progress_percent)
            .field(
                "phase_reference_present",
                &self.phase_reference_id.is_some(),
            )
            .finish()
    }
}

/// One completed, draft, copied, or phased workflow view.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallTaskListDto {
    pub view: ServiceHallTaskViewDto,
    pub tasks: Vec<ServiceHallWorkflowTaskDto>,
    pub reported_total: u32,
    pub coverage: ReadCoverageDto,
}

impl fmt::Debug for ServiceHallTaskListDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallTaskListDto")
            .field("view", &self.view)
            .field("task_count", &self.tasks.len())
            .field("reported_total", &self.reported_total)
            .field("coverage", &self.coverage)
            .finish()
    }
}

/// A successful task-list read with provenance and completeness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceHallTaskListResultDto {
    pub data: ServiceHallTaskListDto,
    pub metadata: ReadMetadataDto,
}

fn service_hall_task_list_result(
    value: ReadResult<WorkflowTaskList>,
    policy: ServiceHallReadPolicyDto,
    phase_references: &mut HashMap<String, WorkflowTaskRef>,
    phase_reference_ids: &mut HashMap<WorkflowTaskRef, String>,
) -> ServiceHallTaskListResultDto {
    let (data, metadata) = value.into_parts();
    let view: ServiceHallTaskViewDto = data.view().into();
    let phase_context_changed = policy == ServiceHallReadPolicyDto::Refresh
        || metadata.source() == ReadSource::Live
        || metadata.freshness() == CacheFreshness::Stale;
    if data.view() == TaskView::Phases && phase_context_changed {
        phase_references.clear();
        phase_reference_ids.clear();
    }
    let tasks = data
        .items()
        .iter()
        .map(|task| {
            let phase_reference_id = task.phase_reference().map(|reference| {
                let id = phase_reference_ids
                    .entry(reference.clone())
                    .or_insert_with(|| uuid::Uuid::new_v4().to_string())
                    .clone();
                phase_references.insert(id.clone(), reference.clone());
                id
            });
            ServiceHallWorkflowTaskDto {
                title: task.title().to_owned(),
                status: task.status().to_owned(),
                step: task.step().to_owned(),
                application_time: task.application_time().to_owned(),
                progress_percent: task.progress_percent(),
                phase_reference_id,
                proc_inst_id: task.proc_inst_id().map(str::to_owned),
                service_id: task.service_id().map(str::to_owned),
                workitem_id: task.workitem_id().map(str::to_owned),
                star_rating: task.star_rating(),
                summary: task.summary().map(str::to_owned),
            }
        })
        .collect();
    ServiceHallTaskListResultDto {
        data: ServiceHallTaskListDto {
            view,
            tasks,
            reported_total: data.reported_total(),
            coverage: data.coverage().into(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One display-only item attached to a workflow stage.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallPhaseItemDto {
    pub name: String,
    pub state: String,
}

impl fmt::Debug for ServiceHallPhaseItemDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallPhaseItemDto")
            .field("name_present", &!self.name.is_empty())
            .field("state_present", &!self.state.is_empty())
            .finish()
    }
}

/// One verified stage in a multi-step service-hall workflow.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallPhaseStepDto {
    pub order: String,
    pub name: String,
    pub state: String,
    pub items: Vec<ServiceHallPhaseItemDto>,
}

impl fmt::Debug for ServiceHallPhaseStepDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallPhaseStepDto")
            .field("order_present", &!self.order.is_empty())
            .field("name_present", &!self.name.is_empty())
            .field("state_present", &!self.state.is_empty())
            .field("item_count", &self.items.len())
            .finish()
    }
}

/// The verified stage detail for an opaque current phase-list selection.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceHallPhaseDetailsDto {
    pub steps: Vec<ServiceHallPhaseStepDto>,
}

impl fmt::Debug for ServiceHallPhaseDetailsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceHallPhaseDetailsDto")
            .field("step_count", &self.steps.len())
            .finish()
    }
}

/// A successful workflow-stage read with provenance and completeness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceHallPhaseDetailsResultDto {
    pub data: ServiceHallPhaseDetailsDto,
    pub metadata: ReadMetadataDto,
}

fn service_hall_phase_details_result(
    value: ReadResult<PhaseDetails>,
) -> ServiceHallPhaseDetailsResultDto {
    let (data, metadata) = value.into_parts();
    ServiceHallPhaseDetailsResultDto {
        data: ServiceHallPhaseDetailsDto {
            steps: data
                .steps()
                .iter()
                .map(|step| ServiceHallPhaseStepDto {
                    order: step.order().to_owned(),
                    name: step.name().to_owned(),
                    state: step.state().to_owned(),
                    items: step
                        .items()
                        .iter()
                        .map(|item| ServiceHallPhaseItemDto {
                            name: item.name().to_owned(),
                            state: item.state().to_owned(),
                        })
                        .collect(),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Account details returned by the independently authenticated SelfService
/// account page.
#[derive(Clone, PartialEq, Eq)]
pub struct SelfServiceAccountDto {
    pub contact_email: String,
    pub contact_phone: String,
    pub contact_landline: String,
    pub real_name: String,
    pub status: String,
    pub user_group: String,
    pub location: String,
    pub allowed_devices: u32,
}

impl fmt::Debug for SelfServiceAccountDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SelfServiceAccountDto")
            .field("contact_email_present", &!self.contact_email.is_empty())
            .field("contact_phone_present", &!self.contact_phone.is_empty())
            .field(
                "contact_landline_present",
                &!self.contact_landline.is_empty(),
            )
            .field("real_name_present", &!self.real_name.is_empty())
            .field("status_present", &!self.status.is_empty())
            .field("user_group_present", &!self.user_group.is_empty())
            .field("location_present", &!self.location.is_empty())
            .field("allowed_devices", &self.allowed_devices)
            .finish()
    }
}

/// A successful SelfService account read with source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfServiceAccountResultDto {
    pub data: SelfServiceAccountDto,
    pub metadata: ReadMetadataDto,
}

fn self_service_account_result(value: ReadResult<AccountProfile>) -> SelfServiceAccountResultDto {
    let (account, metadata) = value.into_parts();
    SelfServiceAccountResultDto {
        data: SelfServiceAccountDto {
            contact_email: account.contact_email().to_owned(),
            contact_phone: account.contact_phone().to_owned(),
            contact_landline: account.contact_landline().to_owned(),
            real_name: account.real_name().to_owned(),
            status: account.status().to_owned(),
            user_group: account.user_group().to_owned(),
            location: account.location().to_owned(),
            allowed_devices: account.allowed_devices(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One currently online SelfService device. The reference is opaque and
/// cannot be constructed from its address or display position.
#[derive(Clone, PartialEq, Eq)]
pub struct SelfServiceDeviceDto {
    pub reference_id: String,
    pub ipv4: String,
    pub ipv6: String,
    pub logged_at: String,
    pub authorization: String,
    pub mac_suffix: String,
}

impl fmt::Debug for SelfServiceDeviceDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SelfServiceDeviceDto")
            .field("reference_present", &!self.reference_id.is_empty())
            .field("ipv4_present", &!self.ipv4.is_empty())
            .field("ipv6_present", &!self.ipv6.is_empty())
            .field("logged_at_present", &!self.logged_at.is_empty())
            .field("authorization_present", &!self.authorization.is_empty())
            .field("mac_suffix_present", &!self.mac_suffix.is_empty())
            .finish()
    }
}

/// A successful complete device-directory read with source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfServiceDevicesResultDto {
    pub devices: Vec<SelfServiceDeviceDto>,
    pub metadata: ReadMetadataDto,
}

fn self_service_devices_result(
    value: ReadResult<Vec<OnlineDevice>>,
    references: &mut HashMap<String, DeviceRef>,
) -> SelfServiceDevicesResultDto {
    let (devices, metadata) = value.into_parts();
    references.clear();
    SelfServiceDevicesResultDto {
        devices: devices
            .iter()
            .map(|device| {
                let reference_id = uuid::Uuid::new_v4().to_string();
                references.insert(reference_id.clone(), device.device_ref().clone());
                SelfServiceDeviceDto {
                    reference_id,
                    ipv4: device.ipv4().to_owned(),
                    ipv6: device.ipv6().to_owned(),
                    logged_at: device.logged_at().to_owned(),
                    authorization: device.authorization().to_owned(),
                    mac_suffix: device.mac_suffix().to_owned(),
                }
            })
            .collect(),
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// Service-formatted SelfService usage, balance, and settlement values.
#[derive(Clone, PartialEq, Eq)]
pub struct SelfServiceUsageDto {
    pub product_name: String,
    pub used_bytes: String,
    pub used_seconds: String,
    pub account_balance: String,
    pub settlement_date: String,
}

impl fmt::Debug for SelfServiceUsageDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SelfServiceUsageDto")
            .field("product_name_present", &!self.product_name.is_empty())
            .field(
                "usage_present",
                &(!self.used_bytes.is_empty() || !self.used_seconds.is_empty()),
            )
            .field("balance_present", &!self.account_balance.is_empty())
            .field("settlement_date_present", &!self.settlement_date.is_empty())
            .finish()
    }
}

/// A successful usage and balance read with source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfServiceUsageResultDto {
    pub data: SelfServiceUsageDto,
    pub metadata: ReadMetadataDto,
}

fn self_service_usage_result(value: ReadResult<UsageBalance>) -> SelfServiceUsageResultDto {
    let (usage, metadata) = value.into_parts();
    SelfServiceUsageResultDto {
        data: SelfServiceUsageDto {
            product_name: usage.product_name().to_owned(),
            used_bytes: usage.used_bytes().to_owned(),
            used_seconds: usage.used_seconds().to_owned(),
            account_balance: usage.account_balance().to_owned(),
            settlement_date: usage.settlement_date().to_owned(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One term returned by the authenticated Learn calendar.
#[derive(Clone, PartialEq, Eq)]
pub struct AcademicTermDto {
    pub label: String,
    pub starts_on: String,
    pub ends_on: String,
    pub teaching_week_one: String,
    pub week_count: u32,
}

impl fmt::Debug for AcademicTermDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AcademicTermDto")
            .field("label_present", &!self.label.is_empty())
            .field("starts_on", &self.starts_on)
            .field("ends_on", &self.ends_on)
            .field("teaching_week_one", &self.teaching_week_one)
            .field("week_count", &self.week_count)
            .finish()
    }
}

fn academic_term_dto(value: &AcademicTerm) -> AcademicTermDto {
    AcademicTermDto {
        label: value.label().to_owned(),
        starts_on: value.starts_on().to_string(),
        ends_on: value.ends_on().to_string(),
        teaching_week_one: value.teaching_week_one().to_string(),
        week_count: value.week_count(),
    }
}

/// Current and following academic terms from Learn.
#[derive(Clone, PartialEq, Eq)]
pub struct LearnTermCalendarDto {
    pub current: AcademicTermDto,
    pub upcoming: Vec<AcademicTermDto>,
}

impl fmt::Debug for LearnTermCalendarDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LearnTermCalendarDto")
            .field("current", &self.current)
            .field("upcoming_count", &self.upcoming.len())
            .finish()
    }
}

/// A successful Learn-term read with provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnTermCalendarResultDto {
    pub data: LearnTermCalendarDto,
    pub metadata: ReadMetadataDto,
}

fn learn_term_calendar_result(value: ReadResult<LearnTermCalendar>) -> LearnTermCalendarResultDto {
    let (calendar, metadata) = value.into_parts();
    LearnTermCalendarResultDto {
        data: LearnTermCalendarDto {
            current: academic_term_dto(calendar.current()),
            upcoming: calendar.upcoming().iter().map(academic_term_dto).collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// A validated, published school-calendar image.
#[derive(Clone, PartialEq, Eq)]
pub struct SchoolCalendarImageDto {
    pub latest_year: u32,
    pub year: u32,
    pub semester: SchoolCalendarSemesterDto,
    pub language: SchoolCalendarLanguageDto,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for SchoolCalendarImageDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SchoolCalendarImageDto")
            .field("latest_year", &self.latest_year)
            .field("year", &self.year)
            .field("semester", &self.semester)
            .field("language", &self.language)
            .field("byte_len", &self.bytes.len())
            .finish()
    }
}

/// A successful school-calendar image read with source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchoolCalendarImageResultDto {
    pub data: SchoolCalendarImageDto,
    pub metadata: ReadMetadataDto,
}

fn school_calendar_image_result(
    value: ReadResult<SchoolCalendarImage>,
) -> SchoolCalendarImageResultDto {
    let (image, metadata) = value.into_parts();
    SchoolCalendarImageResultDto {
        data: SchoolCalendarImageDto {
            latest_year: image.latest_year(),
            year: image.year(),
            semester: match image.semester() {
                SchoolCalendarSemester::Autumn => SchoolCalendarSemesterDto::Autumn,
                SchoolCalendarSemester::Spring => SchoolCalendarSemesterDto::Spring,
                _ => SchoolCalendarSemesterDto::Unknown,
            },
            language: match image.language() {
                SchoolCalendarLanguage::Chinese => SchoolCalendarLanguageDto::Chinese,
                SchoolCalendarLanguage::English => SchoolCalendarLanguageDto::English,
                _ => SchoolCalendarLanguageDto::Unknown,
            },
            bytes: image.bytes().to_vec(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One schedule event returned by the authenticated Registrar service.
#[derive(Clone, PartialEq, Eq)]
pub struct ScheduleEventDto {
    pub title: String,
    pub kind: ScheduleEventKindDto,
    pub starts_at_utc: String,
    pub ends_at_utc: Option<String>,
    pub is_all_day: bool,
    pub location: Option<String>,
    pub description: Option<String>,
}

impl fmt::Debug for ScheduleEventDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ScheduleEventDto")
            .field("title_present", &!self.title.is_empty())
            .field("kind", &self.kind)
            .field("starts_at_utc", &self.starts_at_utc)
            .field("ends_at_present", &self.ends_at_utc.is_some())
            .field("is_all_day", &self.is_all_day)
            .field("location_present", &self.location.is_some())
            .field("description_present", &self.description.is_some())
            .finish()
    }
}

fn schedule_event_dto(value: &ScheduleEvent) -> ScheduleEventDto {
    ScheduleEventDto {
        title: value.title().to_owned(),
        kind: value.kind().into(),
        starts_at_utc: value
            .starts_at()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        ends_at_utc: value
            .ends_at()
            .map(|date| date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        is_all_day: value.is_all_day(),
        location: value.location().map(str::to_owned),
        description: value.description().map(str::to_owned),
    }
}

/// A complete schedule for the selected Registrar semester.
#[derive(Clone, PartialEq, Eq)]
pub struct SemesterScheduleDto {
    pub semester: String,
    pub stage: AcademicStageDto,
    pub first_day: String,
    pub last_day: String,
    pub week_count: u32,
    pub current_week: u32,
    pub events: Vec<ScheduleEventDto>,
}

impl fmt::Debug for SemesterScheduleDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SemesterScheduleDto")
            .field("semester_present", &!self.semester.is_empty())
            .field("stage", &self.stage)
            .field("first_day", &self.first_day)
            .field("last_day", &self.last_day)
            .field("week_count", &self.week_count)
            .field("current_week", &self.current_week)
            .field("event_count", &self.events.len())
            .finish()
    }
}

/// A successful schedule read with source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemesterScheduleResultDto {
    pub data: SemesterScheduleDto,
    pub metadata: ReadMetadataDto,
}

fn semester_schedule_result(value: ReadResult<SemesterSchedule>) -> SemesterScheduleResultDto {
    let (schedule, metadata) = value.into_parts();
    SemesterScheduleResultDto {
        data: SemesterScheduleDto {
            semester: schedule.semester().to_owned(),
            stage: schedule.stage().into(),
            first_day: schedule.first_day().to_string(),
            last_day: schedule.last_day().to_string(),
            week_count: schedule.week_count(),
            current_week: schedule.current_week(),
            events: schedule.events().iter().map(schedule_event_dto).collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One course result in a Registrar grade report.
#[derive(Clone, PartialEq)]
pub struct CourseGradeDto {
    pub course_name: String,
    pub credit: f64,
    pub grade: String,
    pub grade_point: Option<f64>,
    /// The same grade read against the previous policy's scale.  It is a
    /// locally derived alternate, not a second service value; see
    /// `CourseGrade::old_grade_point`.
    pub old_grade_point: Option<f64>,
    pub semester: String,
}

impl fmt::Debug for CourseGradeDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CourseGradeDto")
            .field("course_name_present", &!self.course_name.is_empty())
            .field("credit", &self.credit)
            .field("grade_present", &!self.grade.is_empty())
            .field("grade_point_present", &self.grade_point.is_some())
            .field("old_grade_point_present", &self.old_grade_point.is_some())
            .field("semester_present", &!self.semester.is_empty())
            .finish()
    }
}

/// One complete grade report for the authenticated stage.
#[derive(Clone, PartialEq)]
pub struct GradeReportDto {
    pub stage: AcademicStageDto,
    pub kind: Option<GradeReportKindDto>,
    pub courses: Vec<CourseGradeDto>,
}

impl fmt::Debug for GradeReportDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GradeReportDto")
            .field("stage", &self.stage)
            .field("kind", &self.kind)
            .field("course_count", &self.courses.len())
            .finish()
    }
}

/// A successful grade-report read with source metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct GradeReportResultDto {
    pub data: GradeReportDto,
    pub metadata: ReadMetadataDto,
}

fn grade_report_result(value: ReadResult<GradeReport>) -> GradeReportResultDto {
    let (report, metadata) = value.into_parts();
    GradeReportResultDto {
        data: GradeReportDto {
            stage: report.stage().into(),
            kind: report.kind().map(Into::into),
            courses: report
                .courses()
                .iter()
                .map(|course| CourseGradeDto {
                    course_name: course.course_name().to_owned(),
                    credit: course.credit(),
                    grade: course.grade().to_owned(),
                    grade_point: course.grade_point(),
                    old_grade_point: course.old_grade_point(),
                    semester: course.semester().to_owned(),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// One examination entry in the stage-specific report.
#[derive(Clone, PartialEq, Eq)]
pub struct ExamDto {
    pub course_code: String,
    pub course_sequence: String,
    pub course_name: String,
    pub month: u8,
    pub day: u8,
    pub weekday: ExamWeekdayDto,
    pub schedule_label: String,
    pub location: String,
    pub department: Option<String>,
    pub category: Option<String>,
    pub instructor: Option<String>,
    pub headcount: Option<u32>,
}

impl fmt::Debug for ExamDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExamDto")
            .field("course_code_present", &!self.course_code.is_empty())
            .field("course_name_present", &!self.course_name.is_empty())
            .field("month", &self.month)
            .field("day", &self.day)
            .field("weekday", &self.weekday)
            .field("schedule_present", &!self.schedule_label.is_empty())
            .field("location_present", &!self.location.is_empty())
            .finish()
    }
}

/// A complete stage-specific examination report.
#[derive(Clone, PartialEq, Eq)]
pub struct ExamReportDto {
    pub stage: AcademicStageDto,
    pub exams: Vec<ExamDto>,
}

impl fmt::Debug for ExamReportDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExamReportDto")
            .field("stage", &self.stage)
            .field("exam_count", &self.exams.len())
            .finish()
    }
}

/// A successful exam-report read with source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExamReportResultDto {
    pub data: ExamReportDto,
    pub metadata: ReadMetadataDto,
}

fn exam_report_result(value: ReadResult<ExamReport>) -> ExamReportResultDto {
    let (report, metadata) = value.into_parts();
    ExamReportResultDto {
        data: ExamReportDto {
            stage: report.stage().into(),
            exams: report
                .exams()
                .iter()
                .map(|exam| ExamDto {
                    course_code: exam.course_code().to_owned(),
                    course_sequence: exam.course_sequence().to_owned(),
                    course_name: exam.course_name().to_owned(),
                    month: exam.month(),
                    day: exam.day(),
                    weekday: exam.weekday().into(),
                    schedule_label: exam.schedule_label().to_owned(),
                    location: exam.location().to_owned(),
                    department: exam.department().map(str::to_owned),
                    category: exam.category().map(str::to_owned),
                    instructor: exam.instructor().map(str::to_owned),
                    headcount: exam.headcount(),
                })
                .collect(),
        },
        metadata: ReadMetadataDto::from(&metadata),
    }
}

/// The intended use of a local campus-network profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkAccessMethodDto {
    Portal,
    SystemWifiEap,
    Unknown,
}

fn access_method(value: NetworkAccessMethodDto) -> Result<NetworkAccessMethod, SdkErrorDto> {
    match value {
        NetworkAccessMethodDto::Portal => Ok(NetworkAccessMethod::Portal),
        NetworkAccessMethodDto::SystemWifiEap => Ok(NetworkAccessMethod::SystemWifiEap),
        NetworkAccessMethodDto::Unknown => Err(SdkErrorDto {
            service: "network".to_owned(),
            code: "unsupported".to_owned(),
            retry_after_ms: None,
            diagnostic_id: uuid::Uuid::new_v4().to_string(),
        }),
    }
}

fn access_method_dto(value: NetworkAccessMethod) -> NetworkAccessMethodDto {
    match value {
        NetworkAccessMethod::Portal => NetworkAccessMethodDto::Portal,
        NetworkAccessMethod::SystemWifiEap => NetworkAccessMethodDto::SystemWifiEap,
        _ => NetworkAccessMethodDto::Unknown,
    }
}

/// Non-secret display and form fields for one saved local network profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkProfileDto {
    pub id: String,
    pub label: String,
    pub method: NetworkAccessMethodDto,
    pub has_saved_password: bool,
}

impl From<&NetworkProfileSummary> for NetworkProfileDto {
    fn from(value: &NetworkProfileSummary) -> Self {
        Self {
            id: value.id().as_str(),
            label: value.label().to_owned(),
            method: access_method_dto(value.method()),
            has_saved_password: value.has_saved_password(),
        }
    }
}

/// Fields explicitly requested to prepare a local application form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkProfileFillDto {
    pub id: String,
    pub label: String,
    pub username: String,
    pub method: NetworkAccessMethodDto,
    pub has_saved_password: bool,
}

/// A prepared, password-free profile reference scoped to its creating Client.
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(opaque))]
pub struct PreparedNetworkProfile {
    inner: PreparedNetworkInput,
}

impl PreparedNetworkProfile {
    /// Returns form fields only after the caller explicitly prepares a fill.
    /// Password material remains in Rust.
    pub fn form_fields(&self) -> NetworkProfileFillDto {
        let summary = self.inner.summary();
        NetworkProfileFillDto {
            id: summary.id().as_str(),
            label: summary.label().to_owned(),
            username: summary.username().to_owned(),
            method: access_method_dto(summary.method()),
            has_saved_password: summary.has_saved_password(),
        }
    }
}

/// A non-cloneable local handle for an explicitly requested password fill.
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(opaque))]
pub struct NetworkProfilePasswordHandle {
    inner: NetworkProfilePassword,
}

impl NetworkProfilePasswordHandle {
    /// Copies the password into a UI field only after the caller explicitly
    /// requests a fill. The Rust-owned source is zeroized when this handle is
    /// dropped.
    pub fn expose_for_form(&self) -> String {
        self.inner.expose_for_form().to_owned()
    }
}

impl fmt::Debug for NetworkProfilePasswordHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NetworkProfilePasswordHandle")
            .field("present", &true)
            .finish()
    }
}

/// User-configurable cache freshness TTL overrides (in seconds) across major
/// service categories.
///
/// Any `None` field falls back to the runtime's sensible default TTL.
/// Any `Some(secs)` value is clamped to `[60, 365 * 24 * 3600]` seconds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CacheTtlConfigDto {
    pub schedule_secs: Option<u64>,
    pub grades_secs: Option<u64>,
    pub exams_secs: Option<u64>,
    pub courses_secs: Option<u64>,
    pub announcements_secs: Option<u64>,
    pub live_balance_secs: Option<u64>,
    pub transactions_secs: Option<u64>,
    pub overview_secs: Option<u64>,
    pub news_secs: Option<u64>,
    pub news_detail_secs: Option<u64>,
    pub library_areas_secs: Option<u64>,
    pub classroom_buildings_secs: Option<u64>,
    pub electricity_remainder_secs: Option<u64>,
    pub electricity_history_secs: Option<u64>,
    pub campus_card_account_secs: Option<u64>,
    pub campus_card_transactions_secs: Option<u64>,
    pub hall_secs: Option<u64>,
    pub career_secs: Option<u64>,
    pub library_traffic_secs: Option<u64>,
    pub discover_lib_secs: Option<u64>,
    pub cloud_secs: Option<u64>,
    pub yuketang_secs: Option<u64>,
    pub mail_secs: Option<u64>,
    pub sports_secs: Option<u64>,
    pub stale_retention_secs: Option<u64>,
}

impl From<CacheTtlConfig> for CacheTtlConfigDto {
    fn from(value: CacheTtlConfig) -> Self {
        Self {
            schedule_secs: value.schedule_secs,
            grades_secs: value.grades_secs,
            exams_secs: value.exams_secs,
            courses_secs: value.courses_secs,
            announcements_secs: value.announcements_secs,
            live_balance_secs: value.live_balance_secs,
            transactions_secs: value.transactions_secs,
            overview_secs: value.overview_secs,
            news_secs: value.news_secs,
            news_detail_secs: value.news_detail_secs,
            library_areas_secs: value.library_areas_secs,
            classroom_buildings_secs: value.classroom_buildings_secs,
            electricity_remainder_secs: value.electricity_remainder_secs,
            electricity_history_secs: value.electricity_history_secs,
            campus_card_account_secs: value.campus_card_account_secs,
            campus_card_transactions_secs: value.campus_card_transactions_secs,
            hall_secs: value.hall_secs,
            career_secs: value.career_secs,
            library_traffic_secs: value.library_traffic_secs,
            discover_lib_secs: value.discover_lib_secs,
            cloud_secs: value.cloud_secs,
            yuketang_secs: value.yuketang_secs,
            mail_secs: value.mail_secs,
            sports_secs: value.sports_secs,
            stale_retention_secs: value.stale_retention_secs,
        }
    }
}

impl From<CacheTtlConfigDto> for CacheTtlConfig {
    fn from(value: CacheTtlConfigDto) -> Self {
        Self {
            schedule_secs: value.schedule_secs,
            grades_secs: value.grades_secs,
            exams_secs: value.exams_secs,
            courses_secs: value.courses_secs,
            announcements_secs: value.announcements_secs,
            live_balance_secs: value.live_balance_secs,
            transactions_secs: value.transactions_secs,
            overview_secs: value.overview_secs,
            news_secs: value.news_secs,
            news_detail_secs: value.news_detail_secs,
            library_areas_secs: value.library_areas_secs,
            classroom_buildings_secs: value.classroom_buildings_secs,
            electricity_remainder_secs: value.electricity_remainder_secs,
            electricity_history_secs: value.electricity_history_secs,
            campus_card_account_secs: value.campus_card_account_secs,
            campus_card_transactions_secs: value.campus_card_transactions_secs,
            hall_secs: value.hall_secs,
            career_secs: value.career_secs,
            library_traffic_secs: value.library_traffic_secs,
            discover_lib_secs: value.discover_lib_secs,
            cloud_secs: value.cloud_secs,
            yuketang_secs: value.yuketang_secs,
            mail_secs: value.mail_secs,
            sports_secs: value.sports_secs,
            stale_retention_secs: value.stale_retention_secs,
        }
    }
}

/// Reference maps owned by [`ClientHandle`], protected by a short-lived
/// `std::sync::RwLock` that is never held across `.await` points.
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(ignore))]
#[derive(Default)]
struct ClientHandleRefs {
    service_hall_phase_references: HashMap<String, WorkflowTaskRef>,
    service_hall_phase_reference_ids: HashMap<WorkflowTaskRef, String>,
    self_service_device_references: HashMap<String, DeviceRef>,
    news_source_references: HashMap<String, NewsSourceRef>,
    news_channel_references: HashMap<String, NewsChannelRef>,
    news_article_references: HashMap<String, ArticleRef>,
    news_subscription_references: HashMap<String, NewsSubscriptionRef>,
    learn_course_references: HashMap<String, CourseRef>,
    learn_homework_references: HashMap<String, HomeworkRef>,
    learn_course_file_references: HashMap<String, CourseFileRef>,
    library_references: HashMap<String, LibraryRef>,
    invoice_references: HashMap<String, InvoiceRef>,
    reserves_references: HashMap<String, ReservesRef>,
    assessment_references: HashMap<String, AssessmentRef>,
    library_floor_references: HashMap<String, FloorRef>,
    library_section_references: HashMap<String, SectionRef>,
    library_window_references: HashMap<String, SeatWindowRef>,
    library_availability_references: HashMap<String, LibraryAvailability>,
    library_seat_reference_ids: HashMap<SeatRef, String>,
    library_reservation_references: HashMap<String, LibraryReservationRef>,
    sports_slot_references: HashMap<String, SportsSlotRef>,
    sports_reservation_references: HashMap<String, SportsReservationRef>,
    classroom_building_references: HashMap<String, BuildingRef>,
}

impl ClientHandleRefs {
    fn clear_library_availability_descendants(&mut self) {
        self.library_availability_references.clear();
        self.library_seat_reference_ids.clear();
    }

    fn clear_library_window_descendants(&mut self) {
        self.library_window_references.clear();
        self.clear_library_availability_descendants();
    }

    fn clear_library_section_descendants(&mut self) {
        self.library_section_references.clear();
        self.clear_library_window_descendants();
    }

    fn clear_library_descendants(&mut self) {
        self.library_floor_references.clear();
        self.clear_library_section_descendants();
    }

    fn clear_learn_references(&mut self) {
        self.learn_course_references.clear();
        self.learn_homework_references.clear();
        self.learn_course_file_references.clear();
    }

    fn invalidate_auth_bound_references(&mut self) {
        self.service_hall_phase_references.clear();
        self.service_hall_phase_reference_ids.clear();
        self.self_service_device_references.clear();
        self.news_source_references.clear();
        self.news_channel_references.clear();
        self.news_article_references.clear();
        self.news_subscription_references.clear();
        self.clear_learn_references();
        self.library_references.clear();
        self.clear_library_descendants();
        self.library_reservation_references.clear();
        self.invoice_references.clear();
        self.reserves_references.clear();
        self.assessment_references.clear();
        self.sports_slot_references.clear();
        self.sports_reservation_references.clear();
        self.classroom_building_references.clear();
    }
}

/// One Flutter-owned handle over the public SDK's single Rust Client.
///
/// All methods take `&self` so Flutter Rust Bridge acquires only a shared read
/// lock on the opaque handle rather than serializing unrelated calls behind a
/// global exclusive write lock. Independent third-party/public operations (such
/// as laundry, water, and direct cache reads) bypass the authenticated runtime
/// mutex completely.
#[cfg_attr(feature = "ffi-bridge", flutter_rust_bridge::frb(opaque))]
pub struct ClientHandle {
    inner: std::sync::Arc<tokio::sync::Mutex<SdkClient>>,
    shared_transport: crate::CampusHttpTransport,
    service_cache: crate::service_cache::ServiceCache,
    local_read_hub: std::sync::Arc<crate::api::runtime::local_read::LocalReadHub>,
    refs: std::sync::Arc<std::sync::RwLock<ClientHandleRefs>>,
}

impl ClientHandle {
    /// Creates a Client without login or network activity. Explicitly saved
    /// Auth credentials, Identity snapshots and network profiles are written
    /// as separate readable JSON files under caller-selected directories.
    /// They are not encrypted, and no operating-system credential store is
    /// used.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cache_root: Option<String>,
        credential_storage_root: Option<String>,
        credential_storage_namespace: Option<String>,
        profile_storage_root: Option<String>,
        application_namespace: Option<String>,
        identity_session_root: Option<String>,
        identity_session_namespace: Option<String>,
        device_identity_seed: Option<String>,
    ) -> Result<Self, SdkErrorDto> {
        let profile_policy = match (profile_storage_root, application_namespace) {
            (None, None) => NetworkProfileStoragePolicy::MemoryOnly,
            (Some(root), Some(namespace)) => {
                NetworkProfileStoragePolicy::json_directory(PathBuf::from(root), namespace)?
            }
            _ => {
                let Err(error) = NetworkProfileStoragePolicy::json_directory("/", "") else {
                    unreachable!("empty application namespace must be rejected")
                };
                return Err(error.into());
            }
        };
        let credential_policy = match (credential_storage_root, credential_storage_namespace) {
            (None, None) => CredentialStoragePolicy::MemoryOnly,
            (Some(root), Some(namespace)) => CredentialStoragePolicy::JsonDirectory {
                root: PathBuf::from(root),
                namespace,
            },
            _ => {
                let Err(error) = NetworkProfileStoragePolicy::json_directory("/", "") else {
                    unreachable!("empty application namespace must be rejected")
                };
                return Err(error.into());
            }
        };
        let mut builder = ClientBuilder::default()
            .network_profile_storage(profile_policy)
            .credential_storage(credential_policy);
        if let Some(root) = cache_root {
            builder = builder.cache_policy(ClientCachePolicy::Directory(PathBuf::from(root)));
        }
        let identity_session_root = match (identity_session_root, identity_session_namespace) {
            (None, None) => None,
            (Some(root), None) => {
                let path = PathBuf::from(root);
                if !path.is_absolute()
                    || path
                        .components()
                        .any(|part| matches!(part, std::path::Component::ParentDir))
                {
                    let Err(error) = NetworkProfileStoragePolicy::json_directory("/", "") else {
                        unreachable!("invalid shared identity session root must be rejected")
                    };
                    return Err(error.into());
                }
                Some(path)
            }
            (Some(root), Some(namespace)) => {
                let scoped =
                    NetworkProfileStoragePolicy::json_directory(PathBuf::from(root), namespace)?;
                let NetworkProfileStoragePolicy::JsonDirectory { root, namespace } = scoped else {
                    unreachable!("the JSON-directory constructor returns its policy")
                };
                Some(
                    root.join("thukit")
                        .join("identity-session")
                        .join(namespace),
                )
            }
            _ => {
                let Err(error) = NetworkProfileStoragePolicy::json_directory("/", "") else {
                    unreachable!("empty application namespace must be rejected")
                };
                return Err(error.into());
            }
        };
        if let Some(root) = identity_session_root {
            builder =
                builder.identity_session_storage(IdentitySessionStoragePolicy::JsonDirectory(root));
        }
        if let Some(seed) = device_identity_seed {
            builder = builder.device_identity_seed(seed);
        }
        let inner = builder.build()?;
        let shared_transport = inner.shared_transport();
        let service_cache = inner.service_cache().clone();
        let local_read_hub = inner.local_read_hub();
        Ok(Self {
            inner: std::sync::Arc::new(tokio::sync::Mutex::new(inner)),
            shared_transport,
            service_cache,
            local_read_hub,
            refs: std::sync::Arc::new(std::sync::RwLock::new(ClientHandleRefs::default())),
        })
    }

    /// Returns the two independent Auth slots owned by this Client.

    fn lock_inner_sync(&self) -> tokio::sync::MutexGuard<'_, SdkClient> {
        if let Ok(guard) = self.inner.try_lock() {
            return guard;
        }
        if tokio::runtime::Handle::try_current()
            .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
        {
            tokio::task::block_in_place(|| self.inner.blocking_lock())
        } else {
            self.inner.blocking_lock()
        }
    }

    fn hall_lock_free(&self) -> crate::core::client_extra::HallClient<'_> {
        crate::core::client_extra::HallClient::from_transport(
            self.shared_transport.clone(),
            &self.service_cache,
        )
    }

    fn career_lock_free(&self) -> crate::core::client_extra::CareerClient<'_> {
        crate::core::client_extra::CareerClient::from_transport(
            self.shared_transport.clone(),
            &self.service_cache,
        )
    }

    fn library_traffic_lock_free(&self) -> crate::core::client_extra::LibraryTrafficClient<'_> {
        crate::core::client_extra::LibraryTrafficClient::from_transport(
            self.shared_transport.clone(),
            &self.service_cache,
        )
    }

    fn campus_bus_lock_free(&self) -> crate::core::client_extra::CampusBusClient<'_> {
        crate::core::client_extra::CampusBusClient::from_transport(
            self.shared_transport.clone(),
            &self.service_cache,
        )
    }
    fn try_read_service_cache_lock_free<T>(
        &self,
        scope: &crate::service_cache::CacheScope,
        key: &str,
        tier: crate::service_cache::CacheTier,
        service: crate::error::Service,
        policy: ReadPolicyDto,
    ) -> Result<Option<ReadResult<T>>, SdkErrorDto>
    where
        T: serde::de::DeserializeOwned + serde::Serialize + Clone,
    {
        match policy {
            ReadPolicyDto::CacheOnly => {
                if let Some(hit) = self.service_cache.read_cached::<T>(scope, key, tier) {
                    Ok(Some(hit))
                } else {
                    Err(crate::error::Error::new(service, crate::error::ErrorCode::CacheMiss).into())
                }
            }
            ReadPolicyDto::PreferFreshCache => {
                if let Some(hit) = self.service_cache.read_cached::<T>(scope, key, tier) {
                    if hit.metadata().freshness() == CacheFreshness::Fresh {
                        return Ok(Some(hit));
                    }
                }
                Ok(None)
            }
            ReadPolicyDto::Refresh | ReadPolicyDto::RefreshOrCached => Ok(None),
        }
    }

    pub fn auth_status(&self) -> AuthStatusDto {
        let mut inner = self.lock_inner_sync();
        map_auth_status(inner.auth().status(), inner.runtime())
    }

    /// Reads a validated, account-bound campus day. CacheOnly performs no
    /// network request and a missing cache yields an explicit CacheMiss.
    pub async fn overview_day(
        &self,
        date: String,
        policy: ReadPolicyDto,
    ) -> Result<DailyOverviewResultDto, SdkErrorDto> {
        let parsed = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map_err(|_| invalid_input("overview"))?;
        if parsed.to_string() != date {
            return Err(invalid_input("overview"));
        }
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_overview_day(parsed, require_fresh) {
                Ok(Some((dto, cache_source))) => {
                    if let Ok(mapped) = crate::overview_api::map_overview(
                        dto,
                        parsed,
                        cache_source,
                        policy.into(),
                    ) {
                        return Ok(daily_overview_result(mapped));
                    }
                    if matches!(policy, ReadPolicyDto::CacheOnly) {
                        return Err(crate::error::Error::new(
                            crate::error::Service::Overview,
                            crate::error::ErrorCode::CacheMiss,
                        )
                        .into());
                    }
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Overview,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::Overview).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner.overview().day(parsed, policy.into()).await?;
        Ok(daily_overview_result(result))
    }

    /// Loads account-scoped dashboard and location preferences. This is a
    /// local read and never contacts a campus service.
    pub fn load_experience_preferences(&self) -> Result<ExperiencePreferencesDto, SdkErrorDto> {
        self.local_read_hub
            .load_experience_preferences()
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Saves validated dashboard and location preferences to this Client's
    /// verified Identity account. This is a local write and never sends a
    /// request to a campus service.
    pub fn save_experience_preferences(
        &self,
        preferences: ExperiencePreferencesDto,
    ) -> Result<ExperiencePreferencesDto, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        inner
            .save_experience_preferences(preferences.into())
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Reads the current Identity second-factor interaction without starting
    /// or replaying a login operation.
    pub fn identity_interaction(&self) -> Result<Option<IdentityLoginResultDto>, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let interaction = inner.auth().identity().interaction()?;
        Ok(interaction.map(|outcome| map_identity_outcome(&mut inner, outcome)))
    }

    /// Revalidates an explicitly restored Identity session. A fresh Client
    /// returns its current signed-out state without network I/O.
    pub async fn identity_revalidate_restored_session(
        &self,
    ) -> Result<AuthStatusDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let state = inner.auth().status().identity().state();
        let was_recoverable = matches!(
            state,
            AccountAuthState::RestoredUnverified | AccountAuthState::Expired
        ) && !inner.runtime().session_recovery_requires_login();
        if was_recoverable {
            self.invalidate_auth_bound_references();
        }
        let status = inner
            .auth()
            .identity()
            .revalidate_restored_session()
            .await?;
        Ok(map_auth_status(status, inner.runtime()))
    }

    /// Reads online service-hall pending tasks through this Client's shared
    /// Runtime and with an explicit cache policy.
    pub async fn service_hall_pending(
        &self,
        policy: ServiceHallReadPolicyDto,
    ) -> Result<ServiceHallPendingResultDto, SdkErrorDto> {
        if matches!(
            policy,
            ServiceHallReadPolicyDto::CacheOnly | ServiceHallReadPolicyDto::PreferFreshCache
        ) {
            let require_fresh = matches!(policy, ServiceHallReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_thos_pending(require_fresh) {
                Ok(Some(hit)) => return Ok(service_hall_pending_result(hit)),
                Ok(None) if matches!(policy, ServiceHallReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::ServiceHall,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ServiceHallReadPolicyDto::CacheOnly) => {
                    return Err(failure
                        .into_sdk_error(crate::error::Service::ServiceHall)
                        .into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner.service_hall().pending(policy.into()).await?;
        Ok(service_hall_pending_result(result))
    }

    /// Reads the complete online service-hall catalogue through the same
    /// Client and with an explicit cache policy.
    pub async fn service_hall_services(
        &self,
        policy: ServiceHallReadPolicyDto,
    ) -> Result<ServiceHallDirectoryResultDto, SdkErrorDto> {
        if matches!(
            policy,
            ServiceHallReadPolicyDto::CacheOnly | ServiceHallReadPolicyDto::PreferFreshCache
        ) {
            let require_fresh = matches!(policy, ServiceHallReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_thos_services(require_fresh) {
                Ok(Some((dto, cache_source))) => {
                    let mapped =
                        crate::client::map_service_hall_directory_with_source(dto, cache_source)?;
                    return Ok(service_hall_directory_result(mapped));
                }
                Ok(None) if matches!(policy, ServiceHallReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::ServiceHall,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ServiceHallReadPolicyDto::CacheOnly) => {
                    return Err(failure
                        .into_sdk_error(crate::error::Service::ServiceHall)
                        .into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner.service_hall().services(policy.into()).await?;
        Ok(service_hall_directory_result(result))
    }

    /// Reads one fixed service-hall task view. Phase references remain
    /// opaque, short-lived, and bound to this ClientHandle.
    pub async fn service_hall_tasks(
        &self,
        view: ServiceHallTaskViewDto,
        policy: ServiceHallReadPolicyDto,
    ) -> Result<ServiceHallTaskListResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let view = TaskView::try_from(view)?;
        let result = inner.service_hall().tasks(view, policy.into()).await?;
        let mut refs = self.refs.write().expect("refs");
        let refs = &mut *refs;
        Ok(service_hall_task_list_result(
            result,
            policy,
            &mut refs.service_hall_phase_references,
            &mut refs.service_hall_phase_reference_ids,
        ))
    }

    /// Reads stage details for a phase-list entry previously returned by this
    /// ClientHandle. Raw service selectors never cross the bridge.
    pub async fn service_hall_phase_details(
        &self,
        reference_id: String,
        policy: ServiceHallReadPolicyDto,
    ) -> Result<ServiceHallPhaseDetailsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.read().expect("refs").service_hall_phase_references
            .get(&reference_id)
            .cloned()
        else {
            return Err(context_mismatch("service_hall"));
        };
        let result = inner
            .service_hall()
            .phase_details(&reference, policy.into())
            .await?;
        Ok(service_hall_phase_details_result(result))
    }

    /// Reads the approval history timeline for one THOS task (`proc_inst_id`).
    pub async fn service_hall_task_history_json(
        &self,
        proc_inst_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .service_hall()
            .task_history(proc_inst_id)
            .await?;
        serialize_portal_json(&value)
    }

    /// Reads the authenticated user's collected (favorited) THOS services.
    pub async fn service_hall_collected_services_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.service_hall().collected_services().await?;
        serialize_portal_json(&value)
    }

    /// Reads THOS service directory filter metadata (units, categories, scenes, recent searches).
    pub async fn service_hall_filter_metadata_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.service_hall().filter_metadata().await?;
        serialize_portal_json(&value)
    }

    /// Reads the pre-application reminder info for one THOS service.
    pub async fn service_hall_service_reminder_json(
        &self,
        service_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .service_hall()
            .service_reminder(service_id)
            .await?;
        serialize_portal_json(&value)
    }

    /// Collects or uncollects a THOS service.
    pub async fn service_hall_set_service_collected(
        &self,
        service_id: String,
        collected: bool,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .service_hall()
            .set_service_collected(service_id, collected)
            .await?;
        Ok(())
    }

    /// Aborts (withdraws) an active THOS application.
    pub async fn service_hall_abort_task(
        &self,
        proc_inst_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner.service_hall().abort_task(proc_inst_id).await?;
        Ok(())
    }

    /// Deletes a THOS draft.
    pub async fn service_hall_delete_draft(
        &self,
        proc_inst_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner.service_hall().delete_draft(proc_inst_id).await?;
        Ok(())
    }

    /// Marks one THOS unread copy item as read.
    pub async fn service_hall_mark_unread_read(
        &self,
        proc_inst_id: String,
        workitem_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .service_hall()
            .mark_unread_read(proc_inst_id, workitem_id)
            .await?;
        Ok(())
    }

    /// Marks all THOS unread copy items as read.
    pub async fn service_hall_mark_all_unread_read(&self) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner.service_hall().mark_all_unread_read().await?;
        Ok(())
    }

    /// Submits a service evaluation (1..=5 stars; content required when score <= 3).
    pub async fn service_hall_submit_service_comment(
        &self,
        service_id: String,
        proc_inst_id: String,
        score: u32,
        content: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .service_hall()
            .submit_service_comment(service_id, proc_inst_id, score, content)
            .await?;
        Ok(())
    }

    /// Reads the current INFO source and channel directory. Returned selectors
    /// are random handles scoped to this ClientHandle and catalog generation.
    pub async fn news_catalog(&self) -> Result<NewsCatalogResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.news().catalog().await?;
        let mut refs = self.refs.write().expect("refs");
        let refs = &mut *refs;
        Ok(news_catalog_result(
            result,
            &mut refs.news_source_references,
            &mut refs.news_channel_references,
        ))
    }

    /// Reads a validated INFO news list page with optional catalog references.
    pub async fn news_articles(
        &self,
        page: u32,
        page_size: u32,
        source_reference_id: Option<String>,
        channel_reference_id: Option<String>,
        policy: ReadPolicyDto,
    ) -> Result<NewsPageResultDto, SdkErrorDto> {
        let source = source_reference_id
            .map(|id| {
                self.refs
                    .read()
                    .expect("refs")
                    .news_source_references
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| context_mismatch("news"))
            })
            .transpose()?;
        let channel = channel_reference_id
            .map(|id| {
                self.refs
                    .read()
                    .expect("refs")
                    .news_channel_references
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| context_mismatch("news"))
            })
            .transpose()?;
        let mut query = NewsQuery::list(page, page_size)?;
        if let Some(source) = source.as_ref() {
            query = query.with_source(source)?;
        }
        if let Some(channel) = channel.as_ref() {
            query = query.with_channel(channel)?;
        }
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let filter_gen = self.local_read_hub.news_filter_generation();
            let client_id = self.local_read_hub.instance_id();
            if !source
                .as_ref()
                .is_none_or(|r| r.belongs_to(client_id, filter_gen))
                || !channel
                    .as_ref()
                    .is_none_or(|r| r.belongs_to(client_id, filter_gen))
            {
                return Err(context_mismatch("news"));
            }
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_info_news(
                page,
                page_size,
                source.as_ref().map(|r| r.id()),
                channel.as_ref().map(|r| r.id()),
                require_fresh,
            ) {
                Ok(Some((dto, cache_source, owner_id, link_gen))) => {
                    let observed_at = dto
                        .generated_at
                        .as_deref()
                        .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
                        .map(|v| v.with_timezone(&chrono::Utc));
                    let freshness = match dto.status.as_deref() {
                        Some("ready") => Some(CacheFreshness::Fresh),
                        Some("stale") => Some(CacheFreshness::Stale),
                        _ => None,
                    };
                    if let (Some(observed_at), Some(freshness)) = (observed_at, freshness) {
                        let metadata = ReadMetadata::new(
                            cache_source,
                            freshness,
                            observed_at,
                            ReadCoverage::Complete,
                            None,
                        );
                        let items: Vec<NewsArticle> = dto
                            .items
                            .into_iter()
                            .map(|item| {
                                NewsArticle::new(
                                    ArticleRef::new(owner_id, link_gen, item.id),
                                    item.title,
                                    item.published_at,
                                    item.source,
                                    item.topped,
                                    item.channel,
                                    item.favorited,
                                )
                            })
                            .collect();
                        let result = ReadResult::new(NewsPage::new(query.page(), items), metadata);
                        return Ok(news_page_result(
                            result,
                            &mut self.refs.write().expect("refs").news_article_references,
                        ));
                    }
                    if matches!(policy, ReadPolicyDto::CacheOnly) {
                        return Err(crate::error::Error::new(
                            crate::error::Service::News,
                            crate::error::ErrorCode::CacheMiss,
                        )
                        .into());
                    }
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::News,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::News).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner.news().articles(query, policy.into()).await?;
        Ok(news_page_result(
            result,
            &mut self.refs.write().expect("refs").news_article_references,
        ))
    }

    /// Searches INFO news using a caller-provided term and optional channel
    /// reference. Query validation and the requested cache policy stay in Rust.
    pub async fn news_search(
        &self,
        page: u32,
        keyword: String,
        channel_reference_id: Option<String>,
        exact_match: bool,
        policy: ReadPolicyDto,
    ) -> Result<NewsPageResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let channel = channel_reference_id
            .map(|id| {
                self.refs.read().expect("refs").news_channel_references
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| context_mismatch("news"))
            })
            .transpose()?;
        let mut query = NewsQuery::search(page, keyword)?;
        if let Some(channel) = channel.as_ref() {
            query = query.with_search_channel(channel)?;
        }
        query = query.exact_match(exact_match)?;
        let result = inner.news().articles(query, policy.into()).await?;
        Ok(news_page_result(result, &mut self.refs.write().expect("refs").news_article_references))
    }

    /// Reads detail only for an article reference returned by this Client's
    /// current page. The FFI identifier never contains the upstream article ID.
    pub async fn news_article(
        &self,
        reference_id: String,
        policy: ReadPolicyDto,
    ) -> Result<ArticleDetailResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.read().expect("refs").news_article_references.get(&reference_id).cloned() else {
            return Err(context_mismatch("news"));
        };
        let result = inner.news().article(&reference, policy.into()).await?;
        Ok(article_detail_result(result))
    }

    /// Reads all current-account favorites after Rust proves bounded pagination
    /// complete. The returned article references are bound to this Client.
    pub async fn news_favorites(&self) -> Result<NewsFavoritesResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.news().favorites().await?;
        Ok(news_favorites_result(
            result,
            &mut self.refs.write().expect("refs").news_article_references,
        ))
    }

    /// Reads the current Identity account's INFO subscriptions and replaces
    /// handles returned by any earlier subscription-list read.
    pub async fn news_subscriptions(&self) -> Result<NewsSubscriptionsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.news().subscriptions().await?;
        Ok(news_subscriptions_result(
            result,
            &mut self.refs.write().expect("refs").news_subscription_references,
        ))
    }

    /// Reads one page selected by a handle from this Client's latest
    /// subscription list.
    pub async fn news_subscription_articles(
        &self,
        reference_id: String,
        page: u32,
    ) -> Result<NewsPageResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.read().expect("refs").news_subscription_references
            .get(&reference_id)
            .cloned()
        else {
            return Err(context_mismatch("news"));
        };
        let result = inner
            .news()
            .subscription_articles(&reference, page)
            .await?;
        Ok(news_page_result(result, &mut self.refs.write().expect("refs").news_article_references))
    }

    /// Adds one article from this Client's current news page to the account's
    /// favorites.
    ///
    /// The handle is consumed before dispatch, so a write whose outcome is
    /// unconfirmed — reported as `outcome_unconfirmed` — cannot be sent again
    /// through this Client.  Only a fresh page read makes the article
    /// writable again, and the account's own favorites read says what it now
    /// holds.
    pub async fn news_add_favorite(&self, reference_id: String) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.write().expect("refs").news_article_references.remove(&reference_id) else {
            return Err(context_mismatch("news"));
        };
        inner
            .news()
            .add_favorite(&reference)
            .await
            .map_err(SdkErrorDto::from)
    }

    /// Removes one article from this Client's current news page from the
    /// account's favorites. The handle is consumed exactly as
    /// [`Self::news_add_favorite`] does and for the same reason.
    pub async fn news_remove_favorite(&self, reference_id: String) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.write().expect("refs").news_article_references.remove(&reference_id) else {
            return Err(context_mismatch("news"));
        };
        inner
            .news()
            .remove_favorite(&reference)
            .await
            .map_err(SdkErrorDto::from)
    }

    /// Adds one subscription rule naming a channel, a source, or both, each
    /// taken from handles this Client returned from its latest catalog read.
    ///
    /// The same condition is not sent twice without a fresh subscription read
    /// in between: the service stores a second identical rule rather than
    /// deduplicating it, so the repeat is refused inside Rust before any
    /// request is built.
    pub async fn news_add_subscription(
        &self,
        channel_reference_id: Option<String>,
        source_reference_id: Option<String>,
        keyword: Option<String>,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let channel = channel_reference_id
            .map(|id| {
                self.refs.read().expect("refs").news_channel_references
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| context_mismatch("news"))
            })
            .transpose()?;
        let source = source_reference_id
            .map(|id| {
                self.refs.read().expect("refs").news_source_references
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| context_mismatch("news"))
            })
            .transpose()?;
        inner
            .news()
            .add_subscription(channel.as_ref(), source.as_ref(), keyword.as_deref())
            .await
            .map_err(SdkErrorDto::from)
    }

    /// Removes one subscription rule selected from this Client's latest
    /// subscription list. The handle is consumed before dispatch.
    pub async fn news_remove_subscription(
        &self,
        reference_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.write().expect("refs").news_subscription_references.remove(&reference_id) else {
            return Err(context_mismatch("news"));
        };
        inner
            .news()
            .remove_subscription(&reference)
            .await
            .map_err(SdkErrorDto::from)
    }

    /// Reads the complete schedule for the Runtime-selected semester.
    pub async fn registrar_semester_schedule(
        &self,
    ) -> Result<SemesterScheduleResultDto, SdkErrorDto> {
        self.registrar_semester_schedule_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads the verified grade report for the authenticated academic stage.
    pub async fn registrar_grades(&self) -> Result<GradeReportResultDto, SdkErrorDto> {
        self.registrar_grades_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads the verified grade report for a chosen official Registrar source.
    pub async fn registrar_grades_by_source(
        &self,
        source: GradeSourceDto,
    ) -> Result<GradeReportResultDto, SdkErrorDto> {
        self.registrar_grades_by_source_with_policy(source, ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads the complete examination report for the authenticated stage.
    pub async fn registrar_exams(&self) -> Result<ExamReportResultDto, SdkErrorDto> {
        self.registrar_exams_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads Learn's current and following academic terms through this Client.
    pub async fn calendar_learn_terms(
        &self,
    ) -> Result<LearnTermCalendarResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.calendar().learn_terms().await?;
        Ok(learn_term_calendar_result(result))
    }

    /// Reads a verified school-calendar image using fixed semester/language
    /// enums and an optional bounded year.
    pub async fn calendar_school_image(
        &self,
        year: Option<u32>,
        semester: SchoolCalendarSemesterDto,
        language: SchoolCalendarLanguageDto,
    ) -> Result<SchoolCalendarImageResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let semester = match semester {
            SchoolCalendarSemesterDto::Autumn => SchoolCalendarSemester::Autumn,
            SchoolCalendarSemesterDto::Spring => SchoolCalendarSemester::Spring,
            SchoolCalendarSemesterDto::Unknown => return Err(invalid_input("calendar")),
        };
        let language = match language {
            SchoolCalendarLanguageDto::Chinese => SchoolCalendarLanguage::Chinese,
            SchoolCalendarLanguageDto::English => SchoolCalendarLanguage::English,
            SchoolCalendarLanguageDto::Unknown => return Err(invalid_input("calendar")),
        };
        let query = match year {
            Some(year) => SchoolCalendarQuery::for_year(year, semester, language)?,
            None => SchoolCalendarQuery::latest(semester, language),
        };
        let result = inner.calendar().school_calendar(query).await?;
        Ok(school_calendar_image_result(result))
    }

    /// Reads the verified current Learn course catalog. A successful read
    /// replaces course references and invalidates dependent homework/file refs.
    pub async fn learn_courses(&self) -> Result<LearnCourseCatalogResultDto, SdkErrorDto> {
        self.learn_courses_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads announcements for a course returned by this Client's latest
    /// course-directory observation.
    pub async fn learn_announcements(
        &self,
        course_reference_id: String,
    ) -> Result<LearnAnnouncementsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(course) = self.refs.read().expect("refs").learn_course_references
            .get(&course_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("learn"));
        };
        let result = inner.learn().announcements(&course).await?;
        Ok(learn_announcements_result(result))
    }

    /// Reads all homework buckets for a course selected from this Client's
    /// current catalog. A successful read replaces previous homework handles.
    pub async fn learn_homework(
        &self,
        course_reference_id: String,
    ) -> Result<LearnHomeworkListResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(course) = self.refs.read().expect("refs").learn_course_references
            .get(&course_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("learn"));
        };
        let result = inner.learn().homework(&course).await?;
        Ok(learn_homework_list_result(
            result,
            &course,
            &mut self.refs.write().expect("refs").learn_homework_references,
        ))
    }

    /// Reads detail for one assignment from this Client's latest homework list.
    pub async fn learn_homework_detail(
        &self,
        homework_reference_id: String,
    ) -> Result<LearnHomeworkDetailResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(homework) = self.refs.read().expect("refs").learn_homework_references
            .get(&homework_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("learn"));
        };
        let result = inner.learn().homework_detail(&homework).await?;
        Ok(learn_homework_detail_result(result))
    }

    /// Reads the course's homework grade summary and itemized assignments
    /// (scores, grade levels, grader names, and teacher comments).
    pub async fn learn_homework_grades(
        &self,
        course_reference_id: String,
    ) -> Result<LearnHomeworkGradeReportResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(course) = self.refs.read().expect("refs").learn_course_references
            .get(&course_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("learn"));
        };
        let result = inner.learn().homework_grades(&course).await?;
        Ok(learn_homework_grades_result(
            result,
            &course,
            &mut self.refs.write().expect("refs").learn_homework_references,
        ))
    }

    /// Reads the bounded course-file list selected by a current course ref.
    /// Successful results replace the prior file references.
    pub async fn learn_files(
        &self,
        course_reference_id: String,
    ) -> Result<LearnCourseFilesResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(course) = self.refs.read().expect("refs").learn_course_references
            .get(&course_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("learn"));
        };
        let result = inner.learn().files(&course).await?;
        Ok(learn_course_files_result(
            result,
            &course,
            &mut self.refs.write().expect("refs").learn_course_file_references,
        ))
    }

    /// Reads verified file-category labels for a current course reference.
    pub async fn learn_file_categories(
        &self,
        course_reference_id: String,
    ) -> Result<LearnCourseFileCategoriesResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(course) = self.refs.read().expect("refs").learn_course_references
            .get(&course_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("learn"));
        };
        let result = inner.learn().file_categories(&course).await?;
        Ok(learn_course_file_categories_result(result))
    }

    /// Reads the live discussion list for a current course reference.
    pub async fn learn_discussions(
        &self,
        course_reference_id: String,
    ) -> Result<LearnCourseDiscussionsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(course) = self.refs.read().expect("refs").learn_course_references
            .get(&course_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("learn"));
        };
        let result = inner.learn().discussions(&course).await?;
        Ok(learn_course_discussions_result(result))
    }

    /// Reads one Learn course discussion topic and its replies.
    pub async fn learn_discussion_detail(
        &self,
        course_id: String,
        discussion_selector: String,
    ) -> Result<LearnDiscussionDetailDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let detail = inner
            .learn()
            .discussion_detail(&course_id, &discussion_selector)
            .await?;
        Ok(LearnDiscussionDetailDto {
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
                .map(|r| LearnDiscussionReplyDto {
                    selector: r.selector,
                    floor: r.floor,
                    author_name: r.author_name,
                    published_at: r.published_at,
                    content: r.content,
                })
                .collect(),
        })
    }

    /// Saves a file selected from this Client's latest file read to an
    /// explicitly chosen destination. Rust validates the path and refuses
    /// to overwrite an existing file.
    pub async fn learn_save_file(
        &self,
        file_reference_id: String,
        destination_path: String,
    ) -> Result<SavedLearnCourseFileDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(file) = self.refs.read().expect("refs").learn_course_file_references
            .get(&file_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("learn"));
        };
        let saved = inner
            .learn()
            .save_file(&file, PathBuf::from(destination_path))
            .await?;
        Ok(saved_learn_course_file(saved))
    }

    /// Reads library locations through this Client's shared Runtime.
    pub async fn library_directory(&self) -> Result<LibraryDirectoryResultDto, SdkErrorDto> {
        self.library_directory_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads floors for a location from this Client's latest library directory.
    pub async fn library_floors(
        &self,
        library_reference_id: String,
    ) -> Result<LibraryFloorsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(library) = self.refs.read().expect("refs").library_references.get(&library_reference_id).cloned() else {
            return Err(context_mismatch("library"));
        };
        let result = inner.library().floors(&library).await?;
        let mut refs = self.refs.write().expect("refs");
        let refs = &mut *refs;
        refs.library_floor_references.clear();
        refs.clear_library_section_descendants();
        Ok(library_floors_result(
            result,
            &mut refs.library_floor_references,
        ))
    }

    /// Reads sections for today or tomorrow from a current floor reference.
    pub async fn library_sections(
        &self,
        floor_reference_id: String,
        day: LibraryDayDto,
    ) -> Result<LibrarySectionsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let day = match day {
            LibraryDayDto::Today => LibraryDay::Today,
            LibraryDayDto::Tomorrow => LibraryDay::Tomorrow,
            LibraryDayDto::Unknown => return Err(invalid_input("library")),
        };
        let Some(floor) = self.refs.read().expect("refs").library_floor_references
            .get(&floor_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("library"));
        };
        let result = inner.library().sections(&floor, day).await?;
        let mut refs = self.refs.write().expect("refs");
        let refs = &mut *refs;
        refs.library_section_references.clear();
        refs.clear_library_window_descendants();
        Ok(library_sections_result(
            result,
            &mut refs.library_section_references,
        ))
    }

    /// Reads opening windows for a section from the latest section response.
    pub async fn library_time_windows(
        &self,
        section_reference_id: String,
    ) -> Result<LibraryTimeWindowsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(section) = self.refs.read().expect("refs").library_section_references
            .get(&section_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("library"));
        };
        let result = inner.library().time_windows(&section).await?;
        let mut refs = self.refs.write().expect("refs");
        let refs = &mut *refs;
        refs.library_window_references.clear();
        refs.clear_library_availability_descendants();
        Ok(library_time_windows_result(
            result,
            &mut refs.library_window_references,
        ))
    }

    /// Reads live seats for one current opening-window reference.
    pub async fn library_seats(
        &self,
        window_reference_id: String,
    ) -> Result<LibraryAvailabilityResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(window) = self.refs.read().expect("refs").library_window_references
            .get(&window_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("library"));
        };
        let result = inner.library().seats(&window).await?;
        let mut refs = self.refs.write().expect("refs");
        let refs = &mut *refs;
        refs.clear_library_availability_descendants();
        Ok(library_availability_result(
            result,
            &mut refs.library_availability_references,
            &mut refs.library_seat_reference_ids,
        ))
    }

    /// Reads socket states for the seats in a prior availability result.
    pub async fn library_sockets(
        &self,
        availability_reference_id: String,
    ) -> Result<LibrarySocketsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(availability) = self.refs.read().expect("refs").library_availability_references
            .get(&availability_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("library"));
        };
        let result = inner.library().sockets(&availability).await?;
        library_sockets_result(result, &self.refs.read().expect("refs").library_seat_reference_ids)
    }

    /// Reads the account's own reservation list and replaces its handles.
    ///
    /// A returned handle is usable for one cancellation through this Client.
    /// A row the service printed without a cancellation control has no handle,
    /// which is the service's own statement about that reservation rather than
    /// a read failure.
    pub async fn library_reservations(
        &self,
    ) -> Result<LibraryReservationsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.library().reservations().await?;
        Ok(library_reservations_result(
            result,
            &mut self.refs.write().expect("refs").library_reservation_references,
        ))
    }

    /// Reserves one seat of a current opening window.
    ///
    /// Both handles must come from this Client's latest reads of the same
    /// section: the Runtime re-checks the window against the section it
    /// confirmed and the seat against the inventory it read for that window.
    ///
    /// The seat handle is consumed before dispatch, so a reservation whose
    /// outcome is unconfirmed — reported as `outcome_unconfirmed` — cannot be
    /// sent again through this Client. Only a fresh seat read makes the seat
    /// reservable again, and the account's own reservation list says what it now
    /// holds.
    pub async fn library_reserve(
        &self,
        window_reference_id: String,
        seat_reference_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(window) = self.refs.read().expect("refs").library_window_references
            .get(&window_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("library"));
        };
        // The seat handle is taken out of the map rather than borrowed: after
        // this call the same handle can never dispatch a second reservation.
        let Some(seat) = self.refs.read().expect("refs").library_seat_reference_ids
            .iter()
            .find_map(|(seat, id)| (*id == seat_reference_id).then(|| seat.clone()))
        else {
            return Err(context_mismatch("library"));
        };
        self.refs.write().expect("refs").library_seat_reference_ids.remove(&seat);
        inner
            .library()
            .reserve(&window, &seat)
            .await
            .map_err(SdkErrorDto::from)
    }

    /// Cancels one reservation from this Client's latest reservation list.
    ///
    /// The handle is consumed before dispatch for the same reason
    /// [`Self::library_reserve`] consumes the seat: a cancellation whose result
    /// is unconfirmed must not be sent twice.
    pub async fn library_cancel(
        &self,
        reservation_reference_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.write().expect("refs").library_reservation_references
            .remove(&reservation_reference_id)
        else {
            return Err(context_mismatch("library"));
        };
        inner
            .library()
            .cancel(&reference)
            .await
            .map_err(SdkErrorDto::from)
    }

    /// Reads the classroom building directory and replaces its references.
    pub async fn classroom_buildings(
        &self,
    ) -> Result<ClassroomBuildingsResultDto, SdkErrorDto> {
        self.classroom_buildings_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads one building's weekly room matrix. A missing week selects the
    /// source-provided building default; supplied weeks are validated first.
    pub async fn classroom_availability(
        &self,
        building_reference_id: String,
        week: Option<u32>,
    ) -> Result<ClassroomAvailabilityResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let selection = match week {
            None => ClassroomWeekSelection::BuildingDefault,
            Some(value) => ClassroomWeek::new(value)
                .map(ClassroomWeekSelection::Week)
                .ok_or_else(|| invalid_input("classrooms"))?,
        };
        let Some(building) = self.refs.read().expect("refs").classroom_building_references
            .get(&building_reference_id)
            .cloned()
        else {
            return Err(context_mismatch("classrooms"));
        };
        let result = inner
            .classrooms()
            .availability(&building, selection)
            .await?;
        Ok(classroom_availability_result(result))
    }

    /// Returns a one-shot campus-card interaction requested by a prior read.
    pub fn campus_card_pending_interaction(&self) -> Option<CampusCardInteractionDto> {
        let mut inner = self.lock_inner_sync();
        inner
            .campus_card()
            .pending_interaction()
            .map(Into::into)
    }

    /// Reads the current campus-card account through the shared Runtime.
    pub async fn campus_card_account(&self) -> Result<CampusCardAccountResultDto, SdkErrorDto> {
        self.campus_card_account_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads a complete transaction range of at most 31 campus days.
    pub async fn campus_card_transactions(
        &self,
        start_date: String,
        end_date: String,
        transaction_type: CampusCardTransactionTypeDto,
    ) -> Result<CampusCardTransactionsResultDto, SdkErrorDto> {
        self.campus_card_transactions_with_policy(
            start_date,
            end_date,
            transaction_type,
            ReadPolicyDto::PreferFreshCache,
        )
        .await
    }

    /// Submits the target-specific campus-card password requested by the
    /// current Client. Rust consumes and zeroizes the one-shot input.
    pub async fn campus_card_submit_password(
        &self,
        password: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .campus_card()
            .submit_password(CampusCardPasswordRequest::new(password))
            .await?;
        Ok(())
    }

    /// Cancels the pending card password prompt without sending a request.
    pub fn campus_card_cancel_password_challenge(&self) -> bool {
        let mut inner = self.lock_inner_sync();
        inner.campus_card().cancel_password_challenge()
    }

    /// Reads the current dorm-electricity remainder.
    pub async fn electricity_remainder(
        &self,
    ) -> Result<ElectricityRemainderResultDto, SdkErrorDto> {
        self.electricity_remainder_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads the complete validated dorm-electricity payment history.
    pub async fn electricity_payment_history(
        &self,
    ) -> Result<ElectricityPaymentHistoryResultDto, SdkErrorDto> {
        self.electricity_payment_history_with_policy(ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads the validated physical-education test report.  The service's own
    /// "no result" answer is reported as `no_result`, not as an error.
    pub async fn physical_exam_result(&self) -> Result<PhysicalExamResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.physical_exam().result().await?;
        Ok(physical_exam_result(result))
    }

    /// Reads the degree-program completion report.  The report is read live on
    /// every call; there is no cached fallback to mistake for a current one.
    pub async fn program_completion_result(
        &self,
    ) -> Result<ProgramCompletionResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.program().completion().await?;
        Ok(program_completion_result(result))
    }

    /// Reads one sports venue's limits, configured phone number, and slot list
    /// for one `YYYY-MM-DD` date.  `gym_id` and `item_id` must be digit strings
    /// and `date` a real calendar day; anything else is refused in Rust before
    /// any request.
    ///
    /// This is also the read that mints the slot handles: each slot the venue
    /// offers for online booking gets a fresh `selector`, and a
    /// [`SportsResourceDto`] without one cannot be ordered at all.  Any newer
    /// read of this venue replaces the whole set, so an older handle stops
    /// working rather than booking against a slot list the venue has moved on
    /// from.
    pub async fn sports_resources_result(
        &self,
        gym_id: String,
        item_id: String,
        date: String,
    ) -> Result<SportsResourcesResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner
            .sports()
            .resources(&gym_id, &item_id, &date)
            .await?;
        self.replace_sports_slot_references(&result);
        Ok(sports_resources_result(result))
    }

    /// Reads the account's unpaid sports reservations followed by its paid
    /// ones.
    ///
    /// This is also the read that mints the withdrawal handles: each row the
    /// venue printed with a cancellation control gets a fresh `selector`, and a
    /// [`SportsReservationRecordDto`] without one cannot be withdrawn.  Any
    /// newer read replaces the whole set.
    pub async fn sports_records_result(&self) -> Result<SportsRecordsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.sports().records().await?;
        self.replace_sports_reservation_references(&result);
        Ok(sports_records_result(result))
    }

    /// Places one booking of a slot from this Client's latest slot read.
    ///
    /// `slot_reference_id` is the `selector` of a [`SportsResourceDto`] returned
    /// by [`Self::sports_resources_result`] for the same account.  Nothing else
    /// is accepted — not the venue's own `res_hash` and not a venue or date the
    /// caller supplies — so the hash, the venue and item identifiers, the date
    /// and the cost all come from that one read.  The contact number is the one
    /// the venue itself reported for this account, so a caller cannot make the
    /// venue call a third party.
    ///
    /// `captcha` is a person's own transcription of the image
    /// [`Self::sports_captcha`] returned.  Nothing here invents, guesses,
    /// re-reads or retries one: each attempt against the venue is a distinct
    /// order attempt.
    ///
    /// The order is dispatched **exactly once**, and the handle is consumed
    /// before the dispatch:
    ///
    /// * the venue answered its own acceptance message — the booking is placed;
    /// * the venue worded a refusal — `authentication_rejected`, a definite
    ///   "nothing was booked";
    /// * the answer could not be read, or the request left without one —
    ///   `outcome_unconfirmed`.
    ///
    /// The last case is **never** resolved by calling this again: an order whose
    /// answer was lost may already be in effect.  Re-read
    /// [`Self::sports_records_result`] to learn what the account now holds.
    pub async fn sports_make_order(
        &self,
        slot_reference_id: String,
        captcha: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        // The handle is taken out of the map rather than borrowed: after this
        // call the same handle can never dispatch a second order.
        let Some(reference) = self.refs.write().expect("refs").sports_slot_references.remove(&slot_reference_id) else {
            return Err(context_mismatch("sports"));
        };
        inner
            .sports()
            .make_order(reference.selector(), &captcha)
            .await
            .map_err(SdkErrorDto::from)
    }

    /// Withdraws one reservation from this Client's latest reservation read.
    ///
    /// The handle is consumed before dispatch for the same reason
    /// [`Self::sports_make_order`] consumes the slot handle: a withdrawal whose
    /// result is unconfirmed must not be sent twice.
    ///
    /// No client has ever observed this route's refusal wording, so a readable
    /// answer that is not affirmative is reported as `outcome_unconfirmed`
    /// rather than as a refusal.
    pub async fn sports_cancel_reservation(
        &self,
        reservation_reference_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.write().expect("refs").sports_reservation_references
            .remove(&reservation_reference_id)
        else {
            return Err(context_mismatch("sports"));
        };
        inner
            .sports()
            .unsubscribe(reference.selector())
            .await
            .map_err(SdkErrorDto::from)
    }

    /// Searches the course-reserve textbook catalogue by book name.
    ///
    /// `book_name` is escaped with the service's own `%uXXXX` convention inside
    /// Rust, so caller text never arrives as a raw query value; `page` is
    /// one-based and bounded.  `total: 0` with no rows is the page's own
    /// "nothing matched" answer and is only produced from a page that carried
    /// its result counter.
    ///
    /// Every row's `reference_id` is an opaque handle into this search; it is
    /// replaced by each new search and cleared whenever the account context
    /// changes.
    pub async fn reserves_search_result(
        &self,
        book_name: String,
        page: u32,
    ) -> Result<ReservesSearchResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.refs.write().expect("refs").reserves_references.clear();
        let result = inner.reserves().search(&book_name, page).await?;
        Ok(reserves_search_result(
            result,
            &mut self.refs.write().expect("refs").reserves_references,
        ))
    }

    /// Reads one catalogue record's bibliographic detail and chapter list.
    ///
    /// `reference_id` must come from the most recent successful
    /// `reserves_search_result`; one from a superseded search or from another
    /// client does not resolve, and the call fails rather than reading a
    /// different book.
    pub async fn reserves_detail_result(
        &self,
        reference_id: String,
    ) -> Result<ReservesDetailResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.read().expect("refs").reserves_references.get(&reference_id).cloned() else {
            return Err(context_mismatch("reserves"));
        };
        let result = inner.reserves().detail(&reference).await?;
        Ok(reserves_detail_result(result))
    }

    /// Reads the reservable study rooms of the library study-room application.
    ///
    /// The catalogue is read live on every call and never served from a cached
    /// copy: a room can be withdrawn or reopened between requests.  An empty
    /// `kinds` list is the service's own answer that nothing is currently
    /// reservable; a response that did not carry the service's envelope is an
    /// error instead of an empty catalogue.
    ///
    /// No reservation can be made through this handle: the application's own
    /// campus login is deliberately not implemented, so a caller has no way to
    /// turn a room identifier into a booking.
    pub async fn library_room_catalog_result(
        &self,
    ) -> Result<LibraryRoomCatalogResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.library_room().catalog().await?;
        Ok(library_room_catalog_result(result))
    }

    /// Reads the account's own study-room reservations for one date window.
    ///
    /// `begin` and `end` are `YYYY-MM-DD`.  Both are validated inside Rust
    /// before any request, so a reversed, malformed, or over-wide window is
    /// refused as invalid input rather than becoming a service query.  An empty
    /// list is only ever the service's own answer that the window holds nothing.
    pub async fn library_room_records_result(
        &self,
        begin: String,
        end: String,
    ) -> Result<LibraryRoomRecordsResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.library_room().records(&begin, &end).await?;
        Ok(library_room_records_result(result))
    }

    /// Reads the signed-in CAB study-room account profile (`GET /ic-web/auth/userInfo`).
    pub async fn library_room_account_info(
        &self,
    ) -> Result<LibraryRoomAccountInfoDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let profile = inner.library_room().account_info().await?;
        Ok(LibraryRoomAccountInfoDto {
            acc_no: profile.acc_no,
            email: profile.email,
            phone: profile.phone,
            has_email: profile.has_email,
            has_phone: profile.has_phone,
        })
    }

    /// Reads real-time room availability and existing bookings for a date (`GET /ic-web/reserve`).
    pub async fn library_room_availability(
        &self,
        date: String,
        kind_id: Option<u64>,
        device_id: Option<u64>,
    ) -> Result<Vec<LibraryRoomAvailabilityDto>, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let items = inner
            .library_room()
            .availability(&date, kind_id, device_id)
            .await?;
        Ok(items
            .into_iter()
            .map(|item| LibraryRoomAvailabilityDto {
                device_id: item.device_id,
                device_name: item.device_name,
                kind_id: item.kind_id,
                kind_name: item.kind_name,
                min_users: item.min_users,
                max_users: item.max_users,
                open_start: item.open_start,
                open_end: item.open_end,
                min_reserve_minutes: item.min_reserve_minutes,
                max_reserve_minutes: item.max_reserve_minutes,
                reservations: item
                    .reservations
                    .into_iter()
                    .map(|slot| LibraryRoomSlotDto {
                        begin_time: slot.begin_time,
                        end_time: slot.end_time,
                        status: slot.status,
                        title: slot.title,
                    })
                    .collect(),
            })
            .collect())
    }

    /// Searches CAB member accounts by name or student ID (`GET /ic-web/account/getMembers`).
    pub async fn library_room_search_members(
        &self,
        query: String,
    ) -> Result<Vec<LibraryRoomMemberCandidateDto>, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let items = inner.library_room().search_members(&query).await?;
        Ok(items
            .into_iter()
            .map(|item| LibraryRoomMemberCandidateDto {
                acc_no: item.acc_no,
                name: item.name,
                disabled: item.disabled,
            })
            .collect())
    }

    /// Updates the signed-in CAB account's email and/or phone (`POST /ic-web/account/update`).
    pub async fn library_room_update_contact(
        &self,
        email: Option<String>,
        phone: Option<String>,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let request = crate::library_room_write::LibraryRoomUpdateContactRequest {
            email,
            phone,
        };
        inner.library_room().update_contact(&request).await?;
        Ok(())
    }

    /// Reads the teaching-evaluation questionnaires the account may fill in.
    /// A closed questionnaire window is the service's own "not available"
    /// state, never a validated empty list.
    ///
    /// Every row's `reference_id` is an opaque handle into this call's list
    /// generation; it is refreshed by each list read and cleared whenever the
    /// handle's account context changes.
    pub async fn assessment_list_result(&self) -> Result<AssessmentListResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.refs.write().expect("refs").assessment_references.clear();
        let result = inner.assessment().list().await?;
        Ok(assessment_list_result(
            result,
            &mut self.refs.write().expect("refs").assessment_references,
        ))
    }

    /// Reads one questionnaire's questions and the answers the service
    /// currently holds for them.
    ///
    /// `reference_id` must come from the most recent
    /// [`ClientHandle::assessment_list_result`] call on this handle.  A
    /// superseded or unknown id is refused before any request, and an id a
    /// caller invents does not address anything.
    ///
    /// The result is a display copy: it carries no submission state and cannot
    /// be posted back.
    pub async fn assessment_form_result(
        &self,
        reference_id: String,
    ) -> Result<AssessmentFormDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.read().expect("refs").assessment_references.get(&reference_id).cloned() else {
            return Err(context_mismatch("assessment"));
        };
        let view = inner.assessment().form(&reference).await?;
        Ok(assessment_form_dto(view, reference_id))
    }

    /// Looks up one course result by the caller's course number.
    ///
    /// The account's own student id, which the service's query also needs, is
    /// derived inside Rust from the proven identity; it is never an argument
    /// here and never appears in the result.  The course number is validated
    /// before any request, so a value this client will not send is reported as
    /// invalid input rather than becoming a service-side query.
    pub async fn course_score_result(
        &self,
        course_id: String,
    ) -> Result<CourseScoreResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.course_score().lookup(&course_id).await?;
        Ok(course_score_result(result))
    }

    /// Reads one live page of issued e-invoices.
    ///
    /// `page` is one-based and bounded by [`InvoiceClient::MAX_PAGE`].  The
    /// page is read live on every call; a retained page would present a
    /// superseded reimbursement state as the current one.
    pub async fn invoice_list_result(
        &self,
        page: u32,
    ) -> Result<InvoiceListResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.invoice().list(page).await?;
        Ok(invoice_page_result(result, &mut self.refs.write().expect("refs").invoice_references))
    }

    /// Reads one invoice document from the most recent invoice page.
    ///
    /// The `reference_id` comes from an [`InvoiceRecordDto`] of the latest
    /// [`ClientHandle::invoice_list_result`] call on this handle.  A reference
    /// from an earlier page or from a dropped session is refused, and the
    /// service's own PDF bytes are returned only when the answer really was
    /// that document.
    pub async fn invoice_document_result(
        &self,
        reference_id: String,
    ) -> Result<InvoiceDocumentResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.read().expect("refs").invoice_references.get(&reference_id).cloned() else {
            return Err(context_mismatch("invoice"));
        };
        let result = inner.invoice().document(&reference).await?;
        Ok(invoice_document_result(result))
    }

    /// Reads one live payroll ledger: the years the service offers this
    /// account, then every receipt those years hold.
    ///
    /// The two ledgers are two path families on one campus host, so each is
    /// read separately.  Amounts cross the bridge as exact integer cents and
    /// never through a floating-point type.
    pub async fn bank_payment_ledger_result(
        &self,
        ledger: BankLedgerDto,
    ) -> Result<BankPaymentLedgerResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.bank().ledger(ledger.into()).await?;
        Ok(bank_payment_ledger_result(result))
    }

    /// Reads one live page of graduate-income records for a `YYYYMMDD` range.
    ///
    /// Both bounds must be eight digits.  A range that is not is refused before
    /// any request, so caller text never becomes a service-side filter.
    pub async fn graduate_income_result(
        &self,
        begin: String,
        end: String,
    ) -> Result<GraduateIncomeResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.bank().graduate_income(&begin, &end).await?;
        Ok(graduate_income_result(result))
    }

    /// Reads only the TUNet portal's registration state for the current local
    /// IPv4. This does not identify system-managed Wi-Fi such as Tsinghua Secure.
    pub async fn network_portal_observation(
        &self,
    ) -> Result<PortalObservationDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let observation = inner.network().observe_portal_status().await?;
        Ok(PortalObservationDto {
            registration: observation.registration().into(),
            observed_at_utc: observation
                .observed_at()
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        })
    }

    /// Explicitly connects a Portal profile. An optional password is a
    /// one-attempt override and is never persisted; absent an override, Rust
    /// uses only a profile password explicitly saved earlier. EAP profiles
    /// are rejected with `unsupported` and remain OS-managed.
    pub async fn network_connect_portal(
        &self,
        prepared: &PreparedNetworkProfile,
        password: Option<String>,
    ) -> Result<PortalConnectionResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner
            .network()
            .connect_portal_profile(&prepared.inner, password)
            .await?;
        Ok(portal_connection_result(result))
    }

    /// Explicitly disconnects the current process's proven Portal target.
    /// The operation cannot be recreated from a saved profile or an
    /// observation after this Client is disposed.
    pub async fn network_disconnect_portal(
        &self,
    ) -> Result<PortalConnectionResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.network().disconnect_portal().await?;
        Ok(portal_connection_result(result))
    }

    #[cfg(test)]
    fn clear_library_descendants(&self) {
        self.refs
            .write()
            .expect("client handle refs lock")
            .clear_library_descendants();
    }

    /// Reads the account profile belonging only to the SelfService account.
    pub async fn self_service_account(
        &self,
    ) -> Result<SelfServiceAccountResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.self_service().account().await?;
        Ok(self_service_account_result(result))
    }

    /// Reads the current SelfService device list and creates opaque handles
    /// tied to this ClientHandle and exactly this list snapshot.
    pub async fn self_service_online_devices(
        &self,
    ) -> Result<SelfServiceDevicesResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.refs.write().expect("refs").self_service_device_references.clear();
        let result = inner.self_service().online_devices().await?;
        Ok(self_service_devices_result(
            result,
            &mut self.refs.write().expect("refs").self_service_device_references,
        ))
    }

    /// Reads SelfService usage and balance values in the units supplied by
    /// the service.
    pub async fn self_service_usage(&self) -> Result<SelfServiceUsageResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.self_service().usage().await?;
        Ok(self_service_usage_result(result))
    }

    /// Replaces the slot handles with the ones the read just minted.
    ///
    /// The set is replaced wholesale rather than merged, so a handle from a
    /// superseded slot read stops resolving instead of naming a slot the venue
    /// has since changed.  A row the venue does not offer for online booking has
    /// no selector, and so gets no handle.
    fn replace_sports_slot_references(&self, value: &ReadResult<SportsResources>) {
        let mut refs = self.refs.write().expect("client handle refs lock");
        refs.sports_slot_references = value
            .data()
            .data
            .iter()
            .filter_map(|slot| {
                slot.selector
                    .as_ref()
                    .map(|selector| (selector.clone(), SportsSlotRef::new(selector.clone())))
            })
            .collect();
    }

    /// Replaces the reservation handles with the ones the read just minted.
    ///
    /// Same wholesale replacement as [`Self::replace_sports_slot_references`]: a
    /// row the venue printed without a cancellation control has no selector and
    /// so gets no handle.
    fn replace_sports_reservation_references(
        &self,
        value: &ReadResult<Vec<SportsReservationRecord>>,
    ) {
        let mut refs = self.refs.write().expect("client handle refs lock");
        refs.sports_reservation_references = value
            .data()
            .iter()
            .filter_map(|record| {
                record.selector.as_ref().map(|selector| {
                    (
                        selector.clone(),
                        SportsReservationRef::new(selector.clone()),
                    )
                })
            })
            .collect();
    }

    fn invalidate_auth_bound_references(&self) {
        self.refs
            .write()
            .expect("client handle refs lock")
            .invalidate_auth_bound_references();
    }

    /// Starts one Identity login attempt. The password is consumed by Rust
    /// and is never included in a return value or diagnostic.
    pub async fn login_identity(
        &self,
        username: String,
        password: String,
        stage: LoginStageDto,
        trust_device: bool,
        remember_credentials: bool,
    ) -> Result<IdentityLoginResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.invalidate_auth_bound_references();
        let request = IdentityLoginRequest::new(username, password)
            .stage(stage.into())
            .trust_device(trust_device)
            .remember_credentials(remember_credentials);
        let outcome = inner.auth().identity().login(request).await?;
        Ok(map_identity_outcome(&mut inner, outcome))
    }

    /// Sends one second-factor code request for the current Identity flow.
    pub async fn send_identity_code(
        &self,
        method: SecondFactorMethodDto,
    ) -> Result<IdentityLoginResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.invalidate_auth_bound_references();
        let outcome = inner
            .auth()
            .identity()
            .send_code(method.into())
            .await?;
        Ok(map_identity_outcome(&mut inner, outcome))
    }

    /// Submits one user-entered Identity code. The SDK does not replay an
    /// ambiguous one-shot submission.
    pub async fn submit_identity_code(
        &self,
        method: SecondFactorMethodDto,
        code: String,
    ) -> Result<IdentityLoginResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.invalidate_auth_bound_references();
        let outcome = inner
            .auth()
            .identity()
            .submit_code(method.into(), code)
            .await?;
        Ok(map_identity_outcome(&mut inner, outcome))
    }

    /// Logs out Identity and its derived services. A selected SelfService
    /// account is retained as expired because it shares Identity's route.
    pub fn logout_identity(&self) -> Result<AuthStatusDto, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        self.invalidate_auth_bound_references();
        let status = inner.auth().identity().logout()?;
        Ok(map_auth_status(status, inner.runtime()))
    }

    /// Starts the independent SelfService captcha flow.
    pub async fn start_self_service_login(
        &self,
        username: String,
        password: String,
        remember_credentials: bool,
    ) -> Result<SelfServiceCaptchaDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.invalidate_auth_bound_references();
        let captcha = inner
            .auth()
            .self_service()
            .start_login(
                SelfServiceLoginRequest::new(username, password)
                    .remember_credentials(remember_credentials),
            )
            .await?;
        Ok(SelfServiceCaptchaDto {
            content_type: captcha.content_type().to_owned(),
            bytes: captcha.bytes().to_vec(),
        })
    }

    /// Starts the SelfService captcha flow using an explicitly requested
    /// stored credential. Passwords remain inside Rust.
    pub async fn start_saved_self_service_login(
        &self,
        username: String,
    ) -> Result<SelfServiceCaptchaDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.invalidate_auth_bound_references();
        let captcha = inner
            .auth()
            .self_service()
            .start_saved_login(username)
            .await?;
        Ok(SelfServiceCaptchaDto {
            content_type: captcha.content_type().to_owned(),
            bytes: captcha.bytes().to_vec(),
        })
    }

    /// Forgets one stored SelfService password without changing its session.
    pub fn forget_saved_self_service_credentials(
        &self,
        username: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        inner
            .auth()
            .self_service()
            .forget_saved_credentials(&username)?;
        Ok(())
    }

    /// Explicitly refreshes the current SelfService image challenge.
    pub async fn refresh_self_service_captcha(
        &self,
    ) -> Result<SelfServiceCaptchaDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.invalidate_auth_bound_references();
        let captcha = inner.auth().self_service().refresh_captcha().await?;
        Ok(SelfServiceCaptchaDto {
            content_type: captcha.content_type().to_owned(),
            bytes: captcha.bytes().to_vec(),
        })
    }

    /// Submits a human-entered captcha and optional SMS code once.
    pub async fn submit_self_service_captcha(
        &self,
        answer: String,
        sms_code: Option<String>,
    ) -> Result<SelfServiceLoginResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        self.invalidate_auth_bound_references();
        let outcome = inner
            .auth()
            .self_service()
            .submit_captcha(answer, sms_code)
            .await?;
        let credentials_saved = matches!(
            &outcome,
            SelfServiceLoginOutcome::Authenticated {
                credentials_saved: true,
                ..
            }
        );
        Ok(SelfServiceLoginResultDto {
            status: map_auth_status(inner.auth().status(), inner.runtime()),
            requires_interaction: matches!(outcome, SelfServiceLoginOutcome::NeedsInteraction),
            credentials_saved,
        })
    }

    /// Returns the current local captcha phase without making a request.
    pub fn self_service_login_phase(&self) -> SelfServiceLoginPhaseDto {
        let mut inner = self.lock_inner_sync();
        inner.auth().self_service().login_phase().into()
    }

    /// Cancels only the pending SelfService login interaction.
    pub fn cancel_self_service_login(&self) {
        let mut inner = self.lock_inner_sync();
        self.invalidate_auth_bound_references();
        inner.auth().self_service().cancel_login();
    }

    /// Logs out SelfService without changing Identity or local network data.
    pub fn logout_self_service(&self) -> AuthStatusDto {
        let mut inner = self.lock_inner_sync();
        self.invalidate_auth_bound_references();
        let status = inner.auth().self_service().logout();
        map_auth_status(status, inner.runtime())
    }

    /// Explicitly logs out both account domains. Local connection profiles
    /// are not affected.
    pub fn logout_all(&self) -> Result<AuthStatusDto, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        self.invalidate_auth_bound_references();
        let status = inner.auth().logout_all()?;
        Ok(map_auth_status(status, inner.runtime()))
    }

    /// Lists this Client's local network profiles without revealing secrets.
    pub fn network_profiles(&self) -> Vec<NetworkProfileDto> {
        let mut inner = self.lock_inner_sync();
        inner
            .network()
            .profiles()
            .list()
            .iter()
            .map(NetworkProfileDto::from)
            .collect()
    }

    /// Saves a local profile. Saving never connects to a network or changes
    /// either Auth domain. Password storage occurs only when `password` is
    /// explicitly supplied.
    pub fn save_network_profile(
        &self,
        label: String,
        username: String,
        method: NetworkAccessMethodDto,
        password: Option<String>,
    ) -> Result<NetworkProfileDto, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let mut input = NetworkProfileInput::new(label, username, access_method(method)?)?;
        if let Some(password) = password {
            input = input.save_password(password)?;
        }
        let summary = inner.network().profiles().save(input)?;
        Ok(NetworkProfileDto::from(&summary))
    }

    /// Updates one local profile and invalidates earlier prepared references.
    pub fn update_network_profile(
        &self,
        id: String,
        label: String,
        username: String,
        method: NetworkAccessMethodDto,
        password: Option<String>,
    ) -> Result<NetworkProfileDto, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let id = NetworkProfileId::parse(&id).map_err(|_| invalid_input("network"))?;
        let mut input = NetworkProfileInput::new(label, username, access_method(method)?)?;
        if let Some(password) = password {
            input = input.save_password(password)?;
        }
        let summary = inner.network().profiles().update(id, input)?;
        Ok(NetworkProfileDto::from(&summary))
    }

    /// Deletes a local profile without changing Auth or network state.
    pub fn delete_network_profile(&self, id: String) -> Result<bool, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let id = NetworkProfileId::parse(&id).map_err(|_| invalid_input("network"))?;
        Ok(inner.network().profiles().delete(id)?)
    }

    /// Prepares non-secret form fields and a Client/version-bound handle.
    pub fn prepare_network_profile_fill(
        &self,
        id: String,
    ) -> Result<PreparedNetworkProfile, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let id = NetworkProfileId::parse(&id).map_err(|_| invalid_input("network"))?;
        let prepared = inner.network().profiles().prepare_fill(id)?;
        Ok(PreparedNetworkProfile { inner: prepared })
    }

    /// Reports whether a prepared form still refers to the current profile.
    pub fn is_current_network_profile_fill(&self, prepared: &PreparedNetworkProfile) -> bool {
        let mut inner = self.lock_inner_sync();
        inner.network().profiles().is_current(&prepared.inner)
    }

    /// Returns an opaque password handle only after an explicit caller action.
    pub fn network_profile_password_for_fill(
        &self,
        prepared: &PreparedNetworkProfile,
    ) -> Result<Option<NetworkProfilePasswordHandle>, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        inner
            .network()
            .profiles()
            .password_for_fill(&prepared.inner)
            .map(|password| password.map(|inner| NetworkProfilePasswordHandle { inner }))
            .map_err(Into::into)
    }

    /// Reads one laundry vendor's building groups.
    ///
    /// `provider` is one of [`LAUNDRY_PROVIDERS`]' keys.  The read talks to
    /// that vendor's own origin with a Cookie-free transport, so it carries no
    /// campus credential and is not gated on a campus login.  A provider this
    /// client does not read is refused before any request is built.
    pub async fn laundry_buildings(
        &self,
        provider: String,
    ) -> Result<Vec<LaundryBuildingGroupDto>, SdkErrorDto> {
        self.laundry_buildings_with_policy(provider, ReadPolicyDto::PreferFreshCache)
            .await
    }

    /// Reads the building groups one laundry vendor offers with explicit cache policy.
    pub async fn laundry_buildings_with_policy(
        &self,
        provider: String,
        policy: ReadPolicyDto,
    ) -> Result<Vec<LaundryBuildingGroupDto>, SdkErrorDto> {
        crate::laundry_api::read_laundry_buildings_with_policy(
            &self.service_cache,
            &provider,
            policy.into(),
        )
        .await
        .map(|res| res.into_data().into_iter().map(laundry_group_dto).collect())
        .map_err(|error| laundry_error(&error))
    }
    pub async fn laundry_rooms(
        &self,
        provider: String,
        building_id: String,
    ) -> Result<LaundryRoomsDto, SdkErrorDto> {
        self.laundry_rooms_with_policy(provider, building_id, ReadPolicyDto::Refresh)
            .await
    }

    /// Reads one building's rooms and machines from one laundry vendor with explicit cache policy.
    pub async fn laundry_rooms_with_policy(
        &self,
        provider: String,
        building_id: String,
        policy: ReadPolicyDto,
    ) -> Result<LaundryRoomsDto, SdkErrorDto> {
        crate::laundry_api::read_laundry_rooms_with_policy(
            &self.service_cache,
            &provider,
            &building_id,
            policy.into(),
        )
        .await
        .map(|res| laundry_rooms_dto(res.into_data()))
        .map_err(|error| laundry_error(&error))
    }
    pub async fn water_user(&self, delivery_id: String) -> Result<WaterUserDto, SdkErrorDto> {
        sdk_read_water_user(&delivery_id)
            .await
            .map(|user| WaterUserDto {
                name: user.name,
                address: user.address,
            })
            .map_err(|error| water_error(&error))
    }

    /// The vendor's water brands with the labels it prints for them.
    ///
    /// A brand the vendor adds outside this table stays visible under its own
    /// identifier rather than being silently relabelled or dropped.
    pub fn water_brand_labels(&self) -> Vec<LaundryOptionDto> {
        water_brands()
    }

    // -----------------------------------------------------------------------
    // INFO Portal (Workbench, Events, Portal Apps, Dept Guide, Extras/zhjw)
    // -----------------------------------------------------------------------

    /// Loads the aggregated INFO workbench snapshot as JSON.
    pub async fn info_workbench_summary_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().workbench_summary().await?;
        serialize_portal_json(&value)
    }

    /// Loads one page of INFO portal messages as JSON.
    pub async fn info_portal_messages_json(
        &self,
        read_only_flag: bool,
        page: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .portal_messages(read_only_flag, page)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads one INFO portal message detail as JSON.
    pub async fn info_portal_message_detail_json(
        &self,
        msg_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .portal_message_detail(&msg_id)
            .await?;
        serialize_portal_json(&value)
    }

    /// Marks one INFO portal message as read.
    pub async fn mark_info_portal_message_read(
        &self,
        msg_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .mark_portal_message_read(&msg_id)
            .await
            .map_err(Into::into)
    }

    /// Loads frequent and favorite INFO workbench apps as JSON (`{"frequent": [...], "favorite": [...]}`).
    pub async fn info_workbench_apps_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let (frequent, favorite) = inner.info_portal().workbench_apps().await?;
        serialize_portal_json(&serde_json::json!({
            "frequent": frequent,
            "favorite": favorite,
        }))
    }

    /// Loads INFO portal login logs as JSON.
    pub async fn info_login_logs_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().login_logs().await?;
        serialize_portal_json(&value)
    }

    /// Loads paginated campus events as JSON.
    pub async fn info_events_json(
        &self,
        category: Option<String>,
        department: Option<String>,
        page: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .events(category.as_deref(), department.as_deref(), page)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads event category and department filter options as JSON (`{"categories": [...], "departments": [...]}`).
    pub async fn info_event_filters_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let (categories, departments) = inner.info_portal().event_filters().await?;
        serialize_portal_json(&serde_json::json!({
            "categories": categories,
            "departments": departments,
        }))
    }

    /// Loads one campus event detail page as JSON.
    pub async fn info_event_detail_json(
        &self,
        event_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().event_detail(&event_id).await?;
        serialize_portal_json(&value)
    }

    /// Loads paginated favorited campus events as JSON.
    pub async fn info_favorite_events_json(
        &self,
        past: bool,
        page: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().favorite_events(past, page).await?;
        serialize_portal_json(&value)
    }

    /// Adds or removes a campus event favorite.
    pub async fn set_info_event_favorite(
        &self,
        event_id: String,
        favorited: bool,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .set_event_favorite(&event_id, favorited)
            .await
            .map_err(Into::into)
    }

    /// Pure RFC 5545 `.ics` export for an `InfoEventItem` supplied as JSON.
    pub fn export_info_event_ics(&self, event_json: String) -> Result<String, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let event: crate::sdk::info_events::InfoEventItem =
            serde_json::from_str(&event_json).map_err(|_| invalid_input("info"))?;
        Ok(inner.info_portal().export_event_ics(&event))
    }

    /// Loads portal app filters (categories & departments) as JSON.
    pub async fn info_portal_app_filters_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().portal_app_filters().await?;
        serialize_portal_json(&value)
    }

    /// Loads all grouped student portal apps as JSON.
    pub async fn info_portal_apps_all_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().portal_apps_all().await?;
        serialize_portal_json(&value)
    }

    /// Adds or removes a portal app favorite.
    pub async fn set_info_portal_app_favorite(
        &self,
        yyfw_id: String,
        favorited: bool,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .set_portal_app_favorite(&yyfw_id, favorited)
            .await
            .map_err(Into::into)
    }

    /// Loads department service guide units as JSON.
    pub async fn department_guide_units_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().department_guide_units().await?;
        serialize_portal_json(&value)
    }

    /// Loads department phonebook entries for a unit code as JSON.
    pub async fn department_phonebook_json(
        &self,
        unit_code: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .department_phonebook(&unit_code)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads campus news headline carousel items as JSON.
    pub async fn campus_headlines_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().campus_headlines().await?;
        serialize_portal_json(&value)
    }

    /// Loads student news channels as JSON.
    pub async fn student_news_channels_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().student_news_channels().await?;
        serialize_portal_json(&value)
    }

    /// Likes or unlikes an INFO news article.
    pub async fn set_info_news_like(
        &self,
        xxid: String,
        liked: bool,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .set_news_like(&xxid, liked)
            .await
            .map_err(Into::into)
    }

    /// Loads the read-only graduate academic progress overview (`zhjw`) as JSON.
    pub async fn graduate_progress_overview_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .graduate_progress_overview()
            .await?;
        serialize_portal_json(&value)
    }


    /// Loads additional pending workbench todo groups as JSON.
    pub async fn info_workbench_todos_more_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().workbench_todos_more().await?;
        serialize_portal_json(&value)
    }

    /// Loads paginated completed workbench todos as JSON.
    pub async fn info_workbench_todos_done_json(
        &self,
        page: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().workbench_todos_done(page).await?;
        serialize_portal_json(&value)
    }

    /// Loads favorited workbench departments as JSON.
    pub async fn info_workbench_favorite_departments_json(
        &self,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .workbench_favorite_departments()
            .await?;
        serialize_portal_json(&value)
    }

    /// Clears the server-side INFO workbench todo cache.
    pub async fn clear_info_workbench_todo_cache(&self) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .clear_workbench_todo_cache()
            .await
            .map_err(Into::into)
    }

    /// Updates the display order of favorited workbench apps.
    pub async fn update_info_workbench_favorite_sort(
        &self,
        scids: Vec<String>,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let refs: Vec<&str> = scids.iter().map(String::as_str).collect();
        inner
            .info_portal()
            .update_workbench_favorite_sort(&refs)
            .await
            .map_err(Into::into)
    }

    /// Loads monthly campus events calendar counts as JSON.
    pub async fn info_events_month_calendar_json(
        &self,
        year: u32,
        month: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .events_month_calendar(year, month)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads campus events for a specific date (`YYYY-MM-DD`) as JSON.
    pub async fn info_events_day_json(&self, date: String) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().events_day(&date).await?;
        serialize_portal_json(&value)
    }

    /// Loads paginated subscribed campus events as JSON.
    pub async fn info_subscribed_events_json(
        &self,
        past: bool,
        page: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .subscribed_events(past, page)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads saved campus event subscription rules as JSON.
    pub async fn info_event_subscription_rules_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().event_subscription_rules().await?;
        serialize_portal_json(&value)
    }

    /// Adds a campus event subscription rule and returns the write result as JSON.
    pub async fn add_info_event_subscription_json(
        &self,
        category_code: Option<String>,
        department_code: Option<String>,
        keyword: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .add_event_subscription(
                category_code.as_deref(),
                department_code.as_deref(),
                keyword.as_deref(),
            )
            .await?;
        serialize_portal_json(&value)
    }

    /// Deletes a campus event subscription rule by ID.
    pub async fn delete_info_event_subscription(
        &self,
        rule_id: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .delete_event_subscription(&rule_id)
            .await
            .map_err(Into::into)
    }

    /// Likes or unlikes a campus event.
    pub async fn set_info_event_like(
        &self,
        event_id: String,
        liked: bool,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .set_event_like(&event_id, liked)
            .await
            .map_err(Into::into)
    }

    /// Loads filtered and paginated portal apps as JSON.
    pub async fn info_portal_apps_json(
        &self,
        category_code: Option<String>,
        department_code: Option<String>,
        keyword: Option<String>,
        page: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .portal_apps(
                category_code.as_deref(),
                department_code.as_deref(),
                keyword.as_deref(),
                page,
                page_size,
            )
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads suggested portal apps as JSON.
    pub async fn info_portal_suggested_apps_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().portal_suggested_apps().await?;
        serialize_portal_json(&value)
    }

    /// Loads the user's favorited portal app IDs.
    pub async fn info_portal_self_favorite_app_ids(&self) -> Result<Vec<String>, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .portal_self_favorite_app_ids()
            .await
            .map_err(Into::into)
    }

    /// Loads unified portal search result counts across categories as JSON.
    pub async fn info_unified_search_counts_json(
        &self,
        keyword: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .unified_search_counts(&keyword)
            .await?;
        serialize_portal_json(&value)
    }

    /// Executes unified portal search as JSON.
    pub async fn info_unified_search_json(
        &self,
        keyword: String,
        page: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .unified_search(&keyword, page, page_size)
            .await?;
        serialize_portal_json(&value)
    }

    /// Searches department service guide items by keyword as JSON.
    pub async fn search_info_department_service_items_json(
        &self,
        keyword: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .search_department_service_items(&keyword)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads INFO home news items for a channel ID as JSON.
    pub async fn info_home_news_json(
        &self,
        channel_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().home_news(&channel_id).await?;
        serialize_portal_json(&value)
    }

    /// Checks whether the current user has liked an INFO news article.
    pub async fn info_news_is_like(&self, xxid: String) -> Result<bool, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .news_is_like(&xxid)
            .await
            .map_err(Into::into)
    }

    /// Downloads an INFO news attachment by file ID.
    pub async fn download_info_news_attachment(
        &self,
        file_id: String,
    ) -> Result<InfoDownloadedFileDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let file = inner
            .info_portal()
            .download_news_attachment(&file_id)
            .await?;
        Ok(InfoDownloadedFileDto {
            filename: file.filename,
            content_type: file.content_type,
            bytes: file.bytes,
        })
    }


    /// Loads the graduate English transcript (`zhjw`) as JSON.
    pub async fn graduate_english_transcript_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .graduate_english_transcript()
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads the INFO portal user profile (`grjbxx`) as JSON.
    pub async fn info_user_profile_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().user_profile().await?;
        serialize_portal_json(&value)
    }

    /// Resolves an INFO portal app roaming URL or `yyfwId` to its target URL.
    pub async fn resolve_info_app_redirect_url(
        &self,
        yyfw_id_or_roaming_url: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .resolve_app_redirect_url(&yyfw_id_or_roaming_url)
            .await
            .map_err(Into::into)
    }

    /// Loads 师生综合服务大厅 summary counts (`queryServiceCount`) as JSON.
    pub async fn info_service_hall_count_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().service_hall_count().await?;
        serialize_portal_json(&value)
    }

    /// Loads a paginated & filtered 师生综合服务大厅 service list (`queryServiceList`) as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn info_service_hall_list_json(
        &self,
        current_page: u32,
        per_page_num: u32,
        keyword: Option<String>,
        role_code: Option<String>,
        business_type_code: Option<String>,
        handling_mode_code: Option<String>,
        department_code: Option<String>,
        order_by: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let query = crate::sdk::info_service_hall::InfoServiceHallQuery {
            current_page,
            per_page_num,
            keyword,
            role_code,
            business_type_code,
            handling_mode_code,
            department_code,
            order_by,
        };
        let value = inner.info_portal().service_hall_list(&query).await?;
        serialize_portal_json(&value)
    }

    /// Loads 师生综合服务大厅 filter dictionaries (`queryServiceInitCode`) as JSON.
    pub async fn info_service_hall_init_codes_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().service_hall_init_codes().await?;
        serialize_portal_json(&value)
    }

    /// Loads common 师生综合服务大厅 items (`queryCommonServiceList`) as JSON.
    pub async fn info_service_hall_common_list_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().service_hall_common_list().await?;
        serialize_portal_json(&value)
    }

    /// Loads favorited 师生综合服务大厅 items (`queryFavoritesServiceList`) as JSON.
    pub async fn info_service_hall_favorites_list_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .service_hall_favorites_list()
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads the portal app category & responsible department filter tree (`getYwlbAndFzbm?sbsp=p`) as JSON.
    pub async fn info_portal_filter_tree_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().portal_filter_tree().await?;
        serialize_portal_json(&value)
    }

    // -----------------------------------------------------------------------
    // Wave 1 Extended INFO News, Events, Portal Apps, Service Hall, Workbench,
    // Department Sub-Sites, and ZHJW Extras
    // -----------------------------------------------------------------------

    /// Loads AI translation for an INFO news article (`xxid`) as JSON.
    pub async fn info_news_ai_translate_json(
        &self,
        xxid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().ai_translate_news(&xxid).await?;
        serialize_portal_json(&value)
    }

    /// Loads INFO news department filter options for channel `lmid` as JSON.
    pub async fn info_news_departments_json(
        &self,
        lmid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().news_departments(&lmid).await?;
        serialize_portal_json(&value)
    }

    /// Loads INFO news subcategory filter options for channel `lmid` as JSON.
    pub async fn info_news_subcategories_json(
        &self,
        lmid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().news_subcategories(&lmid).await?;
        serialize_portal_json(&value)
    }

    /// Loads INFO news banner items (optionally filtered by `lmid`) as JSON.
    pub async fn info_news_banner_json(
        &self,
        lmid: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .news_banner(lmid.as_deref())
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads batch INFO news image/video media metadata for `xxids` as JSON.
    pub async fn info_news_media_json(
        &self,
        xxids: Vec<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let refs: Vec<&str> = xxids.iter().map(String::as_str).collect();
        let value = inner.info_portal().news_media(&refs).await?;
        serialize_portal_json(&value)
    }

    /// Loads the INFO events week calendar around `date_str` (`YYYY-MM-DD`) as JSON.
    pub async fn info_event_week_calendar_json(
        &self,
        date_str: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .event_week_calendar(&date_str)
            .await?;
        serialize_portal_json(&value)
    }

    /// Resolves an INFO event attachment download URL (`wjid`) as JSON.
    pub async fn info_event_attachment_url_json(
        &self,
        wjid: String,
        event_id: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .event_attachment_url(&wjid, event_id.as_deref())
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads batch INFO event media metadata for `hdrc_ids` as JSON.
    pub async fn info_event_media_json(
        &self,
        hdrc_ids: Vec<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let refs: Vec<&str> = hdrc_ids.iter().map(String::as_str).collect();
        let value = inner.info_portal().event_media(&refs).await?;
        serialize_portal_json(&value)
    }

    /// Loads favorited INFO events for a specific day (`YYYY-MM-DD`) as JSON.
    pub async fn info_favorite_events_by_day_json(
        &self,
        day: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .favorite_events_by_day(&day)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads favorited INFO events for a specific month (`YYYY-MM`) as JSON.
    pub async fn info_favorite_events_by_month_json(
        &self,
        month: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .favorite_events_by_month(&month)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads hot/popular INFO portal apps as JSON.
    pub async fn info_hot_apps_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().hot_apps().await?;
        serialize_portal_json(&value)
    }

    /// Loads hot INFO portal apps for department `dwnm` as JSON.
    pub async fn info_dept_hot_apps_json(
        &self,
        dwnm: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().dept_hot_apps(&dwnm).await?;
        serialize_portal_json(&value)
    }

    /// Records a portal search history keyword and returns the write result as JSON.
    pub async fn info_record_search_history_json(
        &self,
        keyword: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .record_search_history(&keyword)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads 师生综合服务大厅 search autocomplete tips for `query` as JSON.
    pub async fn info_service_search_tips_json(
        &self,
        query: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .service_search_tips(&query)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads 师生综合服务大厅 responsible departments as JSON.
    pub async fn info_service_departments_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().service_departments().await?;
        serialize_portal_json(&value)
    }

    /// Loads 师生综合服务大厅 notices as JSON.
    pub async fn info_service_hall_notices_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().service_hall_notices().await?;
        serialize_portal_json(&value)
    }

    /// Updates an INFO workbench profile preference (`key`, `value`).
    pub async fn info_set_profile_preference(
        &self,
        key: String,
        value: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .set_profile_preference(&key, &value)
            .await
            .map_err(Into::into)
    }

    /// Updates the INFO portal UI language (`lang`, e.g. `"zh"` or `"en"`).
    pub async fn info_set_portal_language(&self, lang: String) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .set_portal_language(&lang)
            .await
            .map_err(Into::into)
    }

    /// Loads the INFO workbench common services list as JSON.
    pub async fn info_common_services_list_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().common_services_list().await?;
        serialize_portal_json(&value)
    }

    /// Checks whether a department (`code`) is favorited on INFO.
    pub async fn info_department_is_favorite(&self, code: String) -> Result<bool, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .is_department_favorite(&code)
            .await
            .map_err(Into::into)
    }

    /// Adds a department (`code`) to INFO favorites and returns the write result as JSON.
    pub async fn info_add_department_favorite_json(
        &self,
        code: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .add_department_favorite(&code)
            .await?;
        serialize_portal_json(&value)
    }

    /// Removes a department (`code`) from INFO favorites and returns the write result as JSON.
    pub async fn info_remove_department_favorite_json(
        &self,
        code: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .remove_department_favorite(&code)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads all completed grades from `zhjw` as JSON.
    pub async fn info_all_completed_grades_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().all_completed_grades().await?;
        serialize_portal_json(&value)
    }

    /// Loads student academic status info (`学籍信息`) from `zhjw` as JSON.
    pub async fn info_student_status_info_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().student_status_info().await?;
        serialize_portal_json(&value)
    }

    /// Loads teacher open office hours (`师生开放交流时间`) from `zhjw` as JSON.
    pub async fn info_open_office_hours_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().open_office_hours().await?;
        serialize_portal_json(&value)
    }

    /// Loads CET-4/6 admission ticket info (`四六级准考证`) from `zhjw` as JSON.
    pub async fn info_cet_ticket_info_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().cet_ticket_info().await?;
        serialize_portal_json(&value)
    }

    /// Loads graduation clearance checklist status (`离校手续状态`) from `zhjw` as JSON.
    pub async fn info_graduation_clearance_status_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .graduation_clearance_status()
            .await?;
        serialize_portal_json(&value)
    }

    // -----------------------------------------------------------------------
    // Wave 2 INFO Portal P1 Native Endpoints
    // -----------------------------------------------------------------------

    /// Loads structured service hall item guide detail (`getYfbDetail`) as JSON.
    pub async fn info_service_hall_detail_json(
        &self,
        sxid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .service_hall_detail(&sxid)
            .await?;
        serialize_portal_json(&value)
    }

    /// Searches service hall items by keyword (`POST /b/service/yzs_sxb/searchService`) as JSON.
    pub async fn info_service_hall_search_json(
        &self,
        keyword: String,
        page: u32,
        rows: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .search_service_hall(&keyword, page, rows)
            .await?;
        serialize_portal_json(&value)
    }

    /// Adds or removes a service hall item from user favorites.
    pub async fn info_service_hall_set_favorite(
        &self,
        sxid: String,
        favorite: bool,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .set_service_hall_favorite(&sxid, favorite)
            .await
            .map_err(Into::into)
    }

    /// Downloads a service hall attachment file (`/b/info/wj/download/{wjid}`).
    pub async fn info_service_hall_download_file(
        &self,
        wjid: String,
    ) -> Result<InfoDownloadedFileDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let bytes = inner
            .info_portal()
            .download_service_hall_file(&wjid)
            .await?;
        Ok(InfoDownloadedFileDto {
            filename: None,
            content_type: None,
            bytes,
        })
    }

    /// Edits an existing INFO subscription condition (`editSubscribeCondition`).
    pub async fn info_edit_subscribe_condition(
        &self,
        rule_id: String,
        module_id: String,
        dygz: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .edit_subscribe_condition(&rule_id, &module_id, &dygz)
            .await
            .map_err(Into::into)
    }

    /// Loads the authenticated user's IC card photo bytes from INFO workbench.
    pub async fn info_ic_card_picture_bytes(&self) -> Result<InfoDownloadedFileDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let bytes = inner
            .info_portal()
            .ic_card_picture_bytes()
            .await?;
        Ok(InfoDownloadedFileDto {
            filename: None,
            content_type: Some("image/jpeg".to_owned()),
            bytes,
        })
    }

    /// Loads grouped favorite apps (`lx=1`) from INFO workbench as JSON.
    pub async fn info_favorite_apps_grouped_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .favorite_apps_grouped()
            .await?;
        serialize_portal_json(&value)
    }

    /// Checks whether a campus event is liked (`isLike/hdrc/{id}`).
    pub async fn info_event_is_like(&self, event_id: String) -> Result<bool, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .check_event_is_like(&event_id)
            .await
            .map_err(Into::into)
    }

    /// Translates a campus event description via AI (`hdrcTranslate`).
    pub async fn info_event_ai_translate(&self, event_id: String) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .event_ai_translate(&event_id)
            .await
            .map_err(Into::into)
    }

    /// Loads batch plain-text summaries for event IDs (`getHdNr`) as JSON.
    pub async fn info_event_summaries_json(
        &self,
        event_ids: Vec<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .event_summaries(&event_ids)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads child subcategories for a news subcategory (`lmxxflb/getChild`) as JSON.
    pub async fn info_news_subcategory_children_json(
        &self,
        parent_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .news_subcategory_children(&parent_id)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads batch focus/favorite status for news IDs (`getXnzxFocus`) as JSON.
    pub async fn info_news_focus_status_json(
        &self,
        xxids: Vec<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let refs: Vec<&str> = xxids.iter().map(String::as_str).collect();
        let value = inner
            .info_portal()
            .news_focus_status(&refs)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads batch top/pinned status for news IDs (`getXxIsTop`) as JSON.
    pub async fn info_news_top_status_json(
        &self,
        xxids: Vec<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let refs: Vec<&str> = xxids.iter().map(String::as_str).collect();
        let value = inner
            .info_portal()
            .news_top_status(&refs)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads batch plain-text summaries for news IDs (`getXnzxNr`) as JSON.
    pub async fn info_news_summaries_json(
        &self,
        xxids: Vec<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let refs: Vec<&str> = xxids.iter().map(String::as_str).collect();
        let value = inner
            .info_portal()
            .news_summaries(&refs)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads secondary subcategories for a portal app category (`getEjfl`) as JSON.
    pub async fn info_portal_app_subcategories_json(
        &self,
        category_code: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .portal_app_subcategories(&category_code)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads responsible departments for a portal app category (`getFzbmListByYwlb`) as JSON.
    pub async fn info_portal_app_departments_by_category_json(
        &self,
        category_code: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .portal_app_departments_by_category(&category_code)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads the portal application menu list (`getAppMenuList`) as JSON.
    pub async fn info_portal_app_menu_list_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .portal_app_menu_list()
            .await?;
        serialize_portal_json(&value)
    }

    /// Searches personal applications (`personal/getYyfw`) as JSON.
    pub async fn info_search_personal_apps_json(
        &self,
        keyword: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .search_personal_apps(&keyword)
            .await?;
        serialize_portal_json(&value)
    }

    /// Searches personal favorite departments (`personal/getFavoriteDw`) as JSON.
    pub async fn info_search_personal_favorite_departments_json(
        &self,
        keyword: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .search_personal_favorite_departments(&keyword)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads the canonical 72-unit Tsinghua department directory as JSON.
    pub async fn info_department_directory_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .department_directory()
            .await?;
        serialize_portal_json(&value)
    }

    // -----------------------------------------------------------------------
    // Wave 2 Full INFO Portal Native Endpoints (47 Methods)
    // -----------------------------------------------------------------------

    /// Loads filtered unified search counts across news, events, services, and personal items as JSON.
    pub async fn info_unified_search_counts_filtered_json(
        &self,
        keyword: String,
        fbdw: Option<String>,
        search_type: Option<String>,
        match_exact: Option<bool>,
        dwnm: Option<String>,
        date_type: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .unified_search_counts_filtered(
                &keyword,
                fbdw.as_deref(),
                search_type.as_deref(),
                match_exact,
                dwnm.as_deref(),
                date_type.as_deref(),
            )
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads all university administration (`xjgfwxx`) departments as JSON.
    pub async fn info_xjg_departments_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.info_portal().xjg_departments().await?;
        serialize_portal_json(&value)
    }

    /// Loads detailed university administration department guide (`xjgfwxx`) as JSON.
    pub async fn info_xjg_department_detail_json(
        &self,
        dwbh: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .xjg_department_detail(&dwbh)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads university administration department staff directory (`xjgfwxx`) as JSON.
    pub async fn info_xjg_department_directory_json(
        &self,
        dwbh: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .xjg_department_directory(&dwbh)
            .await?;
        serialize_portal_json(&value)
    }

    /// Searches university administration service guide (`xjgfwxx`) as JSON.
    pub async fn info_search_xjg_services_json(
        &self,
        condition: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .search_xjg_services(&condition)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads the official INFO school calendar article & notices as JSON.
    pub async fn info_official_school_calendar_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .official_info_school_calendar()
            .await?;
        serialize_portal_json(&value)
    }

    /// Returns total matching portal application count for a filter query.
    pub async fn info_portal_app_size(
        &self,
        category_codes: Vec<String>,
        department_codes: Vec<String>,
        subcategory_codes: Vec<String>,
        role_code: Option<String>,
        keyword: Option<String>,
        current_page: u32,
        page_size: Option<u32>,
        order: Option<String>,
    ) -> Result<u64, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let query = crate::sdk::info_portal_apps::PortalAppListQuery {
            category_codes,
            department_codes,
            subcategory_codes,
            role_code,
            keyword,
            current_page,
            page_size,
            order,
        };
        let count = inner.info_portal().portal_app_size(&query).await?;
        Ok(count as u64)
    }

    /// Loads detailed portal app info (`getYyfwInfo`) as JSON.
    pub async fn info_portal_app_detail_info_json(
        &self,
        yyfw_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .portal_app_detail_info(&yyfw_id)
            .await?;
        serialize_portal_json(&value)
    }

    /// Checks whether the current INFO portal session is logged in.
    pub async fn info_check_portal_login(&self) -> Result<bool, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .check_portal_login()
            .await
            .map_err(Into::into)
    }

    /// Loads common portal apps grouped by category (`ywlbm`) as JSON.
    pub async fn info_common_apps_by_category_json(
        &self,
        ywlbm: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .common_apps_by_category(&ywlbm)
            .await?;
        serialize_portal_json(&value)
    }

    /// Resolves online launch / roaming details for a service hall app (`yyfw_id`) as JSON.
    pub async fn info_service_hall_resolve_online_launch_json(
        &self,
        yyfw_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .resolve_service_hall_online_launch(&yyfw_id)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads a flat list of campus events for a month (`YYYY-MM`) with optional filters as JSON.
    pub async fn info_events_month_flat_json(
        &self,
        month: String,
        cjf: Option<String>,
        category_code: Option<String>,
        department_code: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let filter = crate::sdk::info_events::InfoEventFilter {
            cjf,
            category_code,
            department_code,
        };
        let value = inner
            .info_portal()
            .events_month_flat(&month, &filter)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads subscribable campus event categories, optionally filtered by department code, as JSON.
    pub async fn info_subscribe_event_types_json(
        &self,
        department_code: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .subscribe_event_types(department_code.as_deref())
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads subscribable campus event publishing units, optionally filtered by category code, as JSON.
    pub async fn info_subscribe_event_units_json(
        &self,
        category_code: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .subscribe_event_units(category_code.as_deref())
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads hot tags for campus event subscriptions.
    pub async fn info_event_hot_tags(
        &self,
        category_code: Option<String>,
    ) -> Result<Vec<String>, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .info_portal()
            .event_hot_tags(category_code.as_deref())
            .await
            .map_err(Into::into)
    }

    /// Edits an existing campus event subscription rule (`dyid`) and returns the result as JSON.
    pub async fn info_edit_event_subscription_json(
        &self,
        dyid: String,
        category_code: Option<String>,
        department_code: Option<String>,
        keyword: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .edit_event_subscription(
                &dyid,
                category_code.as_deref(),
                department_code.as_deref(),
                keyword.as_deref(),
            )
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads student news right-rail sections for a column (`lmid`) as JSON.
    pub async fn info_student_right_sections_json(
        &self,
        lmid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .student_right_sections(&lmid)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads subscribable news departments for a given column (`lmid`) as JSON.
    pub async fn info_subscribe_departments_by_column_json(
        &self,
        lmid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .subscribe_departments_by_column(&lmid)
            .await?;
        serialize_portal_json(&value)
    }

    /// Submits feedback on an INFO AI translation and returns the write outcome (`accepted`/`refused`/`login_required`/`unrecognized`).
    pub async fn info_submit_ai_translate_feedback(
        &self,
        ywid: String,
        results: String,
        suggestion: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let outcome = inner
            .info_portal()
            .submit_ai_translate_feedback(&ywid, &results, suggestion.as_deref())
            .await?;
        let label = match outcome {
            crate::sdk::info_news::NewsWriteOutcome::Accepted => "accepted",
            crate::sdk::info_news::NewsWriteOutcome::Refused => "refused",
            crate::sdk::info_news::NewsWriteOutcome::LoginRequired => "login_required",
            crate::sdk::info_news::NewsWriteOutcome::Unrecognized => "unrecognized",
        };
        Ok(label.to_owned())
    }

    /// Loads the workbench favorite news preview list as JSON.
    pub async fn info_workbench_favorite_news_preview_json(
        &self,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .workbench_favorite_news_preview()
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads the workbench subscribed news preview list as JSON.
    pub async fn info_workbench_subscribed_news_preview_json(
        &self,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .workbench_subscribed_news_preview()
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads the workbench favorite event count for `future` or `past`.
    pub async fn info_workbench_favorite_event_count(
        &self,
        window: String,
    ) -> Result<u64, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let parsed = match window.trim().to_ascii_lowercase().as_str() {
            "future" => crate::sdk::info_workbench::InfoFavoriteEventWindow::Future,
            "past" => crate::sdk::info_workbench::InfoFavoriteEventWindow::Past,
            _ => {
                return Err(SdkErrorDto {
                    service: "info_portal".to_owned(),
                    code: "invalid_input".to_owned(),
                    retry_after_ms: None,
                    diagnostic_id: uuid::Uuid::new_v4().to_string(),
                });
            }
        };
        let count = inner
            .info_portal()
            .workbench_favorite_event_count(parsed)
            .await?;
        Ok(count as u64)
    }

    /// Loads the workbench subscribed events preview list as JSON.
    pub async fn info_workbench_subscribed_events_preview_json(
        &self,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .workbench_subscribed_events_preview()
            .await?;
        serialize_portal_json(&value)
    }

    /// Sets the INFO portal homepage preference (`my_workbench`/`wdgzt`, `student_services`/`xsyyfw`, `default`/`1`, or custom).
    pub async fn info_set_homepage_preference(
        &self,
        homepage: String,
    ) -> Result<(), SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let trimmed = homepage.trim();
        let pref = match trimmed.to_ascii_lowercase().as_str() {
            "my_workbench" | "wdgzt" => {
                crate::sdk::info_workbench::InfoHomepagePreference::MyWorkbench
            }
            "student_services" | "xsyyfw" => {
                crate::sdk::info_workbench::InfoHomepagePreference::StudentServices
            }
            "default" | "1" => crate::sdk::info_workbench::InfoHomepagePreference::Default,
            _ => crate::sdk::info_workbench::InfoHomepagePreference::Custom(trimmed.to_owned()),
        };
        inner
            .info_portal()
            .set_homepage_preference(&pref)
            .await
            .map_err(Into::into)
    }

    /// Resolves a department sub-site route ID or URL as JSON.
    pub async fn info_resolve_department_route_json(
        &self,
        route_id_or_url: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .resolve_department_route(&route_id_or_url)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads department sub-site sidebar links for article IDs (`xxids`) as JSON.
    pub async fn info_department_sidebar_links_json(
        &self,
        xxids: Vec<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .department_sidebar_links(&xxids)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads articles for a department sub-site column as JSON.
    pub async fn info_department_column_articles_json(
        &self,
        code: String,
        lmid: String,
        lmmc: String,
        dwh: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .department_column_articles(&code, &lmid, &lmmc, &dwh)
            .await?;
        serialize_portal_json(&value)
    }

    /// Loads a paginated department sub-site apps list as JSON.
    pub async fn info_department_apps_page_json(
        &self,
        code: String,
        current_page: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .info_portal()
            .department_apps_page(&code, current_page)
            .await?;
        serialize_portal_json(&value)
    }

    // -----------------------------------------------------------------------
    // Wave 1 Extended Classroom, Assessment, and Finance (Bank) Reads
    // -----------------------------------------------------------------------

    /// Loads the authenticated user's classroom booking applications as JSON.
    pub async fn classroom_my_applications_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.classrooms().my_applications().await?;
        serialize_sdk_json("classrooms", &value)
    }

    /// Loads historical completed teaching evaluations as JSON.
    pub async fn assessment_history_evaluations_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.assessment().history_evaluations().await?;
        serialize_sdk_json("assessment", &value)
    }

    /// Loads tuition payment info (`交费信息查询`) as JSON.
    pub async fn bank_tuition_payment_info_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.bank().tuition_payment_info().await?;
        serialize_sdk_json("bank", &value)
    }

    /// Loads bound bank account info (`银行账号查询`) as JSON.
    pub async fn bank_account_info_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.bank().bank_account_info().await?;
        serialize_sdk_json("bank", &value)
    }

    /// Loads dormitory fee records (`住宿费查询`) as JSON.
    pub async fn bank_dorm_fee_info_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.bank().dorm_fee_info().await?;
        serialize_sdk_json("bank", &value)
    }

    /// Loads graduate income summary (`研究生收入汇总`) as JSON.
    /// Returns the current student's identity classification snapshot as JSON
    /// without issuing any network requests.
    pub fn student_identity_snapshot_json(&self) -> String {
        let mut inner = self.lock_inner_sync();
        let snapshot = inner.student_identity_snapshot();
        serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Resolves the student's identity classification (fetching INFO profile
    /// once if currently `Unknown`) and returns the snapshot as JSON.
    pub async fn resolve_student_identity_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let snapshot = inner.resolve_student_identity().await?;
        serialize_sdk_json("info", &snapshot)
    }

    /// Lists API and WebView flow capabilities evaluated against the current
    /// student identity as JSON, optionally filtered by `domain`.
    pub fn api_capabilities_json(&self, domain: Option<String>) -> String {
        let mut inner = self.lock_inner_sync();
        let items = inner.api_capabilities(domain.as_deref());
        serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_owned())
    }

    /// Checks availability of a single capability ID for the current student
    /// identity and returns the status as JSON.
    pub fn check_api_availability_json(&self, api_id: String) -> String {
        let mut inner = self.lock_inner_sync();
        let status = inner.check_api_availability(&api_id);
        serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_owned())
    }

    pub async fn bank_graduate_income_summary_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.bank().graduate_income_summary().await?;
        serialize_sdk_json("bank", &value)
    }

    /// Loads comprehensive finance portal summary (`财务信息综合查询`) as JSON.
    pub async fn bank_finance_comprehensive_summary_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.bank().finance_comprehensive_summary().await?;
        serialize_sdk_json("bank", &value)
    }

    // -----------------------------------------------------------------------
    // Public Campus (Phonebook, Hospital Medicine, Ecollection)
    // -----------------------------------------------------------------------

    /// Lists top-level 93001 campus phonebook units as JSON.
    pub async fn phonebook_top_units_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.public_campus().phonebook_top_units().await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Lists sub-units under a top-level 93001 phonebook unit as JSON.
    pub async fn phonebook_sub_units_json(
        &self,
        one_company_name: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .phonebook_sub_units(&one_company_name)
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Searches 93001 campus phonebook entries by alias/keyword as JSON.
    pub async fn phonebook_search_by_alias_json(
        &self,
        query: String,
        campus_card: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .phonebook_search(&query, campus_card.as_deref())
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Lists 93001 campus phonebook entries for a unit (and optional sub-unit) as JSON.
    pub async fn phonebook_list_by_unit_json(
        &self,
        one_company_name: String,
        two_company_name: Option<String>,
        campus_card: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .phonebook_entries_by_unit(
                &one_company_name,
                two_company_name.as_deref(),
                campus_card.as_deref(),
            )
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Searches Tsinghua Hospital medicines by query and category as JSON.
    pub async fn hospital_search_medicines_json(
        &self,
        query: String,
        category: String,
        page: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let cat = match category.trim().to_ascii_lowercase().as_str() {
            "western_medicine" | "western" | "5" => {
                crate::sdk::hospital_medicine::HospitalMedicineCategory::WesternMedicine
            }
            "chinese_patent_medicine" | "chinese_patent" | "6" => {
                crate::sdk::hospital_medicine::HospitalMedicineCategory::ChinesePatentMedicine
            }
            "chinese_herbal_medicine" | "chinese_herbal" | "7" => {
                crate::sdk::hospital_medicine::HospitalMedicineCategory::ChineseHerbalMedicine
            }
            _ => return Err(invalid_input("public_campus")),
        };
        let value = inner
            .public_campus()
            .hospital_search_medicines(&query, cat, page)
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Lists Tsinghua Library ecollection journals as JSON.
    pub async fn ecollection_list_journals_json(
        &self,
        keyword: Option<String>,
        subject_id: Option<String>,
        letter: Option<String>,
        page_num: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let query = crate::sdk::ecollection::EcollectionJournalQuery {
            keyword,
            subject_id,
            letter,
            page_num,
            page_size,
        };
        let value = inner
            .public_campus()
            .ecollection_list_journals(&query)
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Lists Tsinghua Library ecollection journal subjects as JSON.
    pub async fn ecollection_journal_subjects_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .ecollection_journal_subjects()
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Lists Tsinghua Library ecollection journal topbar items as JSON.
    pub async fn ecollection_journal_topbar_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .ecollection_journal_topbar()
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Queries Tsinghua Library ecollection databases by letter/filters as JSON.
    pub async fn ecollection_select_databases_by_letter_json(
        &self,
        letter: Option<String>,
        keyword: Option<String>,
        subject_id: Option<String>,
        database_type_id: Option<String>,
        page_num: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let query = crate::sdk::ecollection::EcollectionDatabaseQuery {
            letter,
            keyword,
            subject_id,
            database_type_id,
            page_num,
            page_size,
        };
        let value = inner
            .public_campus()
            .ecollection_select_databases(&query)
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Loads one Tsinghua Library ecollection database detail as JSON.
    pub async fn ecollection_view_database_desc_json(
        &self,
        mmsid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .ecollection_database_detail(&mmsid)
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Lists Tsinghua Library ecollection database types as JSON.
    pub async fn ecollection_database_types_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .ecollection_database_types()
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Lists Tsinghua Library ecollection database subjects as JSON.
    pub async fn ecollection_database_subjects_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .ecollection_database_subjects()
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Lists Tsinghua Library ecollection database tools as JSON.
    pub async fn ecollection_database_tools_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .ecollection_database_tools()
            .await?;
        serialize_sdk_json("public_campus", &value)
    }

    /// Loads usage count metadata for one Tsinghua Library ecollection database as JSON.
    pub async fn ecollection_database_count_json(
        &self,
        mmsid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .public_campus()
            .ecollection_database_count(&mmsid)
            .await?;
        serialize_sdk_json("public_campus", &value)
    }


    // -----------------------------------------------------------------------
    // Library Room Write Operations
    // -----------------------------------------------------------------------

    /// Books a CAB study room.
    #[allow(clippy::too_many_arguments)]
    pub async fn library_room_book(
        &self,
        device_id: u64,
        applicant_acc_no: u64,
        member_acc_nos: Vec<u64>,
        begin_time: String,
        end_time: String,
        topic: String,
        memo: Option<String>,
        captcha: Option<String>,
        sys_kind: u32,
        member_kind: u32,
        resv_property: u32,
    ) -> Result<LibraryRoomBookReceiptDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let request = crate::library_room_write::LibraryRoomBookRequest {
            device_id,
            applicant_acc_no,
            member_acc_nos,
            begin_time,
            end_time,
            topic,
            memo,
            captcha,
            sys_kind,
            member_kind,
            resv_property,
        };
        let receipt = inner.library_room().book_room(&request).await?;
        Ok(LibraryRoomBookReceiptDto {
            uuid: receipt.uuid,
            resv_id: receipt.resv_id,
        })
    }

    /// Cancels a CAB study-room reservation.
    pub async fn library_room_cancel_reservation(
        &self,
        uuid: String,
        resv_id: Option<u64>,
    ) -> Result<LibraryRoomCancelReceiptDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let request = crate::library_room_write::LibraryRoomCancelRequest { uuid, resv_id };
        let receipt = inner
            .library_room()
            .cancel_room_reservation(&request)
            .await?;
        Ok(LibraryRoomCancelReceiptDto { uuid: receipt.uuid })
    }

    // -----------------------------------------------------------------------
    // Learn Write Operations & ICS Export
    // -----------------------------------------------------------------------

    /// Marks a Learn course announcement as read.
    pub async fn learn_mark_announcement_read(
        &self,
        course_id: String,
        announcement_id: String,
    ) -> Result<LearnAnnouncementReadReceiptDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let receipt = inner
            .learn()
            .mark_announcement_read(&course_id, &announcement_id)
            .await?;
        Ok(LearnAnnouncementReadReceiptDto {
            course_id: receipt.course_id,
            announcement_id: receipt.announcement_id,
        })
    }

    /// Favorites or unfavorites a Learn course announcement.
    pub async fn learn_set_announcement_favorite(
        &self,
        announcement_id: String,
        favorited: bool,
    ) -> Result<bool, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        inner
            .learn()
            .set_announcement_favorite(&announcement_id, favorited)
            .await
            .map_err(Into::into)
    }

    /// Builds an RFC 5545 `.ics` calendar from a JSON array of Learn event inputs.
    pub fn learn_build_ics_calendar(
        &self,
        calendar_name: String,
        events_json: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let events: Vec<crate::api::extra_services::LearnIcsEventInputDto> =
            serde_json::from_str(&events_json).map_err(|_| invalid_input("learn"))?;
        inner
            .learn()
            .build_learn_ics_calendar(calendar_name, events)
            .map_err(Into::into)
    }

    // -----------------------------------------------------------------------
    // Sports Phone & Venue Sub-Gaps
    // -----------------------------------------------------------------------

    /// Reads sports venue period availability slots as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn sports_venue_period_availability_json(
        &self,
        scene_uuid: String,
        site_uuid: String,
        site_type: String,
        start_date: String,
        end_date: String,
        start_time: String,
        end_time: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .sports()
            .read_venue_period_availability(
                &scene_uuid,
                &site_uuid,
                &site_type,
                &start_date,
                &end_date,
                &start_time,
                &end_time,
            )
            .await?;
        serialize_sdk_json("sports", &value)
    }

    /// Reads sports venue user credit records as JSON.
    pub async fn sports_venue_user_credit_json(
        &self,
        page_num: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .sports()
            .read_venue_user_credit(page_num, page_size)
            .await?;
        serialize_sdk_json("sports", &value)
    }

    /// Reads sports venue reservation history records as JSON.
    pub async fn sports_venue_history_records_json(
        &self,
        year: String,
        start_date: String,
        end_date: String,
        page_num: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .sports()
            .read_venue_history_records(&year, &start_date, &end_date, page_num, page_size)
            .await?;
        serialize_sdk_json("sports", &value)
    }

    /// Reads live sports venue `(scene_uuid, site_uuid, site_type)` samples as JSON.
    pub async fn sports_venue_scene_samples_json(
        &self,
        date: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let triples = inner
            .sports()
            .read_venue_scene_samples(&date)
            .await?;
        let items: Vec<serde_json::Value> = triples
            .into_iter()
            .map(|(scene_uuid, site_uuid, site_type)| {
                serde_json::json!({
                    "scene_uuid": scene_uuid,
                    "site_uuid": site_uuid,
                    "site_type": site_type,
                })
            })
            .collect();
        serialize_sdk_json("sports", &items)
    }

    /// Submits a sports venue reservation via the new venue API.
    #[allow(clippy::too_many_arguments)]
    pub async fn sports_venue_add_reserve(
        &self,
        scene_uuid: String,
        scene_use_type: Option<String>,
        site_uuid: String,
        site_type: Option<String>,
        resv_kind: String,
        resv_member: Vec<String>,
        reserve_time: Vec<VenueReserveTimeRangeDto>,
        pay_type: Option<String>,
        purchase_uuid: Option<String>,
        lock_key: Option<String>,
        ignore_error: Option<u32>,
        captcha: Option<String>,
    ) -> Result<VenueAddReserveReceiptDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let req = crate::sports_write::VenueAddReserveRequest {
            scene_uuid,
            scene_use_type,
            site_uuid,
            site_type,
            resv_kind,
            resv_member,
            reserve_time: reserve_time
                .into_iter()
                .map(|r| crate::sports_write::VenueReserveTimeRange {
                    start_time: r.start_time,
                    end_time: r.end_time,
                })
                .collect(),
            pay_type,
            purchase_uuid,
            lock_key,
            ignore_error,
            captcha,
        };
        let receipt = inner.sports().venue_add_reserve(&req).await?;
        Ok(VenueAddReserveReceiptDto {
            outcome: map_sports_write_outcome(receipt.outcome).to_owned(),
            resv_ids: receipt.resv_ids,
            has_period_conflict: receipt.has_period_conflict,
            code: receipt.code,
        })
    }

    /// Cancels a sports venue reservation via the new venue API.
    pub async fn sports_venue_cancel_reserve(
        &self,
        resv_uuid: String,
    ) -> Result<VenueCancelReserveReceiptDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let receipt = inner.sports().venue_cancel_reserve(&resv_uuid).await?;
        Ok(VenueCancelReserveReceiptDto {
            outcome: map_sports_write_outcome(receipt.outcome).to_owned(),
            code: receipt.code,
        })
    }

    // -----------------------------------------------------------------------
    // Registrar Exam Course & THOS Service Search
    // -----------------------------------------------------------------------

    /// Reads examination details for one specific course code/sequence/term.
    pub async fn registrar_exam_course(
        &self,
        course_code: String,
        course_sequence: String,
        term: String,
    ) -> Result<ExamReportResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner
            .registrar()
            .fetch_exam_course(&course_code, &course_sequence, &term)
            .await?;
        Ok(exam_report_result(result))
    }

    /// Searches and filters the THOS online service hall catalogue.
    #[allow(clippy::too_many_arguments)]
    pub async fn search_thos_services(
        &self,
        keyword: Option<String>,
        category_ids: Option<String>,
        unit_id: Option<String>,
        first_character: Option<String>,
        department: Option<String>,
        kind: Option<String>,
        open_only: bool,
        force_refresh: bool,
    ) -> Result<ServiceHallDirectoryResultDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let filter = crate::sdk::service_hall::ThosServiceFilter {
            keyword,
            category_ids,
            unit_id,
            first_character,
            department,
            kind,
            open_only,
        };
        let result = inner
            .service_hall()
            .search_services(filter, force_refresh)
            .await?;
        Ok(service_hall_directory_result(result))
    }

    // -----------------------------------------------------------------------
    // Extra Services (Campus Bus, Hall, Career, Library Traffic, Discover Lib,
    // Course Selection, Yuketang)
    // -----------------------------------------------------------------------

    /// Loads live campus shuttle timetable info as JSON.
    pub async fn campus_bus_live_info_json(&self) -> Result<String, SdkErrorDto> {
        let value = self.campus_bus_lock_free().live_info().await?;
        serialize_sdk_json("campus_bus", &value)
    }

    /// Loads live campus shuttle info or falls back to the built-in snapshot as JSON.
    pub async fn campus_bus_live_or_fallback_json(&self) -> Result<String, SdkErrorDto> {
        let value = self.campus_bus_lock_free().live_or_fallback().await;
        serialize_sdk_json("campus_bus", &value)
    }

    /// Returns the built-in offline campus shuttle timetable snapshot as JSON.
    pub fn campus_bus_builtin_snapshot_json(&self) -> Result<String, SdkErrorDto> {
        let value = crate::campus_bus_read::builtin_campus_bus_snapshot();
        serialize_sdk_json("campus_bus", &value)
    }
    pub async fn hall_recent_events_json(
        &self,
        channel: String,
        top: u32,
    ) -> Result<String, SdkErrorDto> {
        let ch = match channel.trim().to_ascii_lowercase().as_str() {
            "performance" | "190" => crate::sdk::hall::HallChannel::Performance,
            "movie" | "191" => crate::sdk::hall::HallChannel::Movie,
            "art_jungle" | "artjungle" | "193" => crate::sdk::hall::HallChannel::ArtJungle,
            "lecture" | "194" => crate::sdk::hall::HallChannel::Lecture,
            other => match other.parse::<u32>() {
                Ok(id) => crate::sdk::hall::HallChannel::Custom(id),
                Err(_) => return Err(invalid_input("hall")),
            },
        };
        let value = self.hall_lock_free().recent_events(ch, top as usize).await?;
        serialize_sdk_json("hall", &value)
    }

    /// Loads Tsinghua Hall monthly calendar events (`YYYY-MM`) as JSON.
    pub async fn hall_calendar_json(&self, year_month: String) -> Result<String, SdkErrorDto> {
        let value = self.hall_lock_free().calendar(&year_month).await?;
        serialize_sdk_json("hall", &value)
    }

    /// Loads paginated Tsinghua Hall schedule as JSON.
    pub async fn hall_schedule_json(&self, page: u32) -> Result<String, SdkErrorDto> {
        let value = self.hall_lock_free().schedule(page).await?;
        serialize_sdk_json("hall", &value)
    }

    /// Loads one Tsinghua Hall event detail as JSON.
    pub async fn hall_event_detail_json(&self, event_id: u64) -> Result<String, SdkErrorDto> {
        let value = self.hall_lock_free().event_detail(event_id).await?;
        serialize_sdk_json("hall", &value)
    }

    /// Loads today's Tsinghua Career Center fairs/talks as JSON.
    pub async fn career_today_fairs_json(&self) -> Result<String, SdkErrorDto> {
        let value = self.career_lock_free().today_fairs().await?;
        serialize_sdk_json("career", &value)
    }

    /// Loads Tsinghua Career Center events for one date (`YYYY-MM-DD`) as JSON.
    pub async fn career_day_events_json(&self, date: String) -> Result<String, SdkErrorDto> {
        let value = self.career_lock_free().day_events(&date).await?;
        serialize_sdk_json("career", &value)
    }

    /// Searches Tsinghua Career Center job posts as JSON.
    pub async fn career_job_posts_json(
        &self,
        keyword: Option<String>,
        employer: Option<String>,
        location: Option<String>,
        job_type: Option<String>,
        degree: Option<String>,
        page: u32,
    ) -> Result<String, SdkErrorDto> {
        let query = crate::sdk::career::CareerJobQuery {
            keyword,
            employer,
            location,
            job_type,
            degree,
            page,
        };
        let value = self.career_lock_free().job_posts(&query).await?;
        serialize_sdk_json("career", &value)
    }

    /// Loads career job post category tabs as JSON.
    pub async fn career_job_post_tabs_json(&self) -> Result<String, SdkErrorDto> {
        let value = self.career_lock_free().job_post_tabs().await?;
        serialize_sdk_json("career", &value)
    }

    /// Loads a single career job post detail (`zpxxid`) as JSON.
    pub async fn career_job_post_detail_json(
        &self,
        zpxxid: String,
    ) -> Result<String, SdkErrorDto> {
        let value = self.career_lock_free().job_post_detail(&zpxxid).await?;
        serialize_sdk_json("career", &value)
    }

    // -----------------------------------------------------------------------
    // Campus Extras (Off-Campus E-Resources, Regulations, Study Rooms, Archives)
    // -----------------------------------------------------------------------

    /// Loads the off-campus library e-resources navigation overview as JSON.
    pub async fn campus_extras_off_campus_eresources_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .campus_extras()
            .off_campus_eresources()
            .await?;
        serialize_sdk_json("campus_extras", &value)
    }

    /// Loads the campus regulations search index overview as JSON.
    pub async fn campus_extras_regulations_index_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.campus_extras().regulations_index().await?;
        serialize_sdk_json("campus_extras", &value)
    }

    /// Loads the teaching building study rooms overview as JSON.
    pub async fn campus_extras_teaching_building_rooms_overview_json(
        &self,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .campus_extras()
            .teaching_building_rooms_overview()
            .await?;
        serialize_sdk_json("campus_extras", &value)
    }

    /// Loads the graduate archive destination query overview as JSON.
    pub async fn campus_extras_archive_destination_overview_json(
        &self,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .campus_extras()
            .archive_destination_overview()
            .await?;
        serialize_sdk_json("campus_extras", &value)
    }

    /// Loads Tsinghua Library real-time occupancy snapshot as JSON.
    pub async fn library_traffic_snapshot_json(&self) -> Result<String, SdkErrorDto> {
        let value = self.library_traffic_lock_free().snapshot().await?;
        serialize_sdk_json("library_traffic", &value)
    }

    /// Loads Tsinghua Library seat overview across buildings as JSON.
    pub async fn library_traffic_seat_overview_json(&self) -> Result<String, SdkErrorDto> {
        let value = self.library_traffic_lock_free().seat_overview().await?;
        serialize_sdk_json("library_traffic", &value)
    }

    /// Loads current Tsinghua Library inside headcount.
    pub async fn library_traffic_inside_count(&self) -> Result<u32, SdkErrorDto> {
        self.library_traffic_lock_free()
            .inside_count()
            .await
            .map_err(Into::into)
    }

    /// Lists Discover Library search scopes as JSON.
    pub async fn discover_lib_scopes_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.discover_lib().scopes().await?;
        serialize_sdk_json("discover_lib", &value)
    }

    /// Searches Discover Library catalog as JSON.
    pub async fn discover_lib_search_json(
        &self,
        keyword: String,
        scope: String,
        sort: String,
        q_include: String,
        offset: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let options = crate::sdk::discover_lib::DiscoverSearchOptions {
            scope,
            sort,
            q_include,
            offset,
            page_size,
        };
        let value = inner.discover_lib().search(&keyword, &options).await?;
        serialize_sdk_json("discover_lib", &value)
    }

    /// Fetches Alma real-time physical holdings and copy counts as JSON.
    pub async fn discover_lib_alma_holdings_json(
        &self,
        mms_id_or_url: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .discover_lib()
            .alma_holdings(&mms_id_or_url)
            .await?;
        serialize_sdk_json("discover_lib", &value)
    }

    /// Loads Discover Library account counters as JSON.
    pub async fn discover_lib_counters_json(&self, lang: String) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.discover_lib().counters(&lang).await?;
        serialize_sdk_json("discover_lib", &value)
    }

    /// Loads Discover Library current loans as JSON.
    pub async fn discover_lib_loans_json(
        &self,
        offset: u32,
        bulk: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.discover_lib().loans(offset, bulk).await?;
        serialize_sdk_json("discover_lib", &value)
    }

    /// Loads Discover Library loan history as JSON.
    pub async fn discover_lib_loan_history_json(
        &self,
        offset: u32,
        bulk: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.discover_lib().loan_history(offset, bulk).await?;
        serialize_sdk_json("discover_lib", &value)
    }

    /// Loads Discover Library active hold requests as JSON.
    pub async fn discover_lib_requests_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.discover_lib().requests().await?;
        serialize_sdk_json("discover_lib", &value)
    }

    /// Loads Discover Library fines as JSON.
    pub async fn discover_lib_fines_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.discover_lib().fines().await?;
        serialize_sdk_json("discover_lib", &value)
    }

    /// Loads selected courses from course selection (`zhjwxk`/`yjsy`) as JSON.
    pub async fn course_selection_selected_courses_json(
        &self,
        stage: String,
        term: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let parsed_stage = parse_course_selection_stage(&stage)?;
        let value = inner
            .course_selection()
            .with_stage(parsed_stage)
            .selected_courses(&term)
            .await?;
        serialize_sdk_json("course_selection", &value)
    }

    /// Loads wish-list courses from course selection (`zhjwxk`/`yjsy`) as JSON.
    pub async fn course_selection_wish_list_json(
        &self,
        stage: String,
        term: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let parsed_stage = parse_course_selection_stage(&stage)?;
        let value = inner
            .course_selection()
            .with_stage(parsed_stage)
            .wish_list(&term)
            .await?;
        serialize_sdk_json("course_selection", &value)
    }

    /// Searches the Tsinghua course selection catalog as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn course_selection_search_catalog_json(
        &self,
        stage: String,
        term: String,
        course_code: Option<String>,
        course_sequence: Option<String>,
        course_name: Option<String>,
        department: Option<String>,
        instructor: Option<String>,
        page: Option<u32>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let parsed_stage = parse_course_selection_stage(&stage)?;
        let query = crate::sdk::course_selection::CourseCatalogQuery {
            term,
            course_code,
            course_sequence,
            course_name,
            department,
            instructor,
            page,
        };
        let value = inner
            .course_selection()
            .with_stage(parsed_stage)
            .search_catalog(&query)
            .await?;
        serialize_sdk_json("course_selection", &value)
    }

    /// Loads Yuketang user info as JSON.
    pub async fn yuketang_user_info_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.yuketang().user_info().await?;
        serialize_sdk_json("yuketang", &value)
    }

    /// Loads Yuketang enrolled courses as JSON.
    pub async fn yuketang_courses_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.yuketang().courses().await?;
        serialize_sdk_json("yuketang", &value)
    }

    /// Loads Yuketang classroom activity logs as JSON.
    pub async fn yuketang_learn_logs_json(
        &self,
        classroom_id: u64,
        page: u32,
        offset: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .yuketang()
            .learn_logs(classroom_id, page, offset)
            .await?;
        serialize_sdk_json("yuketang", &value)
    }

    /// Loads Yuketang card detail as JSON.
    pub async fn yuketang_card_detail_json(
        &self,
        classroom_id: u64,
        card_id: u64,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .yuketang()
            .card_detail(classroom_id, card_id)
            .await?;
        serialize_sdk_json("yuketang", &value)
    }

    /// Loads Yuketang presentation detail as JSON.
    pub async fn yuketang_presentation_json(
        &self,
        presentation_id: u64,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.yuketang().presentation(presentation_id).await?;
        serialize_sdk_json("yuketang", &value)
    }

    /// Loads Yuketang lesson replay info as JSON.
    pub async fn yuketang_replay_info_json(
        &self,
        lesson_id: u64,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.yuketang().replay_info(lesson_id).await?;
        serialize_sdk_json("yuketang", &value)
    }

    /// Starts a WeChat / Yuketang app QR code login session on `pro.yuketang.cn`.
    pub async fn yuketang_start_qr_login(&self) -> Result<YuketangQrLoginSessionDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let session = inner.yuketang().start_qr_login().await?;
        Ok(YuketangQrLoginSessionDto {
            qr_content: session.qr_content,
            qr_image: session.qr_image,
            token: session.token,
            expires_at: session.expires_at.map(|dt| dt.to_rfc3339()),
        })
    }

    /// Long-polls QR login confirmation for `token` up to `timeout_secs` seconds.
    pub async fn yuketang_poll_qr_login(
        &self,
        token: String,
        timeout_secs: u32,
    ) -> Result<YuketangQrLoginPollDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let timeout = std::time::Duration::from_secs(u64::from(timeout_secs.clamp(1, 180)));
        let poll = inner.yuketang().poll_qr_login(&token, timeout).await?;
        Ok(match poll {
            crate::yuketang_read::YuketangQrLoginPollResult::Pending => YuketangQrLoginPollDto {
                status: String::from("pending"),
                user_id: None,
                has_session_cookie: false,
                totp_flow: None,
                totp_token: None,
                message: None,
            },
            crate::yuketang_read::YuketangQrLoginPollResult::Authenticated {
                user_id,
                has_session_cookie,
                ..
            } => YuketangQrLoginPollDto {
                status: String::from("authenticated"),
                user_id,
                has_session_cookie,
                totp_flow: None,
                totp_token: None,
                message: None,
            },
            crate::yuketang_read::YuketangQrLoginPollResult::TotpRequired { flow, token } => {
                YuketangQrLoginPollDto {
                    status: String::from("totp_required"),
                    user_id: None,
                    has_session_cookie: false,
                    totp_flow: Some(flow),
                    totp_token: Some(token),
                    message: None,
                }
            }
            crate::yuketang_read::YuketangQrLoginPollResult::Expired { message } => {
                YuketangQrLoginPollDto {
                    status: String::from("expired"),
                    user_id: None,
                    has_session_cookie: false,
                    totp_flow: None,
                    totp_token: None,
                    message: Some(message),
                }
            }
        })
    }

    /// Checks whether the shared client holds an active Yuketang session.
    pub async fn yuketang_check_login_status(&self) -> Result<YuketangLoginStatusDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let status = inner.yuketang().check_login_status().await?;
        Ok(YuketangLoginStatusDto {
            authenticated: status.authenticated,
            has_session_cookie: status.has_session_cookie,
            user: status.user.map(|u| YuketangUserInfoDto {
                user_id: u.user_id,
                name: u.name,
                school_number: u.school_number,
                school_name: u.school_name,
                avatar_url: u.avatar_url,
                email: u.email,
            }),
        })
    }

    // -----------------------------------------------------------------------
    // Tsinghua Cloud (Seafile Pro)
    // -----------------------------------------------------------------------

    /// Loads public Tsinghua Cloud Seafile server metadata as JSON.
    pub async fn cloud_server_info_json(
        &self,
        auth_mode: Option<String>,
        auth_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let value = inner.cloud().with_auth(auth).server_info().await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Lists accessible Tsinghua Cloud libraries as JSON.
    pub async fn cloud_repos_json(
        &self,
        auth_mode: Option<String>,
        auth_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let value = inner.cloud().with_auth(auth).repos().await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Lists directory entries inside `path` of Tsinghua Cloud library `repo_id` as JSON.
    pub async fn cloud_list_dir_json(
        &self,
        repo_id: String,
        path: String,
        auth_mode: Option<String>,
        auth_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let value = inner
            .cloud()
            .with_auth(auth)
            .list_dir(&repo_id, &path)
            .await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Searches files in Tsinghua Cloud as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn cloud_search_files_json(
        &self,
        query: String,
        repo_id: Option<String>,
        page: Option<u32>,
        per_page: Option<u32>,
        auth_mode: Option<String>,
        auth_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let value = inner
            .cloud()
            .with_auth(auth)
            .search_files(&query, repo_id.as_deref(), page, per_page)
            .await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Resolves a temporary direct download URL for a Tsinghua Cloud file.
    pub async fn cloud_download_link(
        &self,
        repo_id: String,
        path: String,
        reuse: bool,
        auth_mode: Option<String>,
        auth_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        inner
            .cloud()
            .with_auth(auth)
            .download_link(&repo_id, &path, reuse)
            .await
            .map_err(Into::into)
    }

    /// Downloads a Tsinghua Cloud file directly to `save_path` on local disk.
    pub async fn cloud_download_file(
        &self,
        repo_id: String,
        path: String,
        save_path: String,
    ) -> Result<CloudFileDownloadDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        if repo_id.trim().is_empty() || path.trim().is_empty() || save_path.trim().is_empty() {
            return Err(invalid_input("cloud"));
        }
        let saved = inner
            .cloud()
            .download_file(&repo_id, &path, &save_path)
            .await
            .map_err(|err| {
                let mut dto: SdkErrorDto = err.into();
                dto.service = "cloud".to_owned();
                dto
            })?;
        Ok(CloudFileDownloadDto {
            repo_id: saved.repo_id,
            path: saved.path,
            file_name: saved.file_name,
            save_path: saved.output_path,
            bytes_written: saved.bytes_written,
            generated_at: saved.generated_at,
            source: saved.source,
            status: saved.status,
        })
    }

    /// Lists Tsinghua Cloud share links as JSON.
    pub async fn cloud_share_links_json(
        &self,
        repo_id: Option<String>,
        path: Option<String>,
        auth_mode: Option<String>,
        auth_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let value = inner
            .cloud()
            .with_auth(auth)
            .share_links(repo_id.as_deref(), path.as_deref())
            .await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Creates a new directory in Tsinghua Cloud and returns the write receipt as JSON.
    pub async fn cloud_create_dir_json(
        &self,
        repo_id: String,
        path: String,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        let value = cloud.create_dir(&repo_id, &path).await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Deletes a directory in Tsinghua Cloud and returns the write receipt as JSON.
    pub async fn cloud_delete_dir_json(
        &self,
        repo_id: String,
        path: String,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        let value = cloud.delete_dir(&repo_id, &path).await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Deletes a file in Tsinghua Cloud and returns the write receipt as JSON.
    pub async fn cloud_delete_file_json(
        &self,
        repo_id: String,
        path: String,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        let value = cloud.delete_file(&repo_id, &path).await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Renames a file or directory in Tsinghua Cloud and returns the write receipt as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn cloud_rename_entry_json(
        &self,
        repo_id: String,
        path: String,
        new_name: String,
        is_dir: bool,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        let value = cloud.rename_entry(&repo_id, &path, &new_name, is_dir).await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Obtains a temporary Seafile upload link for `parent_dir` in `repo_id`.
    pub async fn cloud_get_upload_link(
        &self,
        repo_id: String,
        parent_dir: String,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        cloud
            .get_upload_link(&repo_id, &parent_dir)
            .await
            .map_err(Into::into)
    }

    /// Uploads raw file bytes to an upload link and returns the upload result as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn cloud_upload_file_bytes_json(
        &self,
        upload_link: String,
        parent_dir: String,
        filename: String,
        bytes: Vec<u8>,
        replace: bool,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        let value = cloud
            .upload_file_bytes(&upload_link, &parent_dir, &filename, &bytes, replace)
            .await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Creates a share link for a Tsinghua Cloud file or directory and returns it as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn cloud_create_share_link_json(
        &self,
        repo_id: String,
        path: String,
        password: Option<String>,
        expire_days: Option<u32>,
        can_edit: Option<bool>,
        can_download: Option<bool>,
        can_upload: Option<bool>,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        let permissions = if can_edit.is_some() || can_download.is_some() || can_upload.is_some() {
            Some(crate::sdk::cloud::CloudSharePermissions {
                can_edit: can_edit.unwrap_or(false),
                can_download: can_download.unwrap_or(false),
                can_upload: can_upload.unwrap_or(false),
            })
        } else {
            None
        };
        let value = cloud
            .create_share_link(
                &repo_id,
                &path,
                password.as_deref(),
                expire_days,
                permissions.as_ref(),
            )
            .await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Deletes a Tsinghua Cloud share link by token and returns the write receipt as JSON.
    pub async fn cloud_delete_share_link_json(
        &self,
        token: String,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        let value = cloud.delete_share_link(&token).await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Compares local files in `local_sync_dir` against the remote Cloud sync repository as JSON.
    pub async fn cloud_inspect_sync_diff_json(
        &self,
        local_sync_dir: String,
        repo_id_override: Option<String>,
        auth_mode: Option<String>,
        auth_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let value = inner
            .cloud()
            .with_auth(auth)
            .inspect_sync_diff(&local_sync_dir, repo_id_override.as_deref())
            .await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Pushes selected (or all modified) local files from `local_sync_dir` to Cloud sync as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn cloud_push_sync_json(
        &self,
        local_sync_dir: String,
        repo_id_override: Option<String>,
        relative_paths: Vec<String>,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        csrf_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let mut cloud = inner.cloud().with_auth(auth);
        if let Some(csrf) = csrf_token {
            cloud = cloud.with_csrf_token(csrf);
        }
        let value = cloud
            .push_sync(&local_sync_dir, repo_id_override.as_deref(), &relative_paths)
            .await?;
        serialize_sdk_json("cloud", &value)
    }

    /// Pulls selected (or all remote-newer) files from Cloud sync into `local_sync_dir` as JSON.
    pub async fn cloud_pull_sync_json(
        &self,
        local_sync_dir: String,
        repo_id_override: Option<String>,
        relative_paths: Vec<String>,
        auth_mode: Option<String>,
        auth_token: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let value = inner
            .cloud()
            .with_auth(auth)
            .pull_sync(&local_sync_dir, repo_id_override.as_deref(), &relative_paths)
            .await?;
        serialize_sdk_json("cloud", &value)
    }

    // -----------------------------------------------------------------------
    // Tsinghua Student Mail (Coremail XT5)
    // -----------------------------------------------------------------------

    /// Lists all Coremail mailbox folders as JSON.
    pub async fn mail_folders_json(&self, sid: String) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.mail().with_sid(sid).folders().await?;
        serialize_sdk_json("mail", &value)
    }

    /// Lists messages in `folder_id` starting at `start` with page size `limit` as JSON.
    pub async fn mail_messages_json(
        &self,
        sid: String,
        folder_id: i64,
        start: u32,
        limit: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .mail()
            .with_sid(sid)
            .messages(folder_id, start, limit)
            .await?;
        serialize_sdk_json("mail", &value)
    }

    /// Reads a single Coremail message by ID as JSON, optionally marking it read.
    pub async fn mail_read_message_json(
        &self,
        sid: String,
        message_id: String,
        mark_read: bool,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .mail()
            .with_sid(sid)
            .read_message(&message_id, mark_read)
            .await?;
        serialize_sdk_json("mail", &value)
    }

    /// Fetches Coremail user mailbox attributes as JSON.
    pub async fn mail_user_attrs_json(&self, sid: String) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.mail().with_sid(sid).user_attrs().await?;
        serialize_sdk_json("mail", &value)
    }

    /// Saves a composed email as a draft via Coremail and returns the compose result as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn mail_save_draft_json(
        &self,
        sid: String,
        account: Option<String>,
        to: Vec<String>,
        cc: Vec<String>,
        bcc: Vec<String>,
        subject: String,
        content: String,
        is_html: bool,
        draft_id: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let req = crate::sdk::mail::MailComposeRequest {
            account,
            to,
            cc,
            bcc,
            subject,
            content,
            is_html,
            draft_id,
        };
        let value = inner.mail().with_sid(sid).save_draft(&req).await?;
        serialize_sdk_json("mail", &value)
    }

    /// Marks one or more Coremail messages as read or unread and returns the mutation result as JSON.
    pub async fn mail_mark_read_json(
        &self,
        sid: String,
        mids: Vec<String>,
        read: bool,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .mail()
            .with_sid(sid)
            .mark_read(&mids, read)
            .await?;
        serialize_sdk_json("mail", &value)
    }

    /// Marks one or more Coremail messages as flagged or unflagged and returns the mutation result as JSON.
    pub async fn mail_mark_flagged_json(
        &self,
        sid: String,
        mids: Vec<String>,
        flagged: bool,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .mail()
            .with_sid(sid)
            .mark_flagged(&mids, flagged)
            .await?;
        serialize_sdk_json("mail", &value)
    }

    /// Moves one or more Coremail messages to `target_fid` and returns the mutation result as JSON.
    pub async fn mail_move_messages_json(
        &self,
        sid: String,
        mids: Vec<String>,
        target_fid: i64,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .mail()
            .with_sid(sid)
            .move_messages(&mids, target_fid)
            .await?;
        serialize_sdk_json("mail", &value)
    }

    /// Deletes one or more Coremail messages and returns the mutation result as JSON.
    pub async fn mail_delete_messages_json(
        &self,
        sid: String,
        mids: Vec<String>,
        permanent: bool,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .mail()
            .with_sid(sid)
            .delete_messages(&mids, permanent)
            .await?;
        serialize_sdk_json("mail", &value)
    }

    /// Reads one page of issued e-invoices with extended display metadata
    /// (invoice code, payer/seller, check code, status, payment date/channel, etc.)
    /// as JSON while registering opaque `reference_id` handles for
    /// [`ClientHandle::invoice_document_result`].
    pub async fn invoice_list_detailed_json(
        &self,
        page: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner.invoice().list_detailed(page).await?;
        let metadata = result.metadata().clone();
        let (page_data, details) = result.into_data();
        self.refs.write().expect("refs").invoice_references.clear();
        let mut items = Vec::with_capacity(page_data.records.len());
        for (idx, record) in page_data.records.into_iter().enumerate() {
            let reference_id = format!("inv-{}", uuid::Uuid::new_v4().simple());
            self.refs.write().expect("refs").invoice_references
                .insert(reference_id.clone(), record.reference.clone());
            let ext = details.get(idx).cloned().unwrap_or_default();
            items.push(serde_json::json!({
                "business_no": record.business_no,
                "title": record.title,
                "issuer_department": record.issuer_department,
                "payment_item": record.payment_item,
                "invoice_no": record.invoice_no,
                "issued_on": record.issued_on,
                "note": record.note,
                "kind": record.kind,
                "reimbursable": record.reimbursable,
                "red_letter": record.red_letter,
                "bill_amount_cents": record.bill_amount_cents,
                "invoice_amount_cents": record.invoice_amount_cents,
                "tax_amount_cents": record.tax_amount_cents,
                "reference_id": reference_id,
                "invoice_code": ext.invoice_code,
                "payer_name": ext.payer_name,
                "payer_tax_no": ext.payer_tax_no,
                "seller_name": ext.seller_name,
                "check_code": ext.check_code,
                "status": ext.status,
                "payment_date": ext.payment_date,
                "payment_channel": ext.payment_channel,
                "tax_rate": ext.tax_rate,
                "preview_url": ext.preview_url,
                "extra_fields": ext.extra_fields,
            }));
        }
        let payload = serde_json::json!({
            "total": page_data.total,
            "source": format!("{:?}", metadata.source()),
            "records": items,
        });
        serialize_sdk_json("invoice", &payload)
    }

    /// Reads teaching building study room scenes / buildings (`GET /site/api/site/scene/list`) as JSON.
    pub async fn teaching_study_room_scenes_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner.teaching_study_room().scenes().await?;
        serialize_sdk_json("teaching_study_room", &value)
    }

    /// Reads selectable teaching building study rooms (`GET /site/api/site/choose`) as JSON.
    pub async fn teaching_study_room_choose_sites_json(
        &self,
        scene_uuid: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .teaching_study_room()
            .choose_sites(&scene_uuid)
            .await?;
        serialize_sdk_json("teaching_study_room", &value)
    }

    /// Reads daily teaching building study room availability slots (`GET /site/api/reserve/current/page`) as JSON.
    pub async fn teaching_study_room_availability_json(
        &self,
        scene_uuid: String,
        date: String,
        page_num: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .teaching_study_room()
            .availability(&scene_uuid, &date, page_num, page_size)
            .await?;
        serialize_sdk_json("teaching_study_room", &value)
    }

    /// Reads active personal teaching building study room reservations (`GET /site/api/reserve/reserveRecord`) as JSON.
    pub async fn teaching_study_room_my_reservations_json(
        &self,
        page_num: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .teaching_study_room()
            .my_reservations(page_num, page_size)
            .await?;
        serialize_sdk_json("teaching_study_room", &value)
    }

    /// Reads historical personal teaching building study room reservations (`GET /site/api/reserve/historyRecord`) as JSON.
    pub async fn teaching_study_room_history_reservations_json(
        &self,
        year: String,
        start_date: String,
        end_date: String,
        page_num: u32,
        page_size: u32,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .teaching_study_room()
            .history_reservations(&year, &start_date, &end_date, page_num, page_size)
            .await?;
        serialize_sdk_json("teaching_study_room", &value)
    }

    /// Submits a teaching building study room reservation (`POST /site/api/reserve/addReserve`) and returns the receipt as JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn teaching_study_room_add_reserve_json(
        &self,
        scene_uuid: String,
        site_uuid: String,
        reserve_date: String,
        start_time: String,
        end_time: String,
        title: String,
        member_ids: Vec<String>,
        remark: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let req = crate::TeachingStudyRoomAddReserveRequest {
            scene_uuid,
            site_uuid,
            reserve_date,
            start_time,
            end_time,
            title,
            member_ids,
            remark,
        };
        let value = inner.teaching_study_room().add_reserve(&req).await?;
        serialize_sdk_json("teaching_study_room", &value)
    }

    /// Cancels a teaching building study room reservation (`POST /site/api/reserve/cancelReserve`) and returns the receipt as JSON.
    pub async fn teaching_study_room_cancel_reserve_json(
        &self,
        reserve_uuid: String,
        reason: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let value = inner
            .teaching_study_room()
            .cancel_reserve(&reserve_uuid, reason.as_deref())
            .await?;
        serialize_sdk_json("teaching_study_room", &value)
    }

    /// Prepares a domain-allowlisted WebView session handoff (normalized
    /// `targetUrl`, `authenticated`, `cookies`, `note`) as camelCase JSON.
    fn resolve_learn_webview_handles(&self, target_url: &str) -> String {
        let refs = self.refs.read().expect("refs");
        resolve_learn_webview_handles_with_maps(
            target_url,
            &refs.learn_course_references,
            &refs.learn_homework_references,
        )
    }

    pub async fn prepare_webview_session_json(
        &self,
        target_url: String,
    ) -> Result<String, SdkErrorDto> {
        let resolved_target = self.resolve_learn_webview_handles(&target_url);
        let mut inner = self.inner.lock().await;
        let handoff = inner
            .runtime_mut()
            .prepare_webview_session(resolved_target)
            .await
            .map_err(|msg| runtime_string_error("webview", &msg))?;
        serialize_sdk_json("webview", &handoff)
    }

    /// Loads the editable semester schedule workspace (schedule, courses,
    /// course links, removed events, and conflict IDs) as JSON.
    pub async fn schedule_workspace_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let workspace = inner
            .runtime_mut()
            .load_schedule_workspace()
            .await
            .map_err(|msg| runtime_string_error("registrar", &msg))?;
        serialize_sdk_json("registrar", &workspace)
    }

    /// Loads the editable semester schedule workspace under an explicit read policy
    /// (`CacheOnly`, `PreferFreshCache`, or `Refresh`) as JSON.
    pub async fn schedule_workspace_with_policy_json(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_schedule_workspace(require_fresh) {
                Ok(Some(workspace)) => return serialize_sdk_json("registrar", &workspace),
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Registrar,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::Registrar).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let rt_policy = match policy {
            ReadPolicyDto::CacheOnly => crate::api::runtime::RuntimeReadPolicy::CacheOnly,
            ReadPolicyDto::PreferFreshCache => {
                crate::api::runtime::RuntimeReadPolicy::PreferFreshCache
            }
            ReadPolicyDto::Refresh | ReadPolicyDto::RefreshOrCached => {
                crate::api::runtime::RuntimeReadPolicy::Refresh
            }
        };
        let workspace = inner
            .runtime_mut()
            .load_schedule_workspace_with_policy(rt_policy)
            .await
            .map_err(|msg| {
                if matches!(policy, ReadPolicyDto::CacheOnly) {
                    SdkErrorDto {
                        service: "registrar".to_owned(),
                        code: "cache_miss".to_owned(),
                        retry_after_ms: None,
                        diagnostic_id: uuid::Uuid::new_v4().to_string(),
                    }
                } else {
                    runtime_string_error("registrar", &msg)
                }
            })?;
        serialize_sdk_json("registrar", &workspace)
    }

    pub async fn registrar_semester_schedule_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<SemesterScheduleResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_semester_schedule(require_fresh) {
                Ok(Some((dto, cache_source))) => {
                    let metadata = crate::client::cached_read_metadata(
                        crate::error::Service::Registrar,
                        &dto.generated_at,
                        &dto.source,
                        &dto.status,
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    let mapped = crate::client::map_semester_schedule(dto)?;
                    return Ok(semester_schedule_result(ReadResult::new(mapped, metadata)));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Registrar,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::Registrar).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .registrar()
            .semester_schedule_with_policy(policy.into())
            .await?;
        Ok(semester_schedule_result(result))
    }

    pub async fn registrar_grades_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<GradeReportResultDto, SdkErrorDto> {
        self.registrar_grades_by_source_with_policy(GradeSourceDto::ChineseTranscript, policy)
            .await
    }

    pub async fn registrar_grades_by_source_with_policy(
        &self,
        source: GradeSourceDto,
        policy: ReadPolicyDto,
    ) -> Result<GradeReportResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            let sdk_source: GradeSource = source.into();
            match self
                .local_read_hub
                .read_grades(sdk_source.into(), require_fresh)
            {
                Ok(Some((dto, cache_source))) => {
                    let metadata = crate::client::registrar_optional_metadata(
                        dto.generated_at.as_deref(),
                        dto.source.as_deref(),
                        dto.status.as_deref(),
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    let report = crate::client::map_grade_report(dto)?;
                    return Ok(grade_report_result(ReadResult::new(report, metadata)));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Registrar,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::Registrar).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .registrar()
            .grades_by_source_with_policy(source.into(), policy.into())
            .await?;
        Ok(grade_report_result(result))
    }

    pub async fn registrar_exams_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<ExamReportResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_exams(require_fresh) {
                Ok(Some((dto, cache_source))) => {
                    let metadata = crate::client::registrar_optional_metadata(
                        dto.generated_at.as_deref(),
                        dto.source.as_deref(),
                        dto.status.as_deref(),
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    let stage = match dto.stage.as_str() {
                        "undergraduate" => AcademicStage::Undergraduate,
                        "graduate" => AcademicStage::Graduate,
                        _ => {
                            return Err(crate::error::Error::new(
                                crate::error::Service::Registrar,
                                crate::error::ErrorCode::InvalidResponse,
                            )
                            .into());
                        }
                    };
                    if usize::try_from(dto.exam_count).ok() != Some(dto.exams.len()) {
                        return Err(crate::error::Error::new(
                            crate::error::Service::Registrar,
                            crate::error::ErrorCode::InvalidResponse,
                        )
                        .into());
                    }
                    let exams = dto
                        .exams
                        .into_iter()
                        .map(crate::client::map_exam)
                        .collect::<Result<Vec<_>, _>>()?;
                    let report = ExamReport::new(stage, exams);
                    return Ok(exam_report_result(ReadResult::new(report, metadata)));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Registrar,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::Registrar).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .registrar()
            .exams_with_policy(policy.into())
            .await?;
        Ok(exam_report_result(result))
    }

    pub async fn learn_courses_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<LearnCourseCatalogResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_learn_courses(require_fresh) {
                Ok(Some((dto, cache_source, client_id))) => {
                    let metadata = crate::client::course_metadata(&dto, cache_source)?;
                    let mut seen = std::collections::HashSet::new();
                    let mut course_ids = Vec::with_capacity(dto.courses.len());
                    for course in &dto.courses {
                        if !crate::learn_api::valid_selector(&course.course_id)
                            || course.title.trim().is_empty()
                            || course.title.chars().any(char::is_control)
                            || !seen.insert(course.course_id.clone())
                        {
                            return Err(crate::error::Error::new(
                                crate::error::Service::Learn,
                                crate::error::ErrorCode::InvalidResponse,
                            )
                            .into());
                        }
                        course_ids.push(course.course_id.clone());
                    }
                    let generation = self
                        .local_read_hub
                        .record_learn_catalog(dto.semester.clone(), course_ids);
                    let courses = dto
                        .courses
                        .into_iter()
                        .map(|course| {
                            crate::learn_api::Course::new(
                                CourseRef::new(client_id, generation, course.course_id),
                                course.course_code,
                                course.title,
                                course.instructor,
                                course.semester,
                            )
                        })
                        .collect();
                    let result = ReadResult::new(CourseCatalog::new(dto.semester, courses), metadata);
                    let mut refs = self.refs.write().expect("refs");
                    let refs = &mut *refs;
                    let mapped =
                        learn_course_catalog_result(result, &mut refs.learn_course_references);
                    retain_valid_learn_sub_references(
                        &refs.learn_course_references,
                        &mut refs.learn_homework_references,
                        &mut refs.learn_course_file_references,
                    );
                    return Ok(mapped);
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Learn,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::Learn).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner.learn().courses_with_policy(policy.into()).await?;
        let mut refs = self.refs.write().expect("refs");
        let refs = &mut *refs;
        let dto = learn_course_catalog_result(result, &mut refs.learn_course_references);
        retain_valid_learn_sub_references(
            &refs.learn_course_references,
            &mut refs.learn_homework_references,
            &mut refs.learn_course_file_references,
        );
        Ok(dto)
    }

    pub async fn campus_card_account_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<CampusCardAccountResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_campus_card_account(require_fresh) {
                Ok(Some((dto, cache_source))) => {
                    let metadata = crate::client::cached_read_metadata(
                        crate::error::Service::CampusCard,
                        &dto.generated_at,
                        &dto.source,
                        &dto.status,
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    let account = CampusCardAccount::from_runtime(dto.account)?;
                    return Ok(campus_card_account_result(ReadResult::new(account, metadata)));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::CampusCard,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure
                        .into_sdk_error(crate::error::Service::CampusCard)
                        .into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .campus_card()
            .account_with_policy(policy.into())
            .await?;
        Ok(campus_card_account_result(result))
    }

    pub async fn electricity_remainder_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<ElectricityRemainderResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_electricity_remainder(require_fresh) {
                Ok(Some((dto, cache_source))) => {
                    let metadata = crate::client::cached_read_metadata(
                        crate::error::Service::Electricity,
                        &dto.generated_at,
                        &dto.source,
                        &dto.status,
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    let value = ElectricityRemainder::from_runtime(
                        crate::api::runtime::ElectricityRemainderDto {
                            remainder: dto.remainder,
                            update_time: dto.update_time,
                        },
                    )?;
                    return Ok(electricity_remainder_result(ReadResult::new(value, metadata)));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Electricity,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure
                        .into_sdk_error(crate::error::Service::Electricity)
                        .into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .electricity()
            .remainder_with_policy(policy.into())
            .await?;
        Ok(electricity_remainder_result(result))
    }

    pub async fn electricity_payment_history_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<ElectricityPaymentHistoryResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_electricity_payment_history(require_fresh) {
                Ok(Some((dto, cache_source))) => {
                    let metadata = crate::client::cached_read_metadata(
                        crate::error::Service::Electricity,
                        &dto.generated_at,
                        &dto.source,
                        &dto.status,
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    let value = ElectricityPaymentHistory::from_runtime(
                        crate::api::runtime::ElectricityPaymentHistoryDto {
                            records: dto.records,
                            empty: dto.empty,
                        },
                    )?;
                    return Ok(electricity_payment_history_result(ReadResult::new(
                        value, metadata,
                    )));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Electricity,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure
                        .into_sdk_error(crate::error::Service::Electricity)
                        .into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .electricity()
            .payment_history_with_policy(policy.into())
            .await?;
        Ok(electricity_payment_history_result(result))
    }

    pub async fn campus_card_transactions_with_policy(
        &self,
        start_date: String,
        end_date: String,
        transaction_type: CampusCardTransactionTypeDto,
        policy: ReadPolicyDto,
    ) -> Result<CampusCardTransactionsResultDto, SdkErrorDto> {
        let parsed_type = transaction_type.try_into()?;
        let range = CampusCardTransactionRange::new(&start_date, &end_date, parsed_type)?;
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_campus_card_transactions(
                range.start_date(),
                range.end_date(),
                range.transaction_type().wire_value(),
                require_fresh,
            ) {
                Ok(Some((dto, cache_source))) => {
                    let metadata = crate::client::cached_read_metadata(
                        crate::error::Service::CampusCard,
                        &dto.generated_at,
                        &dto.source,
                        &dto.status,
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    let transactions = CampusCardTransactions::from_runtime(dto, range)?;
                    return Ok(campus_card_transactions_result(ReadResult::new(
                        transactions,
                        metadata,
                    )));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::CampusCard,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure
                        .into_sdk_error(crate::error::Service::CampusCard)
                        .into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .campus_card()
            .transactions_with_policy(range, policy.into())
            .await?;
        Ok(campus_card_transactions_result(result))
    }

    pub async fn classroom_buildings_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<ClassroomBuildingsResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_classroom_buildings(require_fresh) {
                Ok(Some((dto, cache_source, owner_id, generation))) => {
                    let metadata = crate::client::cached_read_metadata(
                        crate::error::Service::Classrooms,
                        &dto.generated_at,
                        &dto.source,
                        &dto.status,
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    let buildings = crate::client::map_classroom_building_records(
                        dto.buildings,
                        owner_id,
                        generation,
                    )?;
                    let result = ReadResult::new(ClassroomBuildings::new(buildings), metadata);
                    return Ok(classroom_buildings_result(
                        result,
                        &mut self.refs.write().expect("refs").classroom_building_references,
                    ));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Classrooms,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure
                        .into_sdk_error(crate::error::Service::Classrooms)
                        .into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .classrooms()
            .buildings_with_policy(policy.into())
            .await?;
        Ok(classroom_buildings_result(
            result,
            &mut self.refs.write().expect("refs").classroom_building_references,
        ))
    }

    pub async fn library_directory_with_policy(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<LibraryDirectoryResultDto, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            let require_fresh = matches!(policy, ReadPolicyDto::PreferFreshCache);
            match self.local_read_hub.read_library_area_tree(require_fresh) {
                Ok(Some((dto, cache_source, owner_id, generation))) => {
                    let metadata = crate::client::cached_read_metadata(
                        crate::error::Service::Library,
                        &dto.generated_at,
                        &dto.source,
                        &dto.status,
                        dto.error.is_some(),
                        cache_source,
                    )?;
                    if !crate::library_api::validate_areas(&dto.areas) {
                        return Err(crate::error::Error::new(
                            crate::error::Service::Library,
                            crate::error::ErrorCode::InvalidResponse,
                        )
                        .into());
                    }
                    let libraries = dto
                        .areas
                        .into_iter()
                        .map(|area| {
                            crate::library_api::LibraryPlace::new(
                                (area.is_valid != Some(false))
                                    .then(|| LibraryRef::new(owner_id, generation, area.id)),
                                area.name,
                                area.english_name,
                                area.is_valid,
                                area.total_count,
                                area.available_count,
                            )
                        })
                        .collect();
                    let result = ReadResult::new(LibraryDirectory::new(libraries), metadata);
                    let mut refs = self.refs.write().expect("refs");
                    let refs = &mut *refs;
                    refs.library_references.clear();
                    refs.clear_library_descendants();
                    return Ok(library_directory_result(result, &mut refs.library_references));
                }
                Ok(None) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Library,
                        crate::error::ErrorCode::CacheMiss,
                    )
                    .into());
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::Library).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Ok(None) | Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .library()
            .directory_with_policy(policy.into())
            .await?;
        let mut refs = self.refs.write().expect("refs");
        let refs = &mut *refs;
        refs.library_references.clear();
        refs.clear_library_descendants();
        Ok(library_directory_result(result, &mut refs.library_references))
    }

    pub async fn hall_schedule_with_policy_json(
        &self,
        page: u32,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        let result = self
            .hall_lock_free()
            .schedule_with_policy(page, policy.into())
            .await?;
        serialize_read_result_json("hall", result)
    }

    pub async fn career_day_events_with_policy_json(
        &self,
        date: String,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        let result = self
            .career_lock_free()
            .day_events_with_policy(&date, policy.into())
            .await?;
        serialize_read_result_json("career", result)
    }

    pub async fn library_traffic_snapshot_with_policy_json(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        let result = self
            .library_traffic_lock_free()
            .snapshot_with_policy(policy.into())
            .await?;
        serialize_read_result_json("library_traffic", result)
    }

    pub async fn discover_lib_search_with_policy_json(
        &self,
        keyword: String,
        scope: String,
        sort: String,
        q_include: String,
        offset: u32,
        page_size: u32,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        let key = format!(
            "discover_lib:search:q={}:scope={}:sort={}:inc={}:offset={}:size={}",
            crate::client_cached::encode_key_part(&keyword),
            crate::client_cached::encode_key_part(&scope),
            crate::client_cached::encode_key_part(&sort),
            crate::client_cached::encode_key_part(&q_include),
            offset,
            page_size,
        );
        let tier = crate::client_cached::cache_tiers::dynamic_tier(
            crate::client_cached::cache_tiers::DISCOVER_LIB_SEARCH,
            self.service_cache.ttl_config().discover_lib_secs,
        );
        if let Some(hit) = self
            .try_read_service_cache_lock_free::<crate::discover_lib_read::DiscoverSearchPage>(
                &crate::service_cache::CacheScope::Public,
                &key,
                tier,
                crate::error::Service::Library,
                policy,
            )?
        {
            return serialize_read_result_json("discover_lib", hit);
        }
        let mut inner = self.inner.lock().await;
        let options = crate::sdk::discover_lib::DiscoverSearchOptions {
            scope,
            sort,
            q_include,
            offset,
            page_size,
        };
        let result = inner
            .discover_lib()
            .search_with_policy(&keyword, &options, policy.into())
            .await?;
        serialize_read_result_json("discover_lib", result)
    }

    pub async fn discover_lib_alma_holdings_with_policy_json(
        &self,
        mms_id_or_url: String,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        let key = format!("discover_lib:alma_holdings:{}", mms_id_or_url.trim());
        let tier = crate::client_cached::cache_tiers::dynamic_tier(
            crate::client_cached::cache_tiers::DISCOVER_LIB_SEARCH,
            self.service_cache.ttl_config().discover_lib_secs,
        );
        if let Some(hit) = self.try_read_service_cache_lock_free::<crate::services::library::discover_lib_read::AlmaHoldingsReport>(
            &crate::service_cache::CacheScope::Public,
            &key,
            tier,
            crate::error::Service::Library,
            policy,
        )? {
            return serialize_read_result_json("discover_lib", hit);
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .discover_lib()
            .alma_holdings_with_policy(&mms_id_or_url, policy.into())
            .await?;
        serialize_read_result_json("discover_lib", result)
    }

    pub async fn discover_lib_loans_with_policy_json(
        &self,
        offset: u32,
        bulk: u32,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        if matches!(policy, ReadPolicyDto::CacheOnly | ReadPolicyDto::PreferFreshCache) {
            match self.local_read_hub.validated_context() {
                Ok(ctx) => {
                    let scope = crate::service_cache::CacheScope::Account(ctx.username);
                    let key = format!("discover_lib:loans:offset={offset}:bulk={bulk}");
                    if let Some(hit) = self
                        .try_read_service_cache_lock_free::<crate::discover_lib_read::LibraryLoanPage>(
                            &scope,
                            &key,
                            crate::client_cached::cache_tiers::RESERVATIONS,
                            crate::error::Service::Library,
                            policy,
                        )?
                    {
                        return serialize_read_result_json("discover_lib", hit);
                    }
                }
                Err(failure) if matches!(policy, ReadPolicyDto::CacheOnly) => {
                    return Err(failure.into_sdk_error(crate::error::Service::Library).into());
                }
                Err(crate::api::runtime::local_read::LocalReadFailure::SessionRevoked) => {
                    return Err(crate::error::Error::new(
                        crate::error::Service::Auth(crate::auth::AuthDomain::Identity),
                        crate::error::ErrorCode::SessionExpired,
                    )
                    .into());
                }
                Err(_) => {}
            }
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .discover_lib()
            .loans_with_policy(offset, bulk, policy.into())
            .await?;
        serialize_read_result_json("discover_lib", result)
    }

    pub async fn cloud_server_info_with_policy_json(
        &self,
        auth_mode: Option<String>,
        auth_token: Option<String>,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        let auth = parse_cloud_auth(auth_mode.as_deref(), auth_token.as_deref())?;
        let tier = crate::client_cached::cache_tiers::dynamic_tier(
            crate::client_cached::cache_tiers::CLOUD,
            self.service_cache.ttl_config().cloud_secs,
        );
        if let Some(hit) = self
            .try_read_service_cache_lock_free::<crate::cloud_read::CloudServerInfo>(
                &crate::service_cache::CacheScope::Public,
                "cloud:server_info",
                tier,
                crate::error::Service::ServiceHall,
                policy,
            )?
        {
            return serialize_read_result_json("cloud", hit);
        }
        let mut inner = self.inner.lock().await;
        let result = inner
            .cloud()
            .with_auth(auth)
            .server_info_with_policy(policy.into())
            .await?;
        serialize_read_result_json("cloud", result)
    }

    pub async fn campus_bus_live_or_fallback_with_policy_json(
        &self,
        policy: ReadPolicyDto,
    ) -> Result<String, SdkErrorDto> {
        let result = self
            .campus_bus_lock_free()
            .live_or_fallback_with_policy(policy.into())
            .await?;
        serialize_read_result_json("campus_bus", result)
    }

    /// Creates or edits a local schedule event from a `ScheduleEditDto` JSON
    /// payload and returns the updated `ScheduleWorkspaceDto` as JSON.
    pub fn schedule_save_event_json(&self, edit_json: String) -> Result<String, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let edit: crate::api::schedule::ScheduleEditDto =
            serde_json::from_str(&edit_json).map_err(|_| SdkErrorDto {
                service: "registrar".to_owned(),
                code: "invalid_input".to_owned(),
                retry_after_ms: None,
                diagnostic_id: uuid::Uuid::new_v4().to_string(),
            })?;
        let workspace = inner
            .runtime_mut()
            .save_schedule_event(edit)
            .map_err(|msg| runtime_string_error("registrar", &msg))?;
        serialize_sdk_json("registrar", &workspace)
    }

    /// Applies a schedule event lifecycle action (`remove` / `restore`) and
    /// returns the updated `ScheduleWorkspaceDto` as JSON.
    pub fn schedule_change_event_json(
        &self,
        event_id: String,
        scope: String,
        action: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let workspace = inner
            .runtime_mut()
            .change_schedule_event(event_id, scope, action)
            .map_err(|msg| runtime_string_error("registrar", &msg))?;
        serialize_sdk_json("registrar", &workspace)
    }

    /// Links or unlinks a schedule event to a verified Learn course and
    /// returns the updated `ScheduleWorkspaceDto` as JSON.
    pub fn schedule_link_course_json(
        &self,
        event_id: String,
        course_id: Option<String>,
        automatic: bool,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let workspace = inner
            .runtime_mut()
            .link_schedule_course(event_id, course_id, automatic)
            .map_err(|msg| runtime_string_error("registrar", &msg))?;
        serialize_sdk_json("registrar", &workspace)
    }

    /// Returns the active cache TTL configuration on the underlying runtime.
    pub fn get_cache_ttl_config(&self) -> CacheTtlConfigDto {
        self.local_read_hub.ttl_config().into()
    }

    /// Updates the cache TTL configuration on the underlying runtime without
    /// recreating the client, clamping configured values to `[60, 365 * 24 * 3600]`
    /// seconds, and returns the normalized configuration.
    pub fn set_cache_ttl_config(&self, config: CacheTtlConfigDto) -> CacheTtlConfigDto {
        let mut inner = self.lock_inner_sync();
        inner.set_cache_ttl_config(config.into()).into()
    }

    /// Returns local cache disk & memory statistics as JSON
    /// (`{"file_count": N, "total_bytes": B, "memory_entries": M}`).
    pub fn cache_stats_json(&self) -> Result<String, SdkErrorDto> {
        let mut inner = self.lock_inner_sync();
        let (file_count, total_bytes, memory_entries) = inner.local_cache_stats();
        let payload = serde_json::json!({
            "file_count": file_count,
            "total_bytes": total_bytes,
            "memory_entries": memory_entries,
        });
        serialize_sdk_json("overview", &payload)
    }

    /// Clears all local data caches while preserving auth/session state and preferences.
    /// Returns the number of removed cache files.
    pub fn clear_local_cache(&self) -> u64 {
        let mut inner = self.lock_inner_sync();
        inner.clear_all_local_caches()
    }

    /// Sets the active academic semester (e.g. `"auto"` or `"2025-2026-2"`)
    /// on the underlying runtime and returns the normalized semester value.
    pub async fn set_semester(&self, semester: String) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let normalized = inner
            .runtime_mut()
            .set_semester(semester)
            .await
            .map_err(|msg| runtime_string_error("registrar", &msg))?;
        self.refs.write().expect("refs").clear_learn_references();
        Ok(normalized)
    }

    /// Explicitly sets the active academic stage (`Undergraduate` or
    /// `Graduate`) on the underlying runtime.
    pub async fn set_academic_stage(
        &self,
        stage: AcademicStageDto,
    ) -> Result<AcademicStageDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let engine_stage = match stage {
            AcademicStageDto::Undergraduate => crate::protocol::AcademicStage::Undergraduate,
            AcademicStageDto::Graduate => crate::protocol::AcademicStage::Graduate,
            AcademicStageDto::Unknown => {
                return Err(SdkErrorDto {
                    service: "registrar".to_owned(),
                    code: "invalid_input".to_owned(),
                    retry_after_ms: None,
                    diagnostic_id: uuid::Uuid::new_v4().to_string(),
                });
            }
        };
        let updated = inner
            .runtime_mut()
            .set_academic_stage(engine_stage)
            .await
            .map_err(|msg| runtime_string_error("registrar", &msg))?;
        self.refs.write().expect("refs").clear_learn_references();
        Ok(match updated {
            crate::protocol::AcademicStage::Undergraduate => {
                AcademicStageDto::Undergraduate
            }
            crate::protocol::AcademicStage::Graduate => AcademicStageDto::Graduate,
        })
    }

    /// Sends a service-level second-factor verification code for the pending
    /// target-service challenge.
    pub async fn send_service_second_factor_code(
        &self,
        method: SecondFactorMethodDto,
    ) -> Result<AuthStatusDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let wire = second_factor_method_wire(method);
        inner
            .runtime_mut()
            .send_service_second_factor_code(wire.to_owned())
            .await
            .map_err(|msg| runtime_string_error("identity", &msg))?;
        Ok(map_auth_status(inner.auth().status(), inner.runtime()))
    }

    /// Completes a pending service-level second-factor challenge with the
    /// user-entered verification code.
    pub async fn complete_service_second_factor(
        &self,
        method: SecondFactorMethodDto,
        verification_code: String,
    ) -> Result<AuthStatusDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let wire = second_factor_method_wire(method);
        let engine_method = crate::identity::SecondAuthMethod::from_wire(wire);
        inner
            .runtime_mut()
            .complete_service_second_factor_with_method(engine_method, verification_code)
            .await
            .map_err(|msg| runtime_string_error("identity", &msg))?;
        Ok(map_auth_status(inner.auth().status(), inner.runtime()))
    }

    /// Explicitly establishes or retries one named service session on this
    /// Client's shared Rust runtime, reopening its bounded retry gate on user
    /// action.
    pub async fn establish_service_session(
        &self,
        service: String,
    ) -> Result<AuthStatusDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let normalized = service.trim();
        match normalized {
            "learn" => {
                self.refs.write().expect("refs").clear_learn_references();
            }
            "library" => {
                let mut refs = self.refs.write().expect("refs");
                refs.library_references.clear();
                refs.clear_library_descendants();
                refs.library_reservation_references.clear();
            }
            "classroom" => {
                self.refs.write().expect("refs").classroom_building_references.clear();
            }
            _ => {}
        }
        let status = inner
            .auth()
            .identity()
            .establish_service_session(normalized)
            .await?;
        Ok(map_auth_status(status, inner.runtime()))
    }

    /// Cancels a pending service-level second-factor challenge without
    /// altering the authenticated primary Identity session.
    pub fn cancel_service_second_factor(&self) -> bool {
        let mut inner = self.lock_inner_sync();
        inner.auth().identity().cancel_service_second_factor()
    }

    /// Renews selected Discover Library (`discover.lib.tsinghua.edu.cn`) loans
    /// and returns `DiscoverLibRenewResultDto` as JSON.
    pub async fn discover_lib_renew_loans_json(
        &self,
        loan_ids: Vec<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner
            .runtime_mut()
            .renew_discover_lib_loans(loan_ids)
            .await
            .map_err(|msg| runtime_string_error("discover_lib", &msg))?;
        serialize_sdk_json("discover_lib", &result)
    }

    /// Cancels an active Discover Library hold / reservation request and
    /// returns `DiscoverCancelHoldResultDto` as JSON.
    pub async fn discover_lib_cancel_hold_json(
        &self,
        request_id: String,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let result = inner
            .runtime_mut()
            .cancel_discover_hold(request_id)
            .await
            .map_err(|msg| runtime_string_error("discover_lib", &msg))?;
        serialize_sdk_json("discover_lib", &result)
    }

    /// Loads structured Learn announcement detail (parsed blocks, inline image
    /// selectors, attachment metadata, read state) as JSON.
    pub async fn learn_announcement_detail_json(
        &self,
        course_id: String,
        announcement_id: String,
        fallback_body_html: Option<String>,
        fallback_attachment_name: Option<String>,
    ) -> Result<String, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let detail = inner
            .runtime_mut()
            .load_learn_announcement_detail(
                course_id,
                announcement_id,
                fallback_body_html,
                fallback_attachment_name,
            )
            .await
            .map_err(|msg| runtime_string_error("learn", &msg))?;
        serialize_sdk_json("learn", &detail)
    }

    /// Resolves and downloads a Learn announcement's attachment by
    /// `(course_id, announcement_id)` to `save_path`.
    pub async fn learn_download_announcement_attachment(
        &self,
        course_id: String,
        announcement_id: String,
        save_path: String,
    ) -> Result<LearnAttachmentDownloadDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let saved = inner
            .runtime_mut()
            .download_learn_announcement_attachment_by_id(course_id, announcement_id, save_path)
            .await
            .map_err(|msg| runtime_string_error("learn", &msg))?;
        Ok(LearnAttachmentDownloadDto {
            course_id: saved.course_id,
            announcement_id: saved.announcement_id,
            file_name: saved.file_name,
            save_path: saved.save_path,
            bytes_written: saved.bytes_written,
            generated_at: saved.generated_at,
            source: saved.source,
            status: saved.status,
        })
    }

    /// Downloads one verified e-invoice PDF document addressed by a
    /// `reference_id` from the latest invoice list call to `save_path`.
    pub async fn invoice_download_document(
        &self,
        reference_id: String,
        save_path: String,
    ) -> Result<InvoiceDocumentDownloadDto, SdkErrorDto> {
        let mut inner = self.inner.lock().await;
        let Some(reference) = self.refs.read().expect("refs").invoice_references.get(&reference_id).cloned() else {
            return Err(context_mismatch("invoice"));
        };
        let saved = inner
            .runtime_mut()
            .download_invoice_document(&reference, save_path)
            .await
            .map_err(|msg| runtime_string_error("invoice", &msg))?;
        Ok(InvoiceDocumentDownloadDto {
            file_name: saved.file_name,
            save_path: saved.save_path,
            bytes_written: saved.bytes_written,
            generated_at: saved.generated_at,
            source: saved.source,
            status: saved.status,
        })
    }
}

/// Result of downloading a verified Learn announcement attachment to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnAttachmentDownloadDto {
    pub course_id: String,
    pub announcement_id: String,
    pub file_name: String,
    pub save_path: String,
    pub bytes_written: u64,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// Result of downloading a verified e-invoice PDF document to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceDocumentDownloadDto {
    pub file_name: String,
    pub save_path: String,
    pub bytes_written: u64,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// Result of downloading a Tsinghua Cloud Drive file directly to local disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudFileDownloadDto {
    pub repo_id: String,
    pub path: String,
    pub file_name: String,
    pub save_path: String,
    pub bytes_written: u64,
    pub generated_at: String,
    pub source: String,
    pub status: String,
}

/// Binary file payload downloaded from INFO portal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoDownloadedFileDto {
    pub filename: Option<String>,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}

/// Confirmed receipt for booking a CAB study room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomBookReceiptDto {
    pub uuid: Option<String>,
    pub resv_id: Option<u64>,
}

/// Confirmed receipt for cancelling a CAB study-room reservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoomCancelReceiptDto {
    pub uuid: String,
}

/// Confirmed receipt for marking a Learn announcement read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnAnnouncementReadReceiptDto {
    pub course_id: String,
    pub announcement_id: String,
}

/// Confirmed receipt for a Learn JSON write operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnWriteReceiptDto {
    pub object_id: Option<String>,
}

/// One start/end time range for a sports venue reservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VenueReserveTimeRangeDto {
    pub start_time: String,
    pub end_time: String,
}

/// Confirmed receipt for adding a sports venue reservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VenueAddReserveReceiptDto {
    pub outcome: String,
    pub resv_ids: Vec<String>,
    pub has_period_conflict: bool,
    pub code: Option<i64>,
}

/// Confirmed receipt for cancelling a sports venue reservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VenueCancelReserveReceiptDto {
    pub outcome: String,
    pub code: Option<i64>,
}

/// Canonical WebView-only entry metadata for a high-risk campus flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampusWebViewEntryDto {
    pub key: String,
    pub display_name: String,
    pub display_name_key: String,
    pub category: String,
    pub url: String,
}

/// Returns all 78 canonical WebView-only entries for high-risk campus flows.
pub fn canonical_webview_entries() -> Vec<CampusWebViewEntryDto> {
    crate::sdk::webview::canonical_webview_entries()
        .iter()
        .map(|entry| CampusWebViewEntryDto {
            key: entry.key.to_owned(),
            display_name: entry.display_name.to_owned(),
            display_name_key: entry.display_name_key.to_owned(),
            category: entry.category.as_str().to_owned(),
            url: entry.url.to_owned(),
        })
        .collect()
}

/// Resolves the canonical WebView-only URL for a high-risk campus flow key.
pub fn canonical_webview_url(flow_key: String) -> Option<String> {
    crate::sdk::webview::canonical_webview_entry_by_key(flow_key.trim())
        .map(|entry| entry.url.to_owned())
}

/// Builds the validated canonical THOS WebView URL for one service ID.
pub fn thos_service_webview_url(service_id: String) -> Result<String, SdkErrorDto> {
    crate::sdk::service_hall::thos_service_webview_url(&service_id)
        .map(|url| url.to_string())
        .map_err(|_| invalid_input("service_hall"))
}

/// Builds the validated canonical detail URL for a 师生综合服务大厅 item (`sxid`).
pub fn info_service_hall_detail_url(sxid: String) -> Result<String, SdkErrorDto> {
    crate::sdk::info_service_hall::info_service_hall_detail_url(&sxid)
        .map_err(|_| invalid_input("info_service_hall"))
}

fn map_sports_write_outcome(
    outcome: crate::sports_write::SportsWriteOutcome,
) -> &'static str {
    match outcome {
        crate::sports_write::SportsWriteOutcome::Accepted => "accepted",
        crate::sports_write::SportsWriteOutcome::Refused => "refused",
        crate::sports_write::SportsWriteOutcome::LoginRequired => "login_required",
        crate::sports_write::SportsWriteOutcome::Unrecognized => "unrecognized",
    }
}

fn parse_course_selection_stage(
    stage: &str,
) -> Result<crate::sdk::course_selection::CourseSelectionStage, SdkErrorDto> {
    match stage.trim().to_ascii_lowercase().as_str() {
        "undergraduate" | "ug" => {
            Ok(crate::sdk::course_selection::CourseSelectionStage::Undergraduate)
        }
        "graduate" | "grad" => Ok(crate::sdk::course_selection::CourseSelectionStage::Graduate),
        _ => Err(invalid_input("course_selection")),
    }
}

fn parse_cloud_auth(
    auth_mode: Option<&str>,
    auth_token: Option<&str>,
) -> Result<crate::sdk::cloud::CloudAuth, SdkErrorDto> {
    let trimmed_token = auth_token.map(str::trim).filter(|token| !token.is_empty());
    match auth_mode.map(|mode| mode.trim().to_ascii_lowercase()) {
        None => Ok(match trimmed_token {
            Some(token) => crate::sdk::cloud::CloudAuth::Token(token.to_owned()),
            None => crate::sdk::cloud::CloudAuth::SessionCookie,
        }),
        Some(mode) if mode.is_empty() || mode == "session_cookie" || mode == "session" => {
            Ok(crate::sdk::cloud::CloudAuth::SessionCookie)
        }
        Some(mode) if mode == "anonymous" || mode == "anon" => {
            Ok(crate::sdk::cloud::CloudAuth::Anonymous)
        }
        Some(mode) if mode == "token" => trimmed_token
            .map(|token| crate::sdk::cloud::CloudAuth::Token(token.to_owned()))
            .ok_or_else(|| invalid_input("cloud")),
        Some(mode) if mode == "bearer" => trimmed_token
            .map(|token| crate::sdk::cloud::CloudAuth::Bearer(token.to_owned()))
            .ok_or_else(|| invalid_input("cloud")),
        Some(_) => Err(invalid_input("cloud")),
    }
}

fn second_factor_method_wire(method: SecondFactorMethodDto) -> &'static str {
    match method {
        SecondFactorMethodDto::Sms => "sms",
        SecondFactorMethodDto::Wechat => "wechat",
        SecondFactorMethodDto::Mobile => "mobile",
        SecondFactorMethodDto::Totp => "totp",
    }
}

fn runtime_string_error(service: &str, message: &str) -> SdkErrorDto {
    let code = if message.starts_with("trusted_device_limit_reached") {
        "trusted_device_limit_reached"
    } else if message.starts_with("trusted_device_registration_failed") {
        "trusted_device_registration_failed"
    } else if message.contains("二次认证") {
        "interaction_required"
    } else if message.contains("未登录")
        || message.contains("请先登录")
        || message.contains("登录已失效")
        || message.contains("会话")
    {
        "session_required"
    } else if message.contains("无效")
        || message.contains("不能为空")
        || message.contains("格式")
        || message.contains("请至少选择")
        || message.contains("请输入")
        || message.contains("已存在")
        || message.contains("无法写入")
        || message.contains("缺少父目录")
        || message.contains("不包含可下载附件")
    {
        "invalid_input"
    } else {
        "service_unavailable"
    };
    let diagnostic_id = uuid::Uuid::new_v4().to_string();
    tracing::warn!(
        target: "thukit::sdk",
        event = "runtime_string_error",
        service,
        code,
        diagnostic_id = %diagnostic_id,
        reason = %crate::telemetry::diagnostic_reason(message),
    );
    SdkErrorDto {
        service: service.to_owned(),
        code: code.to_owned(),
        retry_after_ms: None,
        diagnostic_id,
    }
}

fn serialize_read_result_json<T: serde::Serialize>(
    service: &'static str,
    result: crate::core::read::ReadResult<T>,
) -> Result<String, SdkErrorDto> {
    let (data, meta) = result.into_parts();
    let source = match meta.source() {
        crate::core::read::ReadSource::Live => "live",
        crate::core::read::ReadSource::MemoryCache => "memory_cache",
        crate::core::read::ReadSource::ClientCache => "client_cache",
        crate::core::read::ReadSource::PersistentCache => "persistent_cache",
    };
    let freshness = match meta.freshness() {
        crate::core::read::CacheFreshness::Fresh => "fresh",
        crate::core::read::CacheFreshness::Stale => "stale",
        crate::core::read::CacheFreshness::NotApplicable => "not_applicable",
    };
    let envelope = serde_json::json!({
        "data": data,
        "source": source,
        "freshness": freshness,
        "observed_at": meta.observed_at().to_rfc3339(),
    });
    serialize_sdk_json(service, &envelope)
}

fn serialize_sdk_json<T: serde::Serialize>(
    service: &str,
    value: &T,
) -> Result<String, SdkErrorDto> {
    serde_json::to_string(value).map_err(|_| SdkErrorDto {
        service: service.to_owned(),
        code: "invalid_response".to_owned(),
        retry_after_ms: None,
        diagnostic_id: uuid::Uuid::new_v4().to_string(),
    })
}

fn serialize_portal_json<T: serde::Serialize>(value: &T) -> Result<String, SdkErrorDto> {
    serde_json::to_string(value).map_err(|_| SdkErrorDto {
        service: "info".to_owned(),
        code: "invalid_response".to_owned(),
        retry_after_ms: None,
        diagnostic_id: uuid::Uuid::new_v4().to_string(),
    })
}

fn build_info_search_query(
    keyword: String,
    match_exact: bool,
    search_type: Option<String>,
    sort_by_time: bool,
    department_name: Option<String>,
    department_code: Option<String>,
    current_page: u32,
) -> crate::sdk::info_workbench::InfoSearchQuery {
    let parsed_type = match search_type
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("title") | Some("btsearch") => crate::sdk::info_workbench::InfoSearchType::Title,
        _ => crate::sdk::info_workbench::InfoSearchType::FullText,
    };
    crate::sdk::info_workbench::InfoSearchQuery {
        keyword,
        match_exact,
        search_type: parsed_type,
        sort_by_time,
        department_name,
        department_code,
        current_page: if current_page == 0 { 1 } else { current_page },
    }
}

/// One laundry building as the bridge reports it.
///
/// A building's name and vendor identifier are the vendor's own labels, so the
/// `Debug` form prints only its presence and the vendor key.
#[derive(Clone, PartialEq, Eq)]
pub struct LaundryBuildingDto {
    pub id: String,
    pub name: String,
    /// The vendor's stable machine key.
    pub provider: String,
}

impl fmt::Debug for LaundryBuildingDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LaundryBuildingDto")
            .field("id_present", &!self.id.is_empty())
            .field("name_present", &!self.name.is_empty())
            .field("provider", &self.provider)
            .finish()
    }
}

/// One group of laundry buildings.
#[derive(Clone, PartialEq, Eq)]
pub struct LaundryBuildingGroupDto {
    pub key: String,
    pub label: String,
    pub buildings: Vec<LaundryBuildingDto>,
}

impl fmt::Debug for LaundryBuildingGroupDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LaundryBuildingGroupDto")
            .field("key_present", &!self.key.is_empty())
            .field("label_present", &!self.label.is_empty())
            .field("building_count", &self.buildings.len())
            .finish()
    }
}

/// One washing machine.
///
/// A device's name and room are the vendor's own labels, so the `Debug` form
/// prints only their presence and the machine's state.
#[derive(Clone, PartialEq, Eq)]
pub struct LaundryMachineDto {
    pub name: String,
    pub kind: String,
    pub room: String,
    /// One of `idle` / `working` / `error` / `offline` / `standby` / `unknown`.
    pub status: String,
    pub eta_minutes: Option<u32>,
}

impl fmt::Debug for LaundryMachineDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LaundryMachineDto")
            .field("name_present", &!self.name.is_empty())
            .field("kind_present", &!self.kind.is_empty())
            .field("room_present", &!self.room.is_empty())
            .field("status", &self.status)
            .field("eta_minutes", &self.eta_minutes)
            .finish()
    }
}

/// One laundry room and its machines.
#[derive(Clone, PartialEq, Eq)]
pub struct LaundryRoomDto {
    pub name: String,
    pub machines: Vec<LaundryMachineDto>,
}

impl fmt::Debug for LaundryRoomDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LaundryRoomDto")
            .field("name_present", &!self.name.is_empty())
            .field("machine_count", &self.machines.len())
            .finish()
    }
}

/// One building's rooms, plus what the vendor did not answer for.
///
/// A room is the building's own layout, so the `Debug` form prints the counts
/// and the failure categories rather than the rooms themselves.
#[derive(Clone, PartialEq, Eq)]
pub struct LaundryRoomsDto {
    pub provider: String,
    pub rooms: Vec<LaundryRoomDto>,
    /// Vendor categories that answered with a failure.  A non-empty list means
    /// the read is incomplete in exactly the way it says.
    pub failed_categories: Vec<String>,
    pub fetched_at_unix: Option<i64>,
}

impl fmt::Debug for LaundryRoomsDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LaundryRoomsDto")
            .field("provider", &self.provider)
            .field("room_count", &self.rooms.len())
            .field("failed_categories", &self.failed_categories)
            .field("fetched_at_present", &self.fetched_at_unix.is_some())
            .finish()
    }
}

/// The water vendor's record for one delivery number.
///
/// The name and address are the account holder's own data, so the `Debug` form
/// prints only their presence and length.
#[derive(Clone, PartialEq, Eq)]
pub struct WaterUserDto {
    pub name: String,
    pub address: String,
}

impl fmt::Debug for WaterUserDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WaterUserDto")
            .field("name_present", &!self.name.is_empty())
            .field("address_len", &self.address.chars().count())
            .finish()
    }
}

/// The laundry vendors and their display labels.
pub fn laundry_providers() -> Vec<LaundryOptionDto> {
    LAUNDRY_PROVIDERS
        .iter()
        .map(|(key, label)| LaundryOptionDto {
            key: (*key).to_owned(),
            label: (*label).to_owned(),
        })
        .collect()
}

/// The laundry machine states and their display labels.
pub fn laundry_statuses() -> Vec<LaundryOptionDto> {
    crate::laundry_api::LAUNDRY_STATUSES
        .iter()
        .map(|(key, label)| LaundryOptionDto {
            key: (*key).to_owned(),
            label: (*label).to_owned(),
        })
        .collect()
}

/// The water vendor's brands and their display labels.
pub fn water_brands() -> Vec<LaundryOptionDto> {
    WATER_BRANDS
        .iter()
        .map(|(key, label)| LaundryOptionDto {
            key: (*key).to_owned(),
            label: (*label).to_owned(),
        })
        .collect()
}

/// One stable key with its display label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaundryOptionDto {
    pub key: String,
    pub label: String,
}

fn laundry_group_dto(group: LaundryBuildingGroup) -> LaundryBuildingGroupDto {
    LaundryBuildingGroupDto {
        key: group.key,
        label: group.label,
        buildings: group
            .buildings
            .into_iter()
            .map(|building: LaundryBuilding| LaundryBuildingDto {
                id: building.id,
                name: building.name,
                provider: building.provider,
            })
            .collect(),
    }
}

fn laundry_rooms_dto(report: LaundryRoomsReport) -> LaundryRoomsDto {
    LaundryRoomsDto {
        provider: report.provider,
        rooms: report
            .rooms
            .into_iter()
            .map(|room: LaundryRoom| LaundryRoomDto {
                name: room.name,
                machines: room
                    .machines
                    .into_iter()
                    .map(|machine: LaundryMachine| LaundryMachineDto {
                        name: machine.name,
                        kind: machine.kind,
                        room: machine.room,
                        status: machine.status,
                        eta_minutes: machine.eta_minutes,
                    })
                    .collect(),
            })
            .collect(),
        failed_categories: report.failed_categories,
        fetched_at_unix: report.fetched_at_unix,
    }
}

fn laundry_error(error: &LaundryError) -> SdkErrorDto {
    SdkErrorDto {
        service: "laundry".to_owned(),
        code: laundry_vendor_code(error).to_owned(),
        retry_after_ms: None,
        diagnostic_id: error.diagnostic_code().to_owned(),
    }
}

fn laundry_vendor_code(error: &LaundryError) -> &'static str {
    match error {
        LaundryError::UnknownProvider => "invalid_input",
        LaundryError::CacheMiss => "cache_miss",
        LaundryError::Vendor(vendor) => match vendor {
            crate::washer_read::WasherError::InvalidBaseUrl
            | crate::washer_read::WasherError::InvalidBuildingId => "invalid_input",
            crate::washer_read::WasherError::Transport(_) => "network_unavailable",
            crate::washer_read::WasherError::HttpStatus { .. } => {
                "service_unavailable"
            }
            crate::washer_read::WasherError::UnexpectedOrigin => "redirect_refused",
            crate::washer_read::WasherError::UnexpectedDeployment
            | crate::washer_read::WasherError::NotJson
            | crate::washer_read::WasherError::BusinessFailure => "invalid_response",
        },
    }
}

fn water_error(error: &WaterLookupError) -> SdkErrorDto {
    SdkErrorDto {
        service: "water".to_owned(),
        code: match error {
            WaterLookupError::Vendor(vendor) => match vendor {
                crate::water_read::WaterError::InvalidBaseUrl
                | crate::water_read::WaterError::InvalidDeliveryId => "invalid_input",
                crate::water_read::WaterError::Transport(_) => "network_unavailable",
                crate::water_read::WaterError::HttpStatus { .. } => {
                    "service_unavailable"
                }
                crate::water_read::WaterError::UnexpectedOrigin => "redirect_refused",
                crate::water_read::WaterError::UnexpectedDeployment
                | crate::water_read::WaterError::NotJson => "invalid_response",
            },
        }
        .to_owned(),
        retry_after_ms: None,
        diagnostic_id: error.diagnostic_code().to_owned(),
    }
}

fn map_account_status(value: &AccountAuthStatus) -> AccountStatusDto {
    let state = match value.state() {
        AccountAuthState::SignedOut => AccountStateDto::SignedOut,
        AccountAuthState::RestoredUnverified => AccountStateDto::RestoredUnverified,
        AccountAuthState::Authenticated => AccountStateDto::Authenticated,
        AccountAuthState::NeedsInteraction => AccountStateDto::NeedsInteraction,
        AccountAuthState::Authenticating => AccountStateDto::Authenticating,
        AccountAuthState::Expired => AccountStateDto::Expired,
        _ => AccountStateDto::Unknown,
    };
    AccountStatusDto {
        state,
        username: value.username().map(str::to_owned),
    }
}

fn map_auth_status(
    value: AuthStatus,
    runtime: &crate::api::runtime::CampusRuntime,
) -> AuthStatusDto {
    let runtime_status = runtime.status();
    AuthStatusDto {
        identity: map_account_status(value.identity()),
        self_service: map_account_status(value.self_service()),
        trusted_device_status: runtime_status.trusted_device_status,
        automatic_recovery_enabled: runtime_status.automatic_recovery_enabled,
        login_required: runtime.session_recovery_requires_login(),
        recovery_retry_after_seconds: runtime.session_recovery_retry_seconds(),
    }
}

fn map_identity_outcome(
    client: &mut SdkClient,
    value: IdentityLoginOutcome,
) -> IdentityLoginResultDto {
    let (requires_interaction, methods, masked_phone) = match value {
        IdentityLoginOutcome::Authenticated(_) => (false, Vec::new(), None),
        IdentityLoginOutcome::NeedsInteraction {
            methods,
            masked_phone,
        } => (
            true,
            methods
                .into_iter()
                .map(|method| method.as_str().to_owned())
                .collect(),
            masked_phone,
        ),
        _ => (true, vec!["unknown".to_owned()], None),
    };
    let status = client.auth().status();
    IdentityLoginResultDto {
        status: map_auth_status(status, client.runtime()),
        requires_interaction,
        methods,
        masked_phone,
    }
}

fn invalid_input(service: &str) -> SdkErrorDto {
    SdkErrorDto {
        service: service.to_owned(),
        code: "invalid_input".to_owned(),
        retry_after_ms: None,
        diagnostic_id: uuid::Uuid::new_v4().to_string(),
    }
}

fn resolve_learn_webview_handles_with_maps(
    target_url: &str,
    course_references: &HashMap<String, CourseRef>,
    homework_references: &HashMap<String, HomeworkRef>,
) -> String {
    let Ok(mut parsed) = reqwest::Url::parse(target_url.trim()) else {
        return target_url.to_owned();
    };
    if !crate::webview_session::is_learn_webview_target(&parsed) {
        return target_url.to_owned();
    }
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if pairs.is_empty() {
        return target_url.to_owned();
    }
    let mut resolved_course_id: Option<String> = None;
    let mut resolved_hw_selector: Option<String> = None;
    for (k, v) in &pairs {
        let trimmed = v.trim();
        if k == "wlkcid" {
            if let Some(course_ref) = course_references.get(trimmed) {
                resolved_course_id = Some(course_ref.course_id().to_owned());
            }
        } else if k == "xszyid" || k == "zyid" {
            if let Some(hw_ref) = homework_references.get(trimmed) {
                resolved_hw_selector = Some(hw_ref.selector().to_owned());
                resolved_course_id = Some(hw_ref.course_id().to_owned());
            }
        }
    }
    if resolved_course_id.is_none() && resolved_hw_selector.is_none() {
        return target_url.to_owned();
    }
    {
        let mut qp = parsed.query_pairs_mut();
        qp.clear();
        let mut saw_wlkcid = false;
        for (k, v) in &pairs {
            if k == "wlkcid" {
                saw_wlkcid = true;
                if let Some(ref cid) = resolved_course_id {
                    qp.append_pair(k, cid);
                } else {
                    qp.append_pair(k, v);
                }
            } else if (k == "xszyid" || k == "zyid") && resolved_hw_selector.is_some() {
                qp.append_pair(k, resolved_hw_selector.as_deref().unwrap_or(v));
            } else {
                qp.append_pair(k, v);
            }
        }
        if !saw_wlkcid {
            if let Some(ref cid) = resolved_course_id {
                qp.append_pair("wlkcid", cid);
            }
        }
    }
    parsed.to_string()
}

fn context_mismatch(service: &str) -> SdkErrorDto {
    SdkErrorDto {
        service: service.to_owned(),
        code: "context_mismatch".to_owned(),
        retry_after_ms: None,
        diagnostic_id: uuid::Uuid::new_v4().to_string(),
    }
}

/// Structured log severity level for the unified Rust-to-Dart logging bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevelDto {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl From<LogLevelDto> for crate::telemetry::EngineLogLevel {
    fn from(value: LogLevelDto) -> Self {
        match value {
            LogLevelDto::Trace => Self::Trace,
            LogLevelDto::Debug => Self::Debug,
            LogLevelDto::Info => Self::Info,
            LogLevelDto::Warn => Self::Warn,
            LogLevelDto::Error => Self::Error,
        }
    }
}

impl From<crate::telemetry::EngineLogLevel> for LogLevelDto {
    fn from(value: crate::telemetry::EngineLogLevel) -> Self {
        match value {
            crate::telemetry::EngineLogLevel::Trace => Self::Trace,
            crate::telemetry::EngineLogLevel::Debug => Self::Debug,
            crate::telemetry::EngineLogLevel::Info => Self::Info,
            crate::telemetry::EngineLogLevel::Warn => Self::Warn,
            crate::telemetry::EngineLogLevel::Error => Self::Error,
        }
    }
}

/// One structured, redacted log record emitted by the Rust engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRecordDto {
    pub seq: u64,
    pub timestamp_ms: i64,
    pub level: LogLevelDto,
    pub source: String,
    pub target: String,
    pub message: String,
    pub fields_json: Option<String>,
}

impl From<crate::telemetry::EngineLogRecord> for LogRecordDto {
    fn from(value: crate::telemetry::EngineLogRecord) -> Self {
        Self {
            seq: value.seq,
            timestamp_ms: value.timestamp_ms,
            level: value.level.into(),
            source: value.source,
            target: value.target,
            message: value.message,
            fields_json: value.fields_json,
        }
    }
}

/// Attaches (or hot-swaps) the Flutter/Dart stream sink for Rust structured logs.
#[cfg(feature = "ffi-bridge")]
pub fn init_rust_logging(
    level: LogLevelDto,
    sink: crate::frb_generated::StreamSink<LogRecordDto>,
) -> Result<(), SdkErrorDto> {
    crate::telemetry::attach_app_log_sink(
        level.into(),
        Box::new(move |record| {
            let _ = sink.add(LogRecordDto::from(record));
        }),
    );
    Ok(())
}

/// Dynamically updates the Rust log level and optional per-module overrides.
pub fn set_rust_log_level(
    level: LogLevelDto,
    module_overrides: Option<HashMap<String, LogLevelDto>>,
) -> Result<(), SdkErrorDto> {
    let overrides = module_overrides.map(|map| {
        map.into_iter()
            .map(|(k, v)| (k, crate::telemetry::EngineLogLevel::from(v)))
            .collect()
    });
    crate::telemetry::set_app_log_level(level.into(), overrides);
    Ok(())
}

#[cfg(test)]
mod runtime_string_error_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tracing::field::{Field, Visit};
    use tracing_subscriber::layer::SubscriberExt;

    #[derive(Default)]
    struct FieldCollector {
        fields: Vec<(String, String)>,
    }

    impl Visit for FieldCollector {
        fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
            self.fields
                .push((field.name().to_owned(), format!("{value:?}")));
        }

        fn record_str(&mut self, field: &Field, value: &str) {
            self.fields.push((field.name().to_owned(), value.to_owned()));
        }
    }

    struct CaptureLayer {
        events: Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>,
    }

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for CaptureLayer {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut collector = FieldCollector::default();
            event.record(&mut collector);
            self.events
                .lock()
                .unwrap()
                .push((event.metadata().target().to_owned(), collector.fields));
        }
    }

    #[test]
    fn runtime_string_error_emits_redacted_warn_with_matching_diagnostic_id() {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(CaptureLayer {
            events: Arc::clone(&captured),
        });
        let raw_message = "请求失败 https://id.tsinghua.edu.cn/auth?ticket=ST-SECRET-999 Cookie: JSESSIONID=TOPSECRET user=alice_secret";
        let dto = tracing::subscriber::with_default(subscriber, || {
            runtime_string_error("registrar", raw_message)
        });

        assert_eq!(dto.service, "registrar");
        assert_eq!(dto.code, "service_unavailable");
        assert!(!dto.diagnostic_id.is_empty());

        let events = captured.lock().unwrap();
        let (target, fields) = events
            .iter()
            .find(|(target, fields)| {
                target == "thukit::sdk"
                    && fields
                        .iter()
                        .any(|(k, v)| k == "event" && v == "runtime_string_error")
            })
            .expect("expected thukit::sdk runtime_string_error warn event");
        assert_eq!(target, "thukit::sdk");

        let field_map: HashMap<&str, &str> = fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(field_map.get("service").copied(), Some("registrar"));
        assert_eq!(field_map.get("code").copied(), Some("service_unavailable"));
        assert_eq!(
            field_map.get("diagnostic_id").copied(),
            Some(dto.diagnostic_id.as_str())
        );
        let reason = field_map
            .get("reason")
            .copied()
            .expect("reason field must be present");
        assert!(!reason.is_empty());
        let joined = fields
            .iter()
            .map(|(_, v)| v.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!joined.contains("ST-SECRET-999"));
        assert!(!joined.contains("TOPSECRET"));
        assert!(!joined.contains("alice_secret"));
        assert!(!joined.contains("https://id.tsinghua.edu.cn"));
    }

    #[test]
    fn learn_course_catalog_result_reuses_reference_ids_for_unchanged_courses() {
        let client_id = uuid::Uuid::new_v4();
        let make_catalog = |generation: u64| {
            let course = crate::learn_api::Course::new(
                CourseRef::new(client_id, generation, "2026-2027-1142006068005190".to_owned()),
                Some("60680051".to_owned()),
                "马克思主义与当代科技".to_owned(),
                Some("陈艺文".to_owned()),
                Some("2026-2027-1".to_owned()),
            );
            let catalog = crate::learn_api::CourseCatalog::new(
                "2026-2027-1".to_owned(),
                vec![course],
            );
            let meta = crate::read::ReadMetadata::new(
                crate::read::ReadSource::ClientCache,
                crate::read::CacheFreshness::Fresh,
                chrono::Utc::now(),
                crate::read::ReadCoverage::Complete,
                None,
            );
            crate::read::ReadResult::new(catalog, meta)
        };

        let mut refs = HashMap::new();
        let first = learn_course_catalog_result(make_catalog(1), &mut refs);
        let second = learn_course_catalog_result(make_catalog(1), &mut refs);
        assert_eq!(first.data.courses[0].reference_id, second.data.courses[0].reference_id);

        // Generation change (e.g. after logout or catalog change) mints a new handle.
        let third = learn_course_catalog_result(make_catalog(2), &mut refs);
        assert_ne!(first.data.courses[0].reference_id, third.data.courses[0].reference_id);
        assert!(!refs.contains_key(&first.data.courses[0].reference_id));
    }

    #[test]
    fn resolve_learn_webview_handles_rewrites_opaque_course_and_homework_tokens() {
        let client_id = uuid::Uuid::new_v4();
        let course_token = uuid::Uuid::new_v4().to_string();
        let hw_token = uuid::Uuid::new_v4().to_string();
        let runtime_selector = uuid::Uuid::new_v4().to_string();

        let mut course_refs = HashMap::new();
        course_refs.insert(
            course_token.clone(),
            CourseRef::new(client_id, 1, "2026-2027-1142006068005190".to_owned()),
        );
        let mut hw_refs = HashMap::new();
        hw_refs.insert(
            hw_token.clone(),
            HomeworkRef::new(
                client_id,
                1,
                1,
                "2026-2027-1142006068005190".to_owned(),
                runtime_selector.clone(),
                true,
            ),
        );

        let list_url = format!(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/beforePageList?wlkcid={course_token}"
        );
        assert_eq!(
            resolve_learn_webview_handles_with_maps(&list_url, &course_refs, &hw_refs),
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/beforePageList?wlkcid=2026-2027-1142006068005190"
        );

        let files_url = format!(
            "https://learn.tsinghua.edu.cn/f/wlxt/kj/wlkc_kjxxb/student/beforePageList?wlkcid={course_token}&sfgk=0"
        );
        assert_eq!(
            resolve_learn_webview_handles_with_maps(&files_url, &course_refs, &hw_refs),
            "https://learn.tsinghua.edu.cn/f/wlxt/kj/wlkc_kjxxb/student/beforePageList?wlkcid=2026-2027-1142006068005190&sfgk=0"
        );

        let hw_url = format!(
            "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/tijiao?wlkcid=60680051&xszyid={hw_token}"
        );
        assert_eq!(
            resolve_learn_webview_handles_with_maps(&hw_url, &course_refs, &hw_refs),
            format!(
                "https://learn.tsinghua.edu.cn/f/wlxt/kczy/zy/student/tijiao?wlkcid=2026-2027-1142006068005190&xszyid={runtime_selector}"
            )
        );
    }

    #[tokio::test]
    async fn client_handle_auth_invalidation_and_library_clear_never_deadlock() {
        let base = std::env::temp_dir()
            .join(format!("thukit-client-handle-deadlock-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let cache_dir = base.join("cache");
        let handle = ClientHandle::new(
            Some(cache_dir.to_string_lossy().into_owned()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("offline ClientHandle::new");

        // Exercise every previously re-entrant lock path under a strict timeout.
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            handle.invalidate_auth_bound_references();
            handle.clear_library_descendants();

            let status = handle.auth_status();
            assert_eq!(status.identity.state, AccountStateDto::SignedOut);

            let _ = handle.logout_identity().expect("logout_identity");
            let _ = handle.logout_all().expect("logout_all");
            let _ = handle
                .identity_revalidate_restored_session()
                .await
                .expect("revalidate signed-out session");

            // Empty username hits invalidate_auth_bound_references() then fails input validation offline.
            let login_err = handle
                .login_identity(
                    String::new(),
                    String::new(),
                    LoginStageDto::Auto,
                    true,
                    false,
                )
                .await
                .expect_err("empty username must fail validation without hanging");
            assert_eq!(login_err.service, "identity");

            // Service 2FA helpers must never re-lock inner via self.auth_status().
            let _ = handle
                .send_service_second_factor_code(SecondFactorMethodDto::Wechat)
                .await;
            let _ = handle
                .complete_service_second_factor(
                    SecondFactorMethodDto::Wechat,
                    "123456".to_owned(),
                )
                .await;
        })
        .await
        .expect("ClientHandle auth/refs operations must complete without deadlocking");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn client_handle_cache_only_and_local_reads_never_block_on_in_flight_inner_lock() {
        let base = std::env::temp_dir().join(format!(
            "thukit-lock-free-cache-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let cache_dir = base.join("cache");
        let handle = ClientHandle::new(
            Some(cache_dir.to_string_lossy().into_owned()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("offline ClientHandle::new");

        // Bind a verified account context & seed fresh L1/L2 caches in ServiceCache + LocalReadHub.
        let test_user = "2026010001".to_owned();
        handle.local_read_hub.sync_context(|ctx| {
            ctx.username = Some(test_user.clone());
            ctx.stage = crate::protocol::AcademicStage::Graduate;
            ctx.stage_context_available = true;
            ctx.semester = "2026-2027-1".to_owned();
            ctx.semester_config = "2026-2027-1".to_owned();
        });

        // Seed fresh public ServiceCache entries so PreferFreshCache MUST also bypass self.inner.
        handle.service_cache.write_cached(
            &crate::service_cache::CacheScope::Public,
            "hall:schedule:page=1",
            crate::client_cached::cache_tiers::HALL,
            &crate::hall_read::HallEventPage {
                page: 1,
                total_pages: Some(1),
                events: Vec::new(),
            },
        );
        handle.service_cache.write_cached(
            &crate::service_cache::CacheScope::Public,
            "career:day_events:date=20261229",
            crate::client_cached::cache_tiers::CAREER,
            &Vec::<crate::career_read::CareerTalk>::new(),
        );
        handle.service_cache.write_cached(
            &crate::service_cache::CacheScope::Public,
            "library_traffic:snapshot",
            crate::client_cached::cache_tiers::LIBRARY_TRAFFIC,
            &crate::library_traffic_read::LibraryOccupancySnapshot {
                in_library_count: 100,
                used_seats: 100,
                total_seats: 300,
                available_seats: 200,
                today_entry_count: Some(500),
                buildings: Vec::new(),
                fetched_at: chrono::Utc::now(),
            },
        );
        handle.service_cache.write_cached(
            &crate::service_cache::CacheScope::Public,
            "cloud:server_info",
            crate::client_cached::cache_tiers::CLOUD,
            &crate::cloud_read::CloudServerInfo {
                version: "11.0".to_owned(),
                encrypted_library_version: Some(4),
                features: Vec::new(),
            },
        );
        handle.service_cache.write_cached(
            &crate::service_cache::CacheScope::Public,
            "campus_bus:live_or_fallback",
            crate::client_cached::cache_tiers::CAMPUS_BUS,
            &crate::services::campus::campus_bus_read::CampusBusSnapshot {
                source_url: "https://www.tsinghua.edu.cn/".to_owned(),
                operating_hours: None,
                routes: Vec::new(),
                notices: Vec::new(),
                surrounding_transit: Vec::new(),
                is_fallback: true,
            },
        );

        // Hold ClientHandle.inner lock exclusively to simulate a long-running
        // resume_restored_session / load_overview / network operation.
        let in_flight_network = handle.inner.lock().await;

        tokio::time::timeout(std::time::Duration::from_millis(500), async {
            // Pure local reads must return immediately without touching inner.
            let prefs = handle
                .load_experience_preferences()
                .expect("load_experience_preferences must succeed lock-free");
            assert!(prefs.preload);
            let _ttl = handle.get_cache_ttl_config();

            // Runtime disk-cached services: CacheOnly returns CacheMiss immediately (never blocks).
            let err = handle
                .overview_day("2026-12-29".to_owned(), ReadPolicyDto::CacheOnly)
                .await
                .expect_err("overview_day CacheOnly miss");
            assert_eq!(err.code, "cache_miss");

            assert_eq!(
                handle
                    .schedule_workspace_with_policy_json(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .registrar_semester_schedule_with_policy(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .registrar_grades_with_policy(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .registrar_exams_with_policy(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .learn_courses_with_policy(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .campus_card_account_with_policy(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .electricity_remainder_with_policy(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .classroom_buildings_with_policy(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .library_directory_with_policy(ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .news_articles(1, 20, None, None, ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .service_hall_pending(ServiceHallReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .service_hall_services(ServiceHallReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .discover_lib_loans_with_policy_json(0, 10, ReadPolicyDto::CacheOnly)
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .discover_lib_search_with_policy_json(
                        "rust".to_owned(),
                        "all".to_owned(),
                        "rank".to_owned(),
                        String::new(),
                        0,
                        10,
                        ReadPolicyDto::CacheOnly,
                    )
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );
            assert_eq!(
                handle
                    .discover_lib_alma_holdings_with_policy_json(
                        "991000".to_owned(),
                        ReadPolicyDto::CacheOnly,
                    )
                    .await
                    .unwrap_err()
                    .code,
                "cache_miss"
            );

            // Seeded ServiceCache services: BOTH CacheOnly AND PreferFreshCache return Ok
            // immediately while inner lock is held!
            for policy in [ReadPolicyDto::CacheOnly, ReadPolicyDto::PreferFreshCache] {
                assert!(handle.hall_schedule_with_policy_json(1, policy).await.is_ok());
                assert!(
                    handle
                        .career_day_events_with_policy_json("20261229".to_owned(), policy)
                        .await
                        .is_ok()
                );
                assert!(handle.library_traffic_snapshot_with_policy_json(policy).await.is_ok());
                assert!(
                    handle
                        .cloud_server_info_with_policy_json(None, None, policy)
                        .await
                        .is_ok()
                );
                assert!(
                    handle
                        .campus_bus_live_or_fallback_with_policy_json(policy)
                        .await
                        .is_ok()
                );
            }
        })
        .await
        .expect("all CacheOnly, fresh PreferFreshCache, and local reads must bypass inner lock");

        // Release inner, log out, re-acquire inner, and verify strict account isolation!
        drop(in_flight_network);
        let _ = handle.logout_identity().expect("logout_identity");
        let _in_flight_after_logout = handle.inner.lock().await;

        let prefs_err = handle
            .load_experience_preferences()
            .expect_err("logged-out handle must reject load_experience_preferences");
        assert_eq!(prefs_err.code, "session_required");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn client_handle_refresh_policy_bypasses_local_read_hub() {
        let base = std::env::temp_dir().join(format!(
            "thukit-refresh-policy-bypass-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let cache_dir = base.join("cache");
        let handle = ClientHandle::new(
            Some(cache_dir.to_string_lossy().into_owned()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("offline ClientHandle::new");

        let test_user = "2026010099".to_owned();
        let now = chrono::Utc::now();
        handle.local_read_hub.sync_context(|ctx| {
            ctx.username = Some(test_user.clone());
            ctx.stage = crate::protocol::AcademicStage::Graduate;
            ctx.stage_context_available = true;
            ctx.semester = "2026-2027-1".to_owned();
            ctx.semester_config = "2026-2027-1".to_owned();
        });
        handle.local_read_hub.record_thos_services(
            &test_user,
            crate::api::thos::ThosServicesDto {
                items: Vec::new(),
                reported_total: 0,
                complete: true,
                generated_at: now.to_rfc3339(),
                source: "live".to_owned(),
                status: "ready".to_owned(),
                error: None,
            },
        );

        // Hold ClientHandle.inner exclusively: Refresh MUST block waiting for the live
        // runtime lock rather than returning a 0ms cache hit from LocalReadHub.
        let _in_flight = handle.inner.lock().await;
        let wait = std::time::Duration::from_millis(40);
        assert!(
            tokio::time::timeout(wait, handle.service_hall_services(ServiceHallReadPolicyDto::Refresh))
                .await
                .is_err(),
            "THOS Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.electricity_remainder_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Electricity remainder Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.electricity_payment_history_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Electricity history Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.campus_card_account_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Campus card account Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(
                wait,
                handle.campus_card_transactions_with_policy(
                    "2026-12-01".to_owned(),
                    "2026-12-29".to_owned(),
                    CampusCardTransactionTypeDto::Any,
                    ReadPolicyDto::Refresh,
                ),
            )
            .await
            .is_err(),
            "Campus card transactions Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.learn_courses_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Learn courses Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.classroom_buildings_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Classroom buildings Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.library_directory_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Library directory Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.registrar_grades_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Registrar grades Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.registrar_exams_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Registrar exams Refresh must bypass LocalReadHub"
        );
        assert!(
            tokio::time::timeout(wait, handle.registrar_semester_schedule_with_policy(ReadPolicyDto::Refresh))
                .await
                .is_err(),
            "Registrar schedule Refresh must bypass LocalReadHub"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn client_handle_source_guardrail_policy_methods_bypass_inner_lock_first() {
        let source = include_str!("sdk_api.rs");
        let impl_start = source
            .find("impl ClientHandle {")
            .expect("impl ClientHandle must exist");
        let impl_end = source[impl_start..]
            .find("\n#[cfg(test)]")
            .map(|o| impl_start + o)
            .unwrap_or(source.len());
        let impl_body = &source[impl_start..impl_end];
        let required_lock_free = [
            "pub async fn overview_day(",
            "pub fn load_experience_preferences(",
            "pub fn get_cache_ttl_config(",
            "pub async fn service_hall_pending(",
            "pub async fn service_hall_services(",
            "pub async fn news_articles(",
            "pub async fn schedule_workspace_with_policy_json(",
            "pub async fn registrar_semester_schedule_with_policy(",
            "pub async fn registrar_grades_with_policy(",
            "pub async fn registrar_grades_by_source_with_policy(",
            "pub async fn registrar_exams_with_policy(",
            "pub async fn learn_courses_with_policy(",
            "pub async fn campus_card_account_with_policy(",
            "pub async fn electricity_remainder_with_policy(",
            "pub async fn electricity_payment_history_with_policy(",
            "pub async fn campus_card_transactions_with_policy(",
            "pub async fn classroom_buildings_with_policy(",
            "pub async fn library_directory_with_policy(",
            "pub async fn hall_schedule_with_policy_json(",
            "pub async fn career_day_events_with_policy_json(",
            "pub async fn library_traffic_snapshot_with_policy_json(",
            "pub async fn discover_lib_search_with_policy_json(",
            "pub async fn discover_lib_alma_holdings_with_policy_json(",
            "pub async fn discover_lib_loans_with_policy_json(",
            "pub async fn cloud_server_info_with_policy_json(",
            "pub async fn campus_bus_live_or_fallback_with_policy_json(",
        ];

        for sig in required_lock_free {
            let start = impl_body
                .find(sig)
                .unwrap_or_else(|| panic!("missing method {sig}"));
            let slice = &impl_body[start..];
            // Inspect up to the next method definition in impl ClientHandle
            let next_fn = slice[sig.len()..]
                .find("\n    pub ")
                .map(|off| sig.len() + off)
                .unwrap_or(slice.len());
            let body = &slice[..next_fn];
            if let Some(lock_pos) = body.find("self.inner.lock()") {
                let before_lock = &body[..lock_pos];
                let has_fast_path = before_lock.contains("local_read_hub")
                    || before_lock.contains("try_read_service_cache_lock_free")
                    || before_lock.contains("self.service_cache");
                assert!(
                    has_fast_path,
                    "REGRESSION: {sig} acquires self.inner.lock() BEFORE checking lock-free local/service cache!"
                );
            }
            assert!(
                !body.contains("self.lock_inner_sync()"),
                "REGRESSION: {sig} must not call blocking self.lock_inner_sync()!"
            );
        }

        // Public campus services (zero auth) and non-policy delegated reads must NEVER acquire self.inner.lock().
        let strictly_no_inner_lock = [
            "pub async fn registrar_semester_schedule(",
            "pub async fn registrar_grades(",
            "pub async fn registrar_grades_by_source(",
            "pub async fn registrar_exams(",
            "pub async fn learn_courses(",
            "pub async fn library_directory(",
            "pub async fn classroom_buildings(",
            "pub async fn campus_card_account(",
            "pub async fn electricity_remainder(",
            "pub async fn electricity_payment_history(",
            "pub async fn campus_card_transactions(",
            "pub async fn campus_bus_live_info_json(",
            "pub async fn campus_bus_live_or_fallback_json(",
            "pub async fn campus_bus_live_or_fallback_with_policy_json(",
            "pub async fn hall_recent_events_json(",
            "pub async fn hall_calendar_json(",
            "pub async fn hall_schedule_json(",
            "pub async fn hall_event_detail_json(",
            "pub async fn hall_schedule_with_policy_json(",
            "pub async fn career_today_fairs_json(",
            "pub async fn career_day_events_json(",
            "pub async fn career_job_posts_json(",
            "pub async fn career_job_post_tabs_json(",
            "pub async fn career_job_post_detail_json(",
            "pub async fn career_day_events_with_policy_json(",
            "pub async fn library_traffic_snapshot_json(",
            "pub async fn library_traffic_seat_overview_json(",
            "pub async fn library_traffic_inside_count(",
            "pub async fn library_traffic_snapshot_with_policy_json(",
        ];
        for sig in strictly_no_inner_lock {
            let start = impl_body
                .find(sig)
                .unwrap_or_else(|| panic!("missing method {sig}"));
            let slice = &impl_body[start..];
            let next_fn = slice[sig.len()..]
                .find("\n    pub ")
                .map(|off| sig.len() + off)
                .unwrap_or(slice.len());
            let body = &slice[..next_fn];
            assert!(
                !body.contains("self.inner.lock()") && !body.contains("self.lock_inner_sync()"),
                "REGRESSION: {sig} must never acquire self.inner mutex!"
            );
        }

        // Also catch ANY newly added `*_with_policy*` method in ClientHandle that forgets a lock-free check!
        let mut cursor = 0usize;
        while let Some(rel) = impl_body[cursor..].find("pub async fn ") {
            let fn_start = cursor + rel;
            let line_end = impl_body[fn_start..]
                .find('\n')
                .map(|o| fn_start + o)
                .unwrap_or(impl_body.len());
            let header = &impl_body[fn_start..line_end];
            if header.contains("_with_policy") {
                let slice = &impl_body[fn_start..];
                let next_fn = slice[13..]
                    .find("\n    pub ")
                    .map(|off| 13 + off)
                    .unwrap_or(slice.len());
                let body = &slice[..next_fn];
                if let Some(lock_pos) = body.find("self.inner.lock()") {
                    let before_lock = &body[..lock_pos];
                    let has_fast_path = before_lock.contains("local_read_hub")
                        || before_lock.contains("try_read_service_cache_lock_free")
                        || before_lock.contains("self.service_cache");
                    assert!(
                        has_fast_path,
                        "REGRESSION: newly added policy method `{header}` acquires self.inner.lock() before checking lock-free cache!"
                    );
                }
            }
            cursor = line_end;
        }
    }

    #[tokio::test]
    async fn client_handle_lock_free_disk_cache_hits_and_opaque_refs_stay_consistent() {
        let base = std::env::temp_dir().join(format!(
            "thukit-lock-free-disk-hit-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let cache_dir = base.join("cache");
        let handle = ClientHandle::new(
            Some(cache_dir.to_string_lossy().into_owned()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("offline ClientHandle::new");

        let test_user = "2026010099".to_owned();
        let now = chrono::Utc::now();
        {
            handle.local_read_hub.sync_context(|ctx| {
                ctx.username = Some(test_user.clone());
                ctx.stage = crate::protocol::AcademicStage::Graduate;
                ctx.stage_context_available = true;
                ctx.semester = "2026-2027-1".to_owned();
                ctx.semester_config = "2026-2027-1".to_owned();
            });
            // Seed THOS services memory snapshot in LocalReadHub
            let services_dto = crate::api::thos::ThosServicesDto {
                items: Vec::new(),
                reported_total: 0,
                complete: true,
                generated_at: now.to_rfc3339(),
                source: "live".to_owned(),
                status: "ready".to_owned(),
                error: None,
            };
            handle
                .local_read_hub
                .record_thos_services(&test_user, services_dto);
        }

        // Hold ClientHandle.inner lock exclusively to simulate in-flight login/overview!
        let _in_flight = handle.inner.lock().await;

        tokio::time::timeout(std::time::Duration::from_millis(500), async {
            let loaded_prefs = handle
                .load_experience_preferences()
                .expect("experience prefs must read lock-free while inner locked");
            assert!(loaded_prefs.preload);

            // Both CacheOnly and PreferFreshCache on THOS services return immediately lock-free!
            let thos_cache = handle
                .service_hall_services(ServiceHallReadPolicyDto::CacheOnly)
                .await
                .expect("THOS services CacheOnly hit while inner locked");
            assert_eq!(thos_cache.data.reported_total, 0);

            let thos_fresh = handle
                .service_hall_services(ServiceHallReadPolicyDto::PreferFreshCache)
                .await
                .expect("THOS services PreferFreshCache hit while inner locked");
            assert_eq!(thos_fresh.data.reported_total, 0);

            // Record Learn catalog & Library/Classroom directories via LocalReadHub and verify
            // generation stability on identical re-reads + bump on change.
            let gen1 = handle
                .local_read_hub
                .record_learn_catalog("2026-2027-1".to_owned(), vec!["c1".to_owned()]);
            let gen2 = handle
                .local_read_hub
                .record_learn_catalog("2026-2027-1".to_owned(), vec!["c1".to_owned()]);
            assert_eq!(
                gen1, gen2,
                "identical catalog re-read must keep course generation stable"
            );
            assert!(handle.local_read_hub.has_learn_course_id("c1"));

            let gen3 = handle.local_read_hub.record_learn_catalog(
                "2026-2027-1".to_owned(),
                vec!["c1".to_owned(), "c2".to_owned()],
            );
            assert_ne!(gen2, gen3, "changed catalog must advance course generation");

            let cgen1 = handle
                .local_read_hub
                .record_classroom_generation(vec![("六教".to_owned(), 16)]);
            let cgen2 = handle
                .local_read_hub
                .record_classroom_generation(vec![("六教".to_owned(), 16)]);
            assert_eq!(
                cgen1, cgen2,
                "identical classroom directory re-read must keep classroom generation stable"
            );
        })
        .await
        .expect("lock-free disk/memory hits must never block on inner lock");

        // Invalidate auth-bound state (simulating logout) and verify immediate isolation.
        handle.local_read_hub.invalidate_auth_bound_state(true);
        assert!(
            handle
                .service_hall_services(ServiceHallReadPolicyDto::CacheOnly)
                .await
                .is_err(),
            "post-logout THOS CacheOnly must fail closed"
        );
        assert!(!handle.local_read_hub.has_learn_course_id("c1"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn cold_start_metadata_with_saved_credentials_reports_restored_unverified_and_recovers() {
        let base = std::env::temp_dir().join(format!(
            "thukit_auth_recovery_meta_{}_{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let session_dir = base.join("session");
        let cred_dir = base.join("creds");
        std::fs::create_dir_all(&session_dir).expect("session dir");
        std::fs::create_dir_all(&cred_dir).expect("cred dir");

        let seed = "test-device-seed-recovery".to_owned();
        let fingerprint = {
            let probe = ClientHandle::new(
                None,
                None,
                None,
                None,
                None,
                Some(session_dir.to_string_lossy().into_owned()),
                None,
                Some(seed.clone()),
            )
            .expect("probe handle");
            let inner = probe.lock_inner_sync();
            inner.runtime().fingerprint_for_test().to_owned()
        };

        // Persist account recovery metadata with credentials_saved = true and
        // trust_device_requested = true, simulating a cold start after cookie
        // snapshot expiry (no cookie file on disk).
        let mut metadata = crate::session_persistence::ResumeAccountMetadata::new(
            "demo-student",
            None,
            Some(&fingerprint),
            true,
        )
        .expect("resume metadata");
        metadata.trust_device_requested = true;
        crate::session_persistence::save_account_metadata_at_root(&session_dir, &metadata)
            .expect("save account metadata");

        let handle = ClientHandle::new(
            None,
            Some(cred_dir.to_string_lossy().into_owned()),
            Some("test.recovery".to_owned()),
            None,
            None,
            Some(session_dir.to_string_lossy().into_owned()),
            None,
            Some(seed),
        )
        .expect("ClientHandle::new");

        // Before revalidation: saved credentials mean automatic recovery is enabled,
        // login is NOT required yet, and state is RestoredUnverified so cold-start
        // triggers silent trusted-device recovery instead of showing Expired/Login.
        let initial = handle.auth_status();
        assert_eq!(initial.identity.state, AccountStateDto::RestoredUnverified);
        assert_eq!(initial.identity.username.as_deref(), Some("demo-student"));
        assert!(initial.automatic_recovery_enabled);
        assert!(!initial.login_required);

        // When the private vault record is absent, identity_revalidate_restored_session
        // must actually execute resume_restored_session (not no-op!) and mark
        // login_required = true so Flutter routes directly to LoginPage.
        let after = handle
            .identity_revalidate_restored_session()
            .await
            .expect("revalidate_restored_session");
        assert_eq!(after.identity.state, AccountStateDto::Expired);
        assert!(after.login_required);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn cold_start_metadata_without_saved_credentials_requires_login_immediately() {
        let base = std::env::temp_dir().join(format!(
            "thukit_auth_recovery_no_creds_{}_{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let session_dir = base.join("session");
        std::fs::create_dir_all(&session_dir).expect("session dir");

        let seed = "test-device-seed-no-creds".to_owned();
        let fingerprint = {
            let probe = ClientHandle::new(
                None,
                None,
                None,
                None,
                None,
                Some(session_dir.to_string_lossy().into_owned()),
                None,
                Some(seed.clone()),
            )
            .expect("probe handle");
            let inner = probe.lock_inner_sync();
            inner.runtime().fingerprint_for_test().to_owned()
        };

        let metadata = crate::session_persistence::ResumeAccountMetadata::new(
            "demo-student",
            None,
            Some(&fingerprint),
            false,
        )
        .expect("resume metadata");
        crate::session_persistence::save_account_metadata_at_root(&session_dir, &metadata)
            .expect("save account metadata");

        let handle = ClientHandle::new(
            None,
            None,
            None,
            None,
            None,
            Some(session_dir.to_string_lossy().into_owned()),
            None,
            Some(seed),
        )
        .expect("ClientHandle::new");

        let initial = handle.auth_status();
        assert_eq!(initial.identity.state, AccountStateDto::Expired);
        assert!(!initial.automatic_recovery_enabled);
        assert!(initial.login_required);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn stale_electricity_and_campus_card_cache_only_reads_succeed_after_ttl() {
        let base = std::env::temp_dir().join(format!(
            "thukit-stale-balance-cache-only-{}",
            uuid::Uuid::new_v4()
        ));
        let session_dir = base.join("session");
        let cache_dir = base.join("cache");
        std::fs::create_dir_all(&session_dir).expect("create session dir");
        std::fs::create_dir_all(&cache_dir).expect("create cache dir");
        let seed = "test-stale-balance-seed-0123456789abcdef".to_owned();

        let (fingerprint, runtime_cache_path) = {
            let probe = ClientHandle::new(
                Some(cache_dir.to_string_lossy().into_owned()),
                None,
                None,
                None,
                None,
                Some(session_dir.to_string_lossy().into_owned()),
                None,
                Some(seed.clone()),
            )
            .expect("probe handle");
            let inner = probe.lock_inner_sync();
            let fp = inner.runtime().fingerprint_for_test().to_owned();
            let cp = probe.local_read_hub.cache_path_for_test();
            (fp, cp)
        };

        let username = "demo-student";
        let metadata = crate::session_persistence::ResumeAccountMetadata::new(
            username,
            None,
            Some(&fingerprint),
            false,
        )
        .expect("resume metadata");
        crate::session_persistence::save_account_metadata_at_root(&session_dir, &metadata)
            .expect("save account metadata");

        // Write 2-day-old stale caches (older than 1h fresh TTL and older than old 24h cap,
        // within the 7-day stale retention window).
        let stale_time = chrono::Utc::now() - chrono::Duration::hours(48);
        crate::api::runtime::write_stale_balance_caches_for_test(
            &runtime_cache_path,
            username,
            stale_time,
        );

        let handle = ClientHandle::new(
            Some(cache_dir.to_string_lossy().into_owned()),
            None,
            None,
            None,
            None,
            Some(session_dir.to_string_lossy().into_owned()),
            None,
            Some(seed),
        )
        .expect("ClientHandle::new");

        let elec = handle
            .electricity_remainder_with_policy(ReadPolicyDto::CacheOnly)
            .await
            .expect("stale electricity CacheOnly must succeed instead of InvalidResponse/CacheMiss");
        assert_eq!(elec.metadata.source, ReadSourceDto::PersistentCache);
        assert_eq!(elec.metadata.freshness, CacheFreshnessDto::Stale);
        assert!((elec.data.value - 88.5).abs() < 1e-6);

        let card = handle
            .campus_card_account_with_policy(ReadPolicyDto::CacheOnly)
            .await
            .expect("stale campus card CacheOnly must succeed instead of InvalidResponse/CacheMiss");
        assert_eq!(card.metadata.source, ReadSourceDto::PersistentCache);
        assert_eq!(card.metadata.freshness, CacheFreshnessDto::Stale);
        assert_eq!(card.data.balance_cents, 12345);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn thos_disk_cache_survives_restart_with_stale_cache_only_and_fails_closed_after_clear_or_logout() {
        let base = std::env::temp_dir().join(format!(
            "thukit_thos_disk_cache_{}_{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let cache_dir = base.join("cache");
        let session_dir = base.join("session");
        std::fs::create_dir_all(&cache_dir).expect("cache dir");
        std::fs::create_dir_all(&session_dir).expect("session dir");

        let seed = "test-device-seed-thos-disk-0001".to_owned();
        let (fingerprint, runtime_cache_path) = {
            let probe = ClientHandle::new(
                Some(cache_dir.to_string_lossy().into_owned()),
                None,
                None,
                None,
                None,
                Some(session_dir.to_string_lossy().into_owned()),
                None,
                Some(seed.clone()),
            )
            .expect("probe handle");
            let inner = probe.lock_inner_sync();
            let fp = inner.runtime().fingerprint_for_test().to_owned();
            let cp = probe.local_read_hub.cache_path_for_test();
            (fp, cp)
        };
        let username = "thos-stale-user";

        let metadata = crate::session_persistence::ResumeAccountMetadata::new(
            username,
            None,
            Some(&fingerprint),
            false,
        )
        .expect("resume metadata");
        crate::session_persistence::save_account_metadata_at_root(&session_dir, &metadata)
            .expect("save account metadata");

        // Write 2-day-old stale THOS disk caches (older than 60s fresh window,
        // within the 7-day stale retention window).
        let stale_time = chrono::Utc::now() - chrono::Duration::hours(48);
        crate::api::runtime::write_stale_thos_caches_for_test(
            &runtime_cache_path,
            username,
            stale_time,
        );

        let handle = ClientHandle::new(
            Some(cache_dir.to_string_lossy().into_owned()),
            None,
            None,
            None,
            None,
            Some(session_dir.to_string_lossy().into_owned()),
            None,
            Some(seed),
        )
        .expect("ClientHandle::new");

        // Lock-free even while inner lock is held!
        let in_flight = handle.inner.lock().await;
        let pending = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            handle.service_hall_pending(ServiceHallReadPolicyDto::CacheOnly),
        )
        .await
        .expect("THOS pending CacheOnly must not block on inner lock")
        .expect("stale THOS pending disk cache must hit on CacheOnly");
        assert_eq!(pending.metadata.source, ReadSourceDto::PersistentCache);
        assert_eq!(pending.metadata.freshness, CacheFreshnessDto::Stale);
        assert_eq!(pending.data.reported_pending_count, 1);
        assert_eq!(pending.data.tasks.len(), 1);
        assert_eq!(pending.data.tasks[0].title, "学籍证明申请");

        let services = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            handle.service_hall_services(ServiceHallReadPolicyDto::CacheOnly),
        )
        .await
        .expect("THOS services CacheOnly must not block on inner lock")
        .expect("stale THOS services disk cache must hit on CacheOnly");
        assert_eq!(services.metadata.source, ReadSourceDto::PersistentCache);
        assert_eq!(services.metadata.freshness, CacheFreshnessDto::Stale);
        assert_eq!(services.data.reported_total, 1);
        assert_eq!(services.data.services[0].name, "在学证明");
        drop(in_flight);

        // clear_local_cache must wipe THOS disk & memory caches.
        let removed = handle.clear_local_cache();
        assert!(removed >= 2, "expected both THOS cache files removed, got {removed}");
        assert_eq!(
            handle
                .service_hall_pending(ServiceHallReadPolicyDto::CacheOnly)
                .await
                .unwrap_err()
                .code,
            "cache_miss"
        );
        assert_eq!(
            handle
                .service_hall_services(ServiceHallReadPolicyDto::CacheOnly)
                .await
                .unwrap_err()
                .code,
            "cache_miss"
        );

        // Re-seed disk cache, then log out and verify fail-closed isolation!
        crate::api::runtime::write_stale_thos_caches_for_test(
            &runtime_cache_path,
            username,
            chrono::Utc::now(),
        );
        let _ = handle.logout_identity().expect("logout_identity");
        assert!(
            handle
                .service_hall_pending(ServiceHallReadPolicyDto::CacheOnly)
                .await
                .is_err(),
            "post-logout THOS pending CacheOnly must fail closed"
        );
        assert!(
            handle
                .service_hall_services(ServiceHallReadPolicyDto::CacheOnly)
                .await
                .is_err(),
            "post-logout THOS services CacheOnly must fail closed"
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
