//! Stable application-facing client and domain facades.

use std::{fmt, path::PathBuf};

use thukit_engine::{
    CourseScore,
    api::experience::ExperiencePreferencesDto,
    assessment_read::{
        AssessmentAnswers as EngineAssessmentAnswers,
        AssessmentFormView as EngineAssessmentFormView, AssessmentList as EngineAssessmentList,
        AssessmentRef,
    },
    auth::{AccountAuthStatus, AuthStatus, SecondFactorMethod, SelfServiceLoginPhase},
    bank_read::{BankLedger, BankPaymentLedger, GraduateIncomePage},
    calendar_api::{LearnTermCalendar, SchoolCalendarImage, SchoolCalendarQuery},
    campus_card_api::{
        CampusCardAccount, CampusCardInteraction, CampusCardPasswordRequest,
        CampusCardTransactionRange, CampusCardTransactions, CampusCardWriteRequest,
    },
    classrooms_api::{
        BuildingRef, ClassroomAvailability, ClassroomBuildings, ClassroomWeekSelection,
    },
    client::{
        AssessmentClient as EngineAssessmentClient, BankClient as EngineBankClient,
        CalendarClient as EngineCalendarClient, CampusCardClient as EngineCampusCardClient,
        ClassroomsClient as EngineClassroomsClient, Client as EngineClient,
        ClientBuilder as EngineClientBuilder, ClientCachePolicy as EngineCachePolicy,
        CourseScoreClient as EngineCourseScoreClient,
        CredentialStoragePolicy as EngineCredentialStoragePolicy,
        ElectricityClient as EngineElectricityClient, IdentityLoginOutcome, IdentityLoginRequest,
        IdentitySessionStoragePolicy as EngineIdentitySessionStoragePolicy,
        InfoPortalClient as EngineInfoPortalClient,
        PublicCampusClient as EnginePublicCampusClient,
        InvoiceClient as EngineInvoiceClient, LearnClient as EngineLearnClient,
        LibraryClient as EngineLibraryClient, LibraryRoomClient as EngineLibraryRoomClient,
        NetworkClient as EngineNetworkClient, NetworkProfilesClient as EngineNetworkProfilesClient,
        NewsClient as EngineNewsClient, PhysicalExamClient as EnginePhysicalExamClient,
        ProgramClient as EngineProgramClient, RegistrarClient as EngineRegistrarClient,
        ReservesClient as EngineReservesClient, SelfServiceCaptcha,
        SelfServiceClient as EngineSelfServiceClient, SelfServiceLoginOutcome,
        ServiceHallClient as EngineServiceHallClient, SportsClient as EngineSportsClient,
    },
    electricity_api::{ElectricityPaymentHistory, ElectricityRemainder},
    error::Error,
    invoice_read::{InvoiceDocument, InvoicePage, InvoiceRef},
    learn_api::{
        CourseAnnouncements, CourseCatalog, CourseDiscussions, CourseFileCategories, CourseFileRef,
        CourseFiles, CourseRef, HomeworkDetail, HomeworkGradeReport, HomeworkList, HomeworkRef, SavedCourseFile,
    },
    library_api::{
        FloorRef, LibraryAvailability, LibraryDay, LibraryDirectory, LibraryFloors, LibraryRef,
        LibraryReservationRef, LibraryReservations, LibrarySections, LibrarySocketAvailability,
        LibraryTimeWindows, SeatRef, SeatWindowRef, SectionRef,
    },
    library_room_read::{LibraryRoomCatalog, LibraryRoomRecord},
    network::{
        NetworkProfileId, NetworkProfileInput, NetworkProfilePassword, NetworkProfileStoragePolicy,
        NetworkProfileSummary, PortalConnectionResult, PreparedNetworkInput,
    },
    news::{
        ArticleDetail, ArticleRef, NewsCatalog, NewsChannelRef, NewsFavorites, NewsPage, NewsQuery,
        NewsSourceRef, NewsSubscriptionRef, NewsSubscriptions,
    },
    overview_api::{DailyOverview, OverviewClient as EngineOverviewClient},
    physical_exam_read::PhysicalExamReport,
    program_read::ProgramCompletion,
    read::{ReadPolicy, ReadResult},
    registrar_api::{ExamReport, GradeReport, SemesterSchedule},
    reserves_read::{ReservesBookDetail, ReservesRef, ReservesSearch},
    self_service::{AccountProfile, DeviceRef, OnlineDevice, UsageBalance},
    service_hall::{
        PendingTasks, PhaseDetails, ServiceDirectory, ServiceHallReadPolicy, TaskView,
        WorkflowTaskList, WorkflowTaskRef,
    },
    sports_read::{SportsReservationRecord, SportsResources},
    sports_write::SportsCaptcha,
};
use zeroize::Zeroize;

/// Cache-directory behavior for one client instance.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClientCachePolicy {
    /// Create a private temporary directory and remove it when the client is
    /// dropped. Auth persistence remains controlled by the separate Auth
    /// storage policies, which default to memory-only.
    Ephemeral,
    /// Store non-credential read caches in this host-selected directory.
    Directory(PathBuf),
}

impl From<ClientCachePolicy> for EngineCachePolicy {
    fn from(value: ClientCachePolicy) -> Self {
        match value {
            ClientCachePolicy::Ephemeral => Self::Ephemeral,
            ClientCachePolicy::Directory(path) => Self::Directory(path),
        }
    }
}

/// Storage for credentials the user explicitly chooses to remember.
///
/// This is independent from Identity session snapshots and local network
/// profiles. `JsonDirectory` is the app-managed file mode: Rust writes readable
/// JSON under a host-selected app data directory. This does not call an
/// operating-system credential service.
#[non_exhaustive]
pub enum CredentialStoragePolicy {
    /// Do not persist Auth passwords.
    MemoryOnly,
    /// Store explicitly remembered credentials in this private directory.
    JsonDirectory {
        /// Application-selected private root directory for credential files.
        root: PathBuf,
        /// Stable host namespace isolating credential files from other apps.
        namespace: String,
    },
}

impl std::fmt::Debug for CredentialStoragePolicy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MemoryOnly => formatter.write_str("CredentialStoragePolicy::MemoryOnly"),
            Self::JsonDirectory { .. } => formatter
                .debug_struct("CredentialStoragePolicy::JsonDirectory")
                .field("configured", &true)
                .finish(),
        }
    }
}

impl From<CredentialStoragePolicy> for EngineCredentialStoragePolicy {
    fn from(value: CredentialStoragePolicy) -> Self {
        match value {
            CredentialStoragePolicy::MemoryOnly => Self::MemoryOnly,
            CredentialStoragePolicy::JsonDirectory { root, namespace } => {
                Self::JsonDirectory { root, namespace }
            }
        }
    }
}

/// Persistence for Identity cookies used by explicit session recovery.
///
/// The default keeps cookies in memory. The file option stores a readable,
/// device-bound JSON snapshot under the application-selected app data
/// directory. Restored sessions remain unverified until explicitly checked.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdentitySessionStoragePolicy {
    /// Keep Identity cookies only for the owning Client lifetime.
    MemoryOnly,
    /// Store a readable, device-bound snapshot in this directory.
    JsonDirectory(PathBuf),
}

impl From<IdentitySessionStoragePolicy> for EngineIdentitySessionStoragePolicy {
    fn from(value: IdentitySessionStoragePolicy) -> Self {
        match value {
            IdentitySessionStoragePolicy::MemoryOnly => Self::MemoryOnly,
            IdentitySessionStoragePolicy::JsonDirectory(path) => Self::JsonDirectory(path),
        }
    }
}

/// Builds a client without performing authentication or network requests.
pub struct ClientBuilder {
    inner: EngineClientBuilder,
}

impl ClientBuilder {
    /// Selects where non-credential business read caches are stored.
    pub fn cache_policy(mut self, policy: ClientCachePolicy) -> Self {
        self.inner = self.inner.cache_policy(policy.into());
        self
    }

    /// Selects opt-in storage for local network profiles. This policy is
    /// independent of Auth sessions and defaults to memory-only.
    pub fn network_profile_storage(mut self, policy: NetworkProfileStoragePolicy) -> Self {
        self.inner = self.inner.network_profile_storage(policy);
        self
    }

    /// Selects explicit persistence for Identity and its shared service-cookie
    /// snapshot. Its path is independent from the service-cache directory.
    /// Restored cookies remain unverified until the caller invokes
    /// [`IdentityAuthClient::revalidate_restored_session`].
    pub fn identity_session_storage(mut self, policy: IdentitySessionStoragePolicy) -> Self {
        self.inner = self.inner.identity_session_storage(policy.into());
        self
    }

    /// Selects a separately scoped store for explicit Auth credential choices.
    pub fn credential_storage(mut self, policy: CredentialStoragePolicy) -> Self {
        self.inner = self.inner.credential_storage(policy.into());
        self
    }

    /// Builds one Rust runtime with two independent account domains.
    pub fn build(self) -> Result<Client, Error> {
        Ok(Client {
            inner: self.inner.build()?,
        })
    }
}

impl Default for ClientBuilder {
    fn default() -> Self {
        Self {
            inner: EngineClient::builder(),
        }
    }
}

/// A single-owner client for Tsinghua services.
///
/// Identity and SelfService sessions are independent and may use different
/// usernames. Local campus-network profiles belong to [`crate::network`] and
/// never create a third account slot.
pub struct Client {
    inner: EngineClient,
}

impl Client {
    /// Starts a client with isolated, memory-only authentication state.
    pub fn builder() -> ClientBuilder {
        ClientBuilder::default()
    }

    /// Borrows the two account-domain authentication APIs.
    pub fn auth(&mut self) -> AuthClient<'_> {
        AuthClient {
            inner: &mut self.inner,
        }
    }

    /// Borrows online service-hall workflow reads.
    pub fn service_hall(&mut self) -> ServiceHallClient<'_> {
        ServiceHallClient {
            inner: self.inner.service_hall(),
        }
    }

    /// Borrows read-only INFO news queries and context-bound article details.
    pub fn news(&mut self) -> NewsClient<'_> {
        NewsClient {
            inner: self.inner.news(),
        }
    }

    /// Borrows the INFO Portal workbench, campus events, portal apps,
    /// department guide, news enhancements, and graduate `zhjw` facade.
    pub fn info_portal(&mut self) -> InfoPortalClient<'_> {
        InfoPortalClient {
            inner: self.inner.info_portal(),
        }
    }

    /// Borrows the public & logistics campus read-only facade (93001 phonebook,
    /// hospital medicine search, library electronic resources navigation, and
    /// 93001 logistics portal/repairs/dining/hotels).
    pub fn public_campus(&self) -> PublicCampusClient<'_> {
        PublicCampusClient {
            inner: self.inner.public_campus(),
        }
    }

    /// Borrows network-learning course and student-assignment reads.
    pub fn learn(&mut self) -> LearnClient<'_> {
        LearnClient {
            inner: self.inner.learn(),
        }
    }

    /// Borrows Registrar reads for the authenticated academic account.
    pub fn registrar(&mut self) -> RegistrarClient<'_> {
        RegistrarClient {
            inner: self.inner.registrar(),
        }
    }

    /// Borrows the account-bound daily overview from this Client.
    pub fn overview(&mut self) -> OverviewClient<'_> {
        OverviewClient {
            inner: self.inner.overview(),
        }
    }

    /// Loads account-scoped dashboard and location preferences from this
    /// Client's verified Identity account. No service request is made.
    pub fn load_experience_preferences(&self) -> Result<ExperiencePreferencesDto, Error> {
        self.inner.load_experience_preferences()
    }

    /// Saves validated dashboard and location preferences for this Client's
    /// verified Identity account.
    pub fn save_experience_preferences(
        &self,
        preferences: ExperiencePreferencesDto,
    ) -> Result<ExperiencePreferencesDto, Error> {
        self.inner.save_experience_preferences(preferences)
    }

    /// Borrows read-only library queries through the shared Rust runtime.
    pub fn library(&mut self) -> LibraryClient<'_> {
        LibraryClient {
            inner: self.inner.library(),
        }
    }

    /// Borrows read-only classroom building and weekly-availability reads.
    pub fn classrooms(&mut self) -> ClassroomsClient<'_> {
        ClassroomsClient {
            inner: self.inner.classrooms(),
        }
    }

    /// Borrows read-only campus-card operations through this Client's shared
    /// Rust runtime. The target-specific card password is a one-shot service
    /// interaction, not a third Auth account.
    pub fn campus_card(&mut self) -> CampusCardClient<'_> {
        CampusCardClient {
            inner: self.inner.campus_card(),
        }
    }

    /// Borrows read-only electricity balance and payment-history operations.
    pub fn electricity(&mut self) -> ElectricityClient<'_> {
        ElectricityClient {
            inner: self.inner.electricity(),
        }
    }

    /// Borrows the read-only physical-education test report.
    pub fn physical_exam(&mut self) -> PhysicalExamClient<'_> {
        PhysicalExamClient {
            inner: self.inner.physical_exam(),
        }
    }

    /// Borrows the read-only degree-program completion report.
    pub fn program(&mut self) -> ProgramClient<'_> {
        ProgramClient {
            inner: self.inner.program(),
        }
    }

    /// Borrows the read-only teaching-evaluation questionnaire list.
    pub fn assessment(&mut self) -> AssessmentClient<'_> {
        AssessmentClient {
            inner: self.inner.assessment(),
        }
    }

    /// Borrows the read-only e-invoice list and document reads.
    pub fn invoice(&mut self) -> InvoiceClient<'_> {
        InvoiceClient {
            inner: self.inner.invoice(),
        }
    }

    /// Borrows the read-only bank payroll and graduate-income statements.
    pub fn bank(&mut self) -> BankClient<'_> {
        BankClient {
            inner: self.inner.bank(),
        }
    }

    /// Borrows the read-only per-course score lookup.
    pub fn course_score(&mut self) -> CourseScoreClient<'_> {
        CourseScoreClient {
            inner: self.inner.course_score(),
        }
    }

    /// Borrows the read-only sports-venue resources and reservation records.
    pub fn sports(&mut self) -> SportsClient<'_> {
        SportsClient {
            inner: self.inner.sports(),
        }
    }

    /// Borrows the read-only course-reserve textbook catalogue.
    pub fn reserves(&mut self) -> ReservesClient<'_> {
        ReservesClient {
            inner: self.inner.reserves(),
        }
    }

    /// Borrows the read-only CAB study-room catalogue and the account's own
    /// reservations.
    pub fn library_room(&mut self) -> LibraryRoomClient<'_> {
        LibraryRoomClient {
            inner: self.inner.library_room(),
        }
    }

    /// Borrows school-wide calendar reads and Learn's term timeline.
    pub fn calendar(&mut self) -> CalendarClient<'_> {
        CalendarClient {
            inner: self.inner.calendar(),
        }
    }

    /// Borrows business data associated with the independent SelfService
    /// account. Login and account state are managed through [`Self::auth`].
    pub fn self_service(&mut self) -> SelfServiceClient<'_> {
        SelfServiceClient {
            inner: self.inner.self_service(),
        }
    }

    /// Borrows read-only observations for the local campus-network path.
    pub fn network(&mut self) -> NetworkClient<'_> {
        NetworkClient {
            inner: self.inner.network(),
        }
    }

    /// Borrows New Tsinghua Hall / Arts Education Center events and schedule
    /// (`www.hall.tsinghua.edu.cn`).
    pub fn hall(&mut self) -> thukit_engine::client_extra::HallClient<'_> {
        self.inner.hall()
    }

    /// Borrows Student Career Development Center talks, fairs, and job posts
    /// (`career.cic.tsinghua.edu.cn`).
    pub fn career(&mut self) -> thukit_engine::client_extra::CareerClient<'_> {
        self.inner.career()
    }

    /// Borrows real-time Tsinghua Library occupancy and seat availability
    /// snapshots.
    pub fn library_traffic(&mut self) -> thukit_engine::client_extra::LibraryTrafficClient<'_> {
        self.inner.library_traffic()
    }

    /// Borrows Shuimu Discover Library search and My Library account views
    /// (`discover.lib.tsinghua.edu.cn`).
    pub fn discover_lib(&mut self) -> thukit_engine::client_extra::DiscoverLibClient<'_> {
        self.inner.discover_lib()
    }

    /// Borrows Tsinghua Cloud (Seafile Pro) library browsing and file operations
    /// (`cloud.tsinghua.edu.cn`).
    pub fn cloud(&mut self) -> thukit_engine::client_extra::CloudClient<'_> {
        self.inner.cloud()
    }

    /// Borrows Rain Classroom / Hetang Yuketang read-only course and lesson views
    /// (`pro.yuketang.cn`).
    pub fn yuketang(&mut self) -> thukit_engine::client_extra::YuketangClient<'_> {
        self.inner.yuketang()
    }

    /// Borrows Tsinghua Student Mail (Coremail XT5) folder and message operations
    /// (`mails.tsinghua.edu.cn`).
    pub fn mail(&mut self) -> thukit_engine::client_extra::MailClient<'_> {
        self.inner.mail()
    }

    /// Borrows Web Learning write operations (such as homework submission and
    /// discussion replies).
    pub fn learn_write(&mut self) -> thukit_engine::client_extra::LearnWriteClient<'_> {
        self.inner.learn_write()
    }

    /// Borrows CAB study-room (`cab.lib.tsinghua.edu.cn`) reservation and
    /// cancellation write operations.
    pub fn library_room_write(
        &mut self,
    ) -> thukit_engine::client_extra::LibraryRoomWriteClient<'_> {
        self.inner.library_room_write()
    }

    /// Borrows extended sports-venue booking and order helpers.
    /// Teaching building study room reservation (`jxlytj.tsinghua.edu.cn`, `/site`).
    pub fn teaching_study_room(&mut self) -> thukit_engine::client_extra::TeachingStudyRoomClient<'_> {
        self.inner.teaching_study_room()
    }

    pub fn sports_venue(&mut self) -> thukit_engine::client_extra::SportsVenueClient<'_> {
        self.inner.sports_venue()
    }

    /// Borrows the campus shuttle timetable and surrounding public transit client.
    pub fn campus_bus(&mut self) -> thukit_engine::client_extra::CampusBusClient<'_> {
        self.inner.campus_bus()
    }

    /// Borrows the course selection and catalog reader client (`zhjwxk` / `yjsy`).
    /// Accesses read-only campus extras (off-campus e-resources, regulations, study rooms, archives).
    pub fn campus_extras(
        &mut self,
    ) -> thukit_engine::client_extra::CampusExtrasClient<'_> {
        self.inner.campus_extras()
    }

    pub fn course_selection(
        &mut self,
    ) -> thukit_engine::client_extra::CourseSelectionClient<'_> {
        self.inner.course_selection()
    }

    /// Reads the full graduate degree training plan for the authenticated
    /// Identity account.
    pub async fn graduate_full_plan(
        &mut self,
    ) -> Result<thukit_engine::program_read::FullProgram, Error> {
        self.inner.graduate_full_plan().await
    }
}

/// Authentication state and account-specific login flows.
pub struct AuthClient<'client> {
    inner: &'client mut EngineClient,
}

impl AuthClient<'_> {
    /// Returns the current states of both independent account domains.
    pub fn status(&self) -> AuthStatus {
        self.inner.auth_status()
    }

    /// Borrows the unified Identity login and second-factor flow.
    pub fn identity(&mut self) -> IdentityAuthClient<'_> {
        IdentityAuthClient { inner: self.inner }
    }

    /// Borrows the independent network self-service login flow.
    pub fn self_service(&mut self) -> SelfServiceAuthClient<'_> {
        SelfServiceAuthClient { inner: self.inner }
    }

    /// Logs out both account domains and their authenticated service sessions.
    /// Local network connection profiles are unaffected.
    pub fn logout_all(&mut self) -> Result<AuthStatus, Error> {
        self.inner.logout_all()
    }
}

/// Unified Identity authentication operations.
pub struct IdentityAuthClient<'client> {
    inner: &'client mut EngineClient,
}

impl IdentityAuthClient<'_> {
    /// Returns the current Identity account state.
    pub fn status(&self) -> AccountAuthStatus {
        self.inner.auth_status().identity().clone()
    }

    /// Returns an active Identity or downstream service second-factor
    /// challenge. Card target-password prompts remain available from
    /// [`CampusCardClient::pending_interaction`].
    pub fn interaction(&self) -> Result<Option<IdentityLoginOutcome>, Error> {
        self.inner.identity_interaction()
    }

    /// Explicitly revalidates a restored Identity cookie snapshot. This is a
    /// no-op when no restorable session is present and does not submit any
    /// saved password.
    pub async fn revalidate_restored_session(&mut self) -> Result<AuthStatus, Error> {
        self.inner.revalidate_identity_session().await
    }

    /// Starts Identity login with the selected academic stage preference.
    pub async fn login(
        &mut self,
        request: IdentityLoginRequest,
    ) -> Result<IdentityLoginOutcome, Error> {
        self.inner.login_identity(request).await
    }

    /// Sends a second-factor code requested by the current Identity challenge.
    pub async fn send_code(
        &mut self,
        method: SecondFactorMethod,
    ) -> Result<IdentityLoginOutcome, Error> {
        self.inner.send_second_factor_code(method).await
    }

    /// Completes the current Identity second-factor challenge once.
    pub async fn submit_code(
        &mut self,
        method: SecondFactorMethod,
        code: String,
    ) -> Result<IdentityLoginOutcome, Error> {
        self.inner.complete_second_factor(method, code).await
    }

    /// Logs out Identity and invalidates service proofs derived from it. If a
    /// SelfService account was selected, it remains visible as expired because
    /// that service shares Identity's access route.
    pub fn logout(&mut self) -> Result<AuthStatus, Error> {
        self.inner.logout_identity()
    }
}

/// One-shot credentials for an independent SelfService login.
pub struct SelfServiceLoginRequest {
    username: String,
    password: String,
    remember_credentials: bool,
}

impl SelfServiceLoginRequest {
    /// Creates a request from the account name and password entered by the
    /// user. The two values are independent from Identity credentials.
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
            remember_credentials: false,
        }
    }

    /// Explicitly opts this SelfService account into Rust-owned credential
    /// storage. The Client must have a credential store configured. This
    /// never restores a session or bypasses a future captcha.
    pub fn remember_credentials(mut self, remember: bool) -> Self {
        self.remember_credentials = remember;
        self
    }
}

impl fmt::Debug for SelfServiceLoginRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelfServiceLoginRequest")
            .field("username_present", &!self.username.trim().is_empty())
            .field("password_present", &!self.password.is_empty())
            .field("remember_credentials", &self.remember_credentials)
            .finish()
    }
}

impl Drop for SelfServiceLoginRequest {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

/// USEREG authentication operations for the SelfService account domain.
pub struct SelfServiceAuthClient<'client> {
    inner: &'client mut EngineClient,
}

impl SelfServiceAuthClient<'_> {
    /// Returns the current SelfService account state.
    pub fn status(&self) -> AccountAuthStatus {
        self.inner.auth_status().self_service().clone()
    }

    /// Returns the local captcha phase without making a request.
    ///
    /// An expired or invalid challenge is cleared and reported as
    /// [`SelfServiceLoginPhase::RestartRequired`].
    pub fn login_phase(&mut self) -> SelfServiceLoginPhase {
        self.inner.self_service_login_phase()
    }

    /// Logs out only SelfService. Identity remains active, and the local
    /// campus-network profiles are unchanged.
    pub fn logout(&mut self) -> AuthStatus {
        self.inner.logout_self_service()
    }

    /// Starts one login attempt and returns its image captcha. Identity may
    /// provide the access route, but these credentials remain SelfService
    /// credentials.
    pub async fn start_login(
        &mut self,
        mut request: SelfServiceLoginRequest,
    ) -> Result<SelfServiceCaptcha, Error> {
        self.inner
            .start_self_service_login(
                std::mem::take(&mut request.username),
                std::mem::take(&mut request.password),
                request.remember_credentials,
            )
            .await
    }

    /// Starts the captcha flow using a previously remembered credential. The
    /// password remains in Rust and the user must still complete the captcha.
    pub async fn start_saved_login(
        &mut self,
        username: impl Into<String>,
    ) -> Result<SelfServiceCaptcha, Error> {
        self.inner
            .start_saved_self_service_login(username.into())
            .await
    }

    /// Forgets one account's stored SelfService password without logging out.
    pub fn forget_saved_credentials(&mut self, username: &str) -> Result<(), Error> {
        self.inner.forget_saved_self_service_credentials(username)
    }

    /// Refreshes the active captcha explicitly. This does not resubmit a
    /// previous password or captcha answer.
    pub async fn refresh_captcha(&mut self) -> Result<SelfServiceCaptcha, Error> {
        self.inner.refresh_self_service_captcha().await
    }

    /// Submits the human-entered captcha and optional service SMS code once.
    pub async fn submit_captcha(
        &mut self,
        answer: String,
        sms_code: Option<String>,
    ) -> Result<SelfServiceLoginOutcome, Error> {
        self.inner
            .complete_self_service_login(answer, sms_code)
            .await
    }

    /// Cancels only the unfinished SelfService captcha flow.
    pub fn cancel_login(&mut self) {
        self.inner.cancel_self_service_login();
    }
}

/// Service-hall reads through this client's shared runtime.
pub struct ServiceHallClient<'client> {
    inner: EngineServiceHallClient<'client>,
}

impl ServiceHallClient<'_> {
    /// Reads pending online workflow tasks with the requested cache policy.
    pub async fn pending(
        &mut self,
        policy: ServiceHallReadPolicy,
    ) -> Result<ReadResult<PendingTasks>, Error> {
        self.inner.pending(policy).await
    }

    /// Reads the complete read-only online service catalogue.
    pub async fn services(
        &mut self,
        policy: ServiceHallReadPolicy,
    ) -> Result<ReadResult<ServiceDirectory>, Error> {
        self.inner.services(policy).await
    }

    /// Searches and filters the online service catalogue.
    pub async fn search_services(
        &mut self,
        filter: crate::service_hall::ThosServiceFilter,
        force_refresh: bool,
    ) -> Result<ReadResult<ServiceDirectory>, Error> {
        self.inner.search_services(filter, force_refresh).await
    }

    /// Reads completed items, drafts, copies, or phased workflows.
    pub async fn tasks(
        &mut self,
        view: TaskView,
        policy: ServiceHallReadPolicy,
    ) -> Result<ReadResult<WorkflowTaskList>, Error> {
        self.inner.tasks(view, policy).await
    }

    /// Reads the verified stages of a task from this Client's recent complete
    /// phased-workflow list.
    pub async fn phase_details(
        &mut self,
        reference: &WorkflowTaskRef,
        policy: ServiceHallReadPolicy,
    ) -> Result<ReadResult<PhaseDetails>, Error> {
        self.inner.phase_details(reference, policy).await
    }
}

/// INFO news operations through this client's shared Rust runtime.
pub struct NewsClient<'client> {
    inner: EngineNewsClient<'client>,
}

/// Network-learning courses and read-only student assignments.
pub struct LearnClient<'client> {
    inner: EngineLearnClient<'client>,
}

/// Schedule, grade, and examination reads through the shared Rust runtime.
pub struct RegistrarClient<'client> {
    inner: EngineRegistrarClient<'client>,
}

/// A daily academic summary built inside the same authenticated runtime.
pub struct OverviewClient<'client> {
    inner: EngineOverviewClient<'client>,
}

impl OverviewClient<'_> {
    /// Reads a campus date using the specified cache policy. Cache-only reads
    /// never send a request. A partial result retains section-failure flags.
    pub async fn day(
        &mut self,
        date: chrono::NaiveDate,
        policy: ReadPolicy,
    ) -> Result<ReadResult<DailyOverview>, Error> {
        self.inner.day(date, policy).await
    }
}

/// Library directory, opening-window, seat, and socket reads.
pub struct LibraryClient<'client> {
    inner: EngineLibraryClient<'client>,
}

/// Classroom building directories and verified weekly availability.
pub struct ClassroomsClient<'client> {
    inner: EngineClassroomsClient<'client>,
}

/// Read-only campus-card data and the explicit target-password challenge.
pub struct CampusCardClient<'client> {
    inner: EngineCampusCardClient<'client>,
}

impl CampusCardClient<'_> {
    /// Returns the current service-password interaction, if a preceding read
    /// explicitly requested one.
    pub fn pending_interaction(&self) -> Option<CampusCardInteraction> {
        self.inner.pending_interaction()
    }

    /// Reads the card account with source and freshness metadata.
    pub async fn account(&mut self) -> Result<ReadResult<CampusCardAccount>, Error> {
        self.inner.account().await
    }

    /// Reads a complete, bounded transaction date range.
    pub async fn transactions(
        &mut self,
        range: CampusCardTransactionRange,
    ) -> Result<ReadResult<CampusCardTransactions>, Error> {
        self.inner.transactions(range).await
    }

    /// Submits a card-service password requested by this Client's active
    /// challenge. The password is consumed and zeroized in Rust.
    pub async fn submit_password(
        &mut self,
        request: CampusCardPasswordRequest,
    ) -> Result<(), Error> {
        self.inner.submit_password(request).await
    }

    /// Cancels the pending prompt without sending a request.
    pub fn cancel_password_challenge(&mut self) -> bool {
        self.inner.cancel_password_challenge()
    }

    /// Applies one card state change: reporting the card lost, reversing that,
    /// changing the transaction password, changing the spending limits, or
    /// topping the card up from its own bound bank account.
    ///
    /// The request is validated and consumed before dispatch, and the change is
    /// sent **exactly once**.  A result reported as `outcome_unconfirmed` was
    /// dispatched but its effect is unknown; it is not sent a second time, and
    /// this call does not re-authenticate and retry either.  The caller learns
    /// what happened by reading [`Self::account`] — the card's own state —
    /// rather than by calling this again.
    ///
    /// An `authentication_rejected` answer is the service's own refusal, so
    /// nothing was applied and the caller may correct its input.
    ///
    /// The transaction password is the card's own service secret.  It is neither
    /// the account password nor the card-service SSO password
    /// [`Self::submit_password`] carries; it is not stored, not logged, and is
    /// zeroized when the request is dropped.
    pub async fn apply_write(&mut self, request: CampusCardWriteRequest) -> Result<(), Error> {
        self.inner.apply_write(request).await
    }
}

/// Read-only dorm-electricity reads through this Client's shared runtime.
pub struct ElectricityClient<'client> {
    inner: EngineElectricityClient<'client>,
}

impl ElectricityClient<'_> {
    /// Reads the source's numeric remainder with cache provenance.
    pub async fn remainder(&mut self) -> Result<ReadResult<ElectricityRemainder>, Error> {
        self.inner.remainder().await
    }

    /// Reads the complete payment-history table with cache provenance.
    pub async fn payment_history(
        &mut self,
    ) -> Result<ReadResult<ElectricityPaymentHistory>, Error> {
        self.inner.payment_history().await
    }

    /// Replaces the dormitory service account's own password.
    ///
    /// The dormitory application is the one the electricity reads already reach,
    /// so this uses that proven session; a caller with no proven session is
    /// refused rather than handed a second authentication path.
    ///
    /// The password is copied into exactly one request body, zeroized when that
    /// body is dropped, and is never a result field, a log field or a recorded
    /// failure code.
    ///
    /// The reset is dispatched **exactly once** and is never retried.  An answer
    /// that does not carry affirmative acceptance — which is this route's ordinary
    /// outcome, because the service's own client discards the reply — is reported
    /// as [`crate::error::ErrorCode::OutcomeUnconfirmed`] and must not be resolved by calling
    /// this again: the change may already be in effect.  Sign in with the new
    /// password to find out what happened.
    pub async fn reset_home_password(&mut self, new_password: &str) -> Result<(), Error> {
        self.inner.reset_home_password(new_password).await
    }
}

/// Read-only physical-education test results through this Client's shared
/// runtime. An explicit no-result answer is data, not an error.
pub struct PhysicalExamClient<'client> {
    inner: EnginePhysicalExamClient<'client>,
}

impl PhysicalExamClient<'_> {
    /// Reads the validated physical-education report.
    pub async fn result(&mut self) -> Result<ReadResult<PhysicalExamReport>, Error> {
        self.inner.result().await
    }
}

/// Read-only degree-program completion through this Client's shared runtime.
/// The report is read live on every call; there is no cached fallback.
pub struct ProgramClient<'client> {
    inner: EngineProgramClient<'client>,
}

impl ProgramClient<'_> {
    /// Reads the plan-wide completion report.
    pub async fn completion(&mut self) -> Result<ReadResult<ProgramCompletion>, Error> {
        self.inner.completion().await
    }
}

/// Read-only teaching-evaluation questionnaire list through this Client's
/// shared runtime. Each item carries an opaque reference; the questionnaire
/// itself is never assembled or returned to the caller.
pub struct AssessmentClient<'client> {
    inner: EngineAssessmentClient<'client>,
}

impl AssessmentClient<'_> {
    /// Reads the questionnaires the account may currently fill in.
    ///
    /// A closed window is reported as the service's own "not available"
    /// state, never as a validated empty list.
    pub async fn list(&mut self) -> Result<ReadResult<EngineAssessmentList>, Error> {
        self.inner.list().await
    }

    /// Reads one questionnaire's questions and the answers the service
    /// currently holds for them.
    ///
    /// The reference must come from this Client's latest [`Self::list`] result.
    /// The returned value is a display copy: it carries no submission state and
    /// cannot be posted back.
    pub async fn form(
        &mut self,
        reference: &AssessmentRef,
    ) -> Result<EngineAssessmentFormView, Error> {
        self.inner.form(reference).await
    }

    /// Stores one filled-in questionnaire.
    ///
    /// The answers are applied to the questionnaire this runtime read, so the
    /// caller supplies scores and comments only — never a body, a route, or the
    /// transaction state the submission carries.
    ///
    /// This is a one-shot write: an unconfirmed outcome is reported as
    /// [`ErrorCode::OutcomeUnconfirmed`](crate::error::ErrorCode::OutcomeUnconfirmed)
    /// and is never replayed, and the same row cannot be submitted twice until
    /// a fresh list read replaces it.
    pub async fn submit(&mut self, answers: &EngineAssessmentAnswers) -> Result<(), Error> {
        self.inner.submit(answers).await
    }

    /// Reads historical completed teaching evaluations (`历史评估查询`).
    pub async fn history_evaluations(
        &mut self,
    ) -> Result<thukit_engine::assessment_read::HistoryEvaluationList, Error> {
        self.inner.history_evaluations().await
    }
}

/// Read-only e-invoice list and document reads.
///
/// The page is read live on every call and never served from a cached copy: a
/// retained page would present a superseded reimbursement state as the current
/// one.  A document reference only resolves against the list this client most
/// recently read.
pub struct InvoiceClient<'client> {
    inner: EngineInvoiceClient<'client>,
}

impl InvoiceClient<'_> {
    /// The one-based page range the service accepts through this client.
    pub const MAX_PAGE: u32 = EngineInvoiceClient::MAX_PAGE;

    /// The page size this client requests from the service.
    pub const PAGE_SIZE: u32 = EngineInvoiceClient::PAGE_SIZE;

    /// Reads one page of issued e-invoices.
    ///
    /// `page` is one-based and bounded by [`InvoiceClient::MAX_PAGE`]; a page
    /// outside that range is refused before any request.
    pub async fn list(&mut self, page: u32) -> Result<ReadResult<InvoicePage>, Error> {
        self.inner.list(page).await
    }

    /// Reads one page of issued e-invoices together with extended display metadata.
    pub async fn list_detailed(
        &mut self,
        page: u32,
    ) -> Result<
        ReadResult<(InvoicePage, Vec<thukit_engine::invoice_read::InvoiceExtendedDetails>)>,
        Error,
    > {
        self.inner.list_detailed(page).await
    }

    /// Reads one invoice's document.
    ///
    /// The reference must come from this client's most recent [`Self::list`]
    /// result; a reference from an earlier page or a dropped session does not
    /// resolve, and the service's own PDF bytes are returned only when the
    /// answer really was that document.
    pub async fn document(
        &mut self,
        reference: &InvoiceRef,
    ) -> Result<ReadResult<InvoiceDocument>, Error> {
        self.inner.document(reference).await
    }
}

/// Read-only bank payroll and graduate-income statements.
///
/// Both are money statements, so every amount is exact integer cents.  Each
/// statement is read live on every call and never served from a cached copy: a
/// retained statement would present a superseded disbursement as the current
/// one.
pub struct BankClient<'client> {
    inner: EngineBankClient<'client>,
}

impl BankClient<'_> {
    /// Reads one payroll ledger: the years the service offers this account,
    /// then every receipt those years hold.
    ///
    /// The two ledgers are two path families on one campus host, so each is
    /// read separately; one ledger never reports the other's receipts.
    pub async fn ledger(
        &mut self,
        ledger: BankLedger,
    ) -> Result<ReadResult<BankPaymentLedger>, Error> {
        self.inner.ledger(ledger).await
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
        self.inner.graduate_income(begin, end).await
    }

    /// Reads tuition payment information (`交费信息查询`).
    pub async fn tuition_payment_info(
        &mut self,
    ) -> Result<thukit_engine::bank_read::TuitionPaymentInfo, Error> {
        self.inner.tuition_payment_info().await
    }

    /// Reads bound bank account information (`银行账号查询`).
    pub async fn bank_account_info(
        &mut self,
    ) -> Result<thukit_engine::bank_read::BankAccountInfo, Error> {
        self.inner.bank_account_info().await
    }

    /// Reads dormitory fee records (`住宿费查询`).
    pub async fn dorm_fee_info(
        &mut self,
    ) -> Result<thukit_engine::bank_read::DormFeeInfo, Error> {
        self.inner.dorm_fee_info().await
    }

    /// Reads stipend and financial aid disbursement records (`奖助学金/酬金查询`).
    pub async fn stipend_aid_query(
        &mut self,
    ) -> Result<thukit_engine::bank_read::StipendAidInfo, Error> {
        self.inner.stipend_aid_query().await
    }

    /// Reads graduate income summary (`研究生收入汇总`).
    pub async fn graduate_income_summary(
        &mut self,
    ) -> Result<thukit_engine::bank_read::GraduateIncomeSummary, Error> {
        self.inner.graduate_income_summary().await
    }

    /// Reads medical insurance enrollment and reimbursement info (`医保信息查询`).
    pub async fn medical_insurance_info(
        &mut self,
    ) -> Result<thukit_engine::bank_read::MedicalInsuranceInfo, Error> {
        self.inner.medical_insurance_info().await
    }

    /// Reads comprehensive finance portal summary (`财务信息综合查询`).
    pub async fn finance_comprehensive_summary(
        &mut self,
    ) -> Result<thukit_engine::bank_read::FinanceComprehensiveSummary, Error> {
        self.inner.finance_comprehensive_summary().await
    }
}

/// Sports-venue resources, reservation records, and the venue's own state
/// changes.
///
/// Both reads go live on every call and are never served from a cached copy: a
/// venue's availability changes minute by minute and a reservation list is a
/// booking state, so a retained copy would present a taken court as free or a
/// cancelled booking as live.
///
/// The writes are the venue's own three: an order, a withdrawal, and the order
/// form's image challenge.  Each of them is dispatched exactly once and an
/// outcome the venue did not confirm is reported as `outcome_unconfirmed` and
/// never replayed — a venue state change whose answer was lost may already be in
/// effect.  The payment chain that follows an order is deliberately not
/// reachable: see `thukit_engine::sports_write`'s boundary constants.
pub struct SportsClient<'client> {
    inner: EngineSportsClient<'client>,
}

impl SportsClient<'_> {
    /// Reads one venue's limits, configured phone number, and slot list for one
    /// `YYYY-MM-DD` date.
    ///
    /// `gym_id` and `item_id` must be digit strings and `date` a real calendar
    /// day; a value that is not is refused before any request, so caller text
    /// never becomes a service-side filter.
    ///
    /// This read is also what makes an order possible: every slot the venue
    /// offers for online booking comes back with a `selector`, and only that
    /// handle can name the slot to [`Self::make_order`].  Any newer read of the
    /// venue replaces the whole set.
    pub async fn resources(
        &mut self,
        gym_id: &str,
        item_id: &str,
        date: &str,
    ) -> Result<ReadResult<SportsResources>, Error> {
        self.inner.resources(gym_id, item_id, date).await
    }

    /// Reads the account's unpaid reservations followed by its paid ones.
    ///
    /// This read is what makes a withdrawal possible: every row the venue still
    /// lets this account cancel comes back with a `selector`, and only that
    /// handle can name the reservation to [`Self::unsubscribe`].
    pub async fn records(&mut self) -> Result<ReadResult<Vec<SportsReservationRecord>>, Error> {
        self.inner.records().await
    }

    /// Reads the booking form's own image challenge.
    ///
    /// This is a read on the already-proved venue session and may be repeated: a
    /// person whose first image was unreadable asks for another.  The bytes are
    /// the venue's own rendering and the content type is verified in Rust to be
    /// a bounded raster image, so a login page or an error document answered
    /// with HTTP 200 is an error rather than an image.
    pub async fn captcha(&mut self) -> Result<SportsCaptcha, Error> {
        self.inner.captcha().await
    }

    /// Places one order for a slot from this client's latest [`Self::resources`]
    /// read.
    ///
    /// `selector` must be a `SportsResource::selector()` of that read; the
    /// venue's own `res_hash`, the venue and item identifiers, the date and the
    /// cost all come from the same read, so nothing a caller supplies reaches
    /// the venue as an identifier.  The contact number is the one the venue
    /// itself reported for this account.
    ///
    /// `captcha` is a person's own transcription of [`Self::captcha`]'s image.
    /// Nothing here invents, guesses, re-reads or retries one.
    ///
    /// The order is dispatched **exactly once**.  An answer the venue worded as
    /// a refusal is a definite "nothing was booked"; an answer that could not be
    /// read, or a request that left without one, is `outcome_unconfirmed` and
    /// must never be resolved by calling this again — re-read [`Self::records`]
    /// to learn what the account now holds.
    pub async fn make_order(&mut self, selector: &str, captcha: &str) -> Result<(), Error> {
        self.inner.make_order(selector, captcha).await
    }

    /// Withdraws one reservation from this client's latest [`Self::records`]
    /// read.
    ///
    /// `selector` must be a `SportsReservationRecord::selector()` of that read.
    /// The withdrawal is dispatched exactly once; no client has ever observed
    /// this route's refusal wording, so a readable answer that is not
    /// affirmative is reported as `outcome_unconfirmed` rather than as a
    /// refusal, and an unconfirmed outcome is never replayed.
    pub async fn unsubscribe(&mut self, selector: &str) -> Result<(), Error> {
        self.inner.unsubscribe(selector).await
    }

    /// Updates the account's registered sports-venue contact phone number.
    ///
    /// The phone number must be a valid mainland China mobile number. Because
    /// the legacy sports backend discards the response body on this route, a
    /// non-login response is reported as `outcome_unconfirmed` and is never
    /// automatically replayed.
    pub async fn update_phone(&mut self, phone: &str) -> Result<(), Error> {
        self.inner.update_phone(phone).await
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
    ) -> Result<Vec<thukit_engine::sports_read::VenuePeriodSlot>, Error> {
        self.inner
            .read_venue_period_availability(
                scene_uuid, site_uuid, site_type, start_date, end_date, start_time, end_time,
            )
            .await
    }

    /// Reads sports-venue v2 personal credit-score records
    /// (`/api/user/getUserCredit`).
    pub async fn read_venue_user_credit(
        &mut self,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<thukit_engine::sports_read::VenueCreditRecord>, Error> {
        self.inner.read_venue_user_credit(page_num, page_size).await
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
    ) -> Result<Vec<thukit_engine::sports_read::VenueHistoryRecord>, Error> {
        self.inner
            .read_venue_history_records(year, start_date, end_date, page_num, page_size)
            .await
    }

    /// Submits a one-shot sports-venue v2 reservation
    /// (`POST /api/reserve/addReserve`).
    pub async fn venue_add_reserve(
        &mut self,
        req: &thukit_engine::sports_write::VenueAddReserveRequest,
    ) -> Result<thukit_engine::sports_write::VenueAddReserveReceipt, Error> {
        self.inner.venue_add_reserve(req).await
    }

    /// Cancels a sports-venue v2 reservation
    /// (`POST /api/reserve/cancelReserve`).
    pub async fn venue_cancel_reserve(
        &mut self,
        resv_uuid: &str,
    ) -> Result<thukit_engine::sports_write::VenueCancelReserveReceipt, Error> {
        self.inner.venue_cancel_reserve(resv_uuid).await
    }
}

/// Read-only course-reserve textbook catalogue.
///
/// Both reads go live on every call and are never served from a cached copy: a
/// holding can change between requests, so a retained catalogue would present a
/// withdrawn book as available. A book reference only resolves against the
/// search this client most recently completed.
pub struct ReservesClient<'client> {
    inner: EngineReservesClient<'client>,
}

impl ReservesClient<'_> {
    /// The highest one-based page the service accepts through this client.
    pub const MAX_PAGE: u32 = EngineReservesClient::MAX_PAGE;

    /// Searches the reserve catalogue by book name.
    ///
    /// The name is escaped with the service's own `%uXXXX` convention inside
    /// the engine, so caller text never arrives as a raw query value; a name
    /// that cannot be represented is refused before any request.
    pub async fn search(
        &mut self,
        book_name: &str,
        page: u32,
    ) -> Result<ReadResult<ReservesSearch>, Error> {
        self.inner.search(book_name, page).await
    }

    /// Reads one book's bibliographic detail and chapter list.
    ///
    /// The reference must come from the search this client most recently
    /// completed; one from an earlier search or another client does not resolve.
    pub async fn detail(
        &mut self,
        reference: &ReservesRef,
    ) -> Result<ReadResult<ReservesBookDetail>, Error> {
        self.inner.detail(reference).await
    }
}

/// Read-only CAB study-room catalogue and the account's own reservations.
///
/// Both reads go live on every call and are never served from a cached copy: a
/// room can be withdrawn or reopened between requests, so a retained catalogue
/// would present an unusable room as reservable.
///
/// This API is read-only by construction. The application's own campus login is
/// deliberately not implemented — the reference derives the application id it
/// would submit from a response — so an expired session is reported as an
/// authentication failure rather than answered with an empty catalogue.
pub struct LibraryRoomClient<'client> {
    inner: EngineLibraryRoomClient<'client>,
}

impl LibraryRoomClient<'_> {
    /// The widest reservation window this client will read, in days.
    pub const MAX_WINDOW_DAYS: i64 = EngineLibraryRoomClient::MAX_WINDOW_DAYS;

    /// Reads the reservable study-room catalogue.
    ///
    /// An empty catalogue is only ever the service's own answer that nothing is
    /// currently reservable; a response that did not carry the service's
    /// envelope is an error instead.
    pub async fn catalog(&mut self) -> Result<ReadResult<LibraryRoomCatalog>, Error> {
        self.inner.catalog().await
    }

    /// Reads the account's own reservations for one bounded window.
    ///
    /// `begin` and `end` are `YYYY-MM-DD`. Both are validated inside Rust before
    /// any request, so a reversed, malformed, or window wider than
    /// [Self::MAX_WINDOW_DAYS] is refused as invalid input without costing a
    /// handoff.
    pub async fn records(
        &mut self,
        begin: &str,
        end: &str,
    ) -> Result<ReadResult<Vec<LibraryRoomRecord>>, Error> {
        self.inner.records(begin, end).await
    }

    /// Submits a one-shot CAB study-room reservation (`POST /ic-web/reserve`).
    pub async fn book_room(
        &mut self,
        request: &thukit_engine::library_room_write::LibraryRoomBookRequest,
    ) -> Result<thukit_engine::library_room_write::LibraryRoomBookReceipt, Error> {
        self.inner.book_room(request).await
    }

    /// Cancels an existing CAB study-room reservation
    /// (`POST /ic-web/reserve/delete`).
    pub async fn cancel_room_reservation(
        &mut self,
        request: &thukit_engine::library_room_write::LibraryRoomCancelRequest,
    ) -> Result<thukit_engine::library_room_write::LibraryRoomCancelReceipt, Error> {
        self.inner.cancel_room_reservation(request).await
    }
}

/// One course result looked up by course number.
///
/// The lookup is read live on every call and never served from a cached copy:
/// a grade can be revised by the registrar at any time, so a retained value
/// would present a superseded result as current.
///
/// The account's own student id, which the service's query also needs, is
/// derived inside Rust from the proven identity; it is never an argument, a
/// result field, or a log field.
pub struct CourseScoreClient<'client> {
    inner: EngineCourseScoreClient<'client>,
}

impl CourseScoreClient<'_> {
    /// Looks up one course result by the caller's course number.
    ///
    /// The course number is validated before any request, so a value this
    /// client will not send is reported as invalid input rather than becoming a
    /// service-side query.
    pub async fn lookup(&mut self, course_id: &str) -> Result<ReadResult<CourseScore>, Error> {
        self.inner.lookup(course_id).await
    }
}

/// Published school-calendar images and Learn term dates.
pub struct CalendarClient<'client> {
    inner: EngineCalendarClient<'client>,
}

impl CalendarClient<'_> {
    /// Reads the current and following terms from the authenticated Learn
    /// service, with live-source metadata.
    pub async fn learn_terms(&mut self) -> Result<ReadResult<LearnTermCalendar>, Error> {
        self.inner.learn_terms().await
    }

    /// Reads a selected published school calendar image through Rust HTTP.
    pub async fn school_calendar(
        &mut self,
        query: SchoolCalendarQuery,
    ) -> Result<ReadResult<SchoolCalendarImage>, Error> {
        self.inner.school_calendar(query).await
    }
}

impl RegistrarClient<'_> {
    /// Reads the complete verified schedule for the Runtime-selected semester.
    pub async fn semester_schedule(&mut self) -> Result<ReadResult<SemesterSchedule>, Error> {
        self.inner.semester_schedule().await
    }

    /// Reads the verified grade report for the authenticated academic stage.
    pub async fn grades(&mut self) -> Result<ReadResult<GradeReport>, Error> {
        self.inner.grades().await
    }

    /// Reads the complete exam report from the verified stage-specific source.
    pub async fn exams(&mut self) -> Result<ReadResult<ExamReport>, Error> {
        self.inner.exams().await
    }

    /// Reads undergraduate per-course examination records for a specific
    /// course code, course sequence, and term (`YYYY-YYYY-P`).
    pub async fn fetch_exam_course(
        &mut self,
        course_code: &str,
        course_sequence: &str,
        term: &str,
    ) -> Result<ReadResult<ExamReport>, Error> {
        self.inner
            .fetch_exam_course(course_code, course_sequence, term)
            .await
    }
}

impl LibraryClient<'_> {
    /// Reads the root library directory and its cache metadata.
    pub async fn directory(&mut self) -> Result<ReadResult<LibraryDirectory>, Error> {
        self.inner.directory().await
    }

    /// Reads floors for a library returned by this Client's latest directory.
    pub async fn floors(
        &mut self,
        library: &LibraryRef,
    ) -> Result<ReadResult<LibraryFloors>, Error> {
        self.inner.floors(library).await
    }

    /// Reads sections for today or tomorrow from a returned floor.
    pub async fn sections(
        &mut self,
        floor: &FloorRef,
        day: LibraryDay,
    ) -> Result<ReadResult<LibrarySections>, Error> {
        self.inner.sections(floor, day).await
    }

    /// Reads opening windows for a returned section and its selected date.
    pub async fn time_windows(
        &mut self,
        section: &SectionRef,
    ) -> Result<ReadResult<LibraryTimeWindows>, Error> {
        self.inner.time_windows(section).await
    }

    /// Reads live seat availability for one returned time-window reference.
    pub async fn seats(
        &mut self,
        window: &SeatWindowRef,
    ) -> Result<ReadResult<LibraryAvailability>, Error> {
        self.inner.seats(window).await
    }

    /// Reads socket state for the seats returned by [`Self::seats`].
    pub async fn sockets(
        &mut self,
        availability: &LibraryAvailability,
    ) -> Result<ReadResult<LibrarySocketAvailability>, Error> {
        self.inner.sockets(availability).await
    }

    /// Reads the account's own reservation list.
    ///
    /// This read is what makes a cancellation possible: every row the service
    /// still lets this account cancel is returned with a reference scoped to
    /// this client and this read. The service's own cancellation identifier
    /// never leaves Rust.
    pub async fn reservations(&mut self) -> Result<ReadResult<LibraryReservations>, Error> {
        self.inner.reservations().await
    }

    /// Reserves one seat of a window returned by [`Self::time_windows`].
    ///
    /// The seat must be one of this client's latest [`Self::seats`] result for
    /// the same section. Both the seat and the opening window are re-checked
    /// against the Runtime's own inventory before the request is built, so a
    /// stale or foreign selection is refused rather than sent.
    ///
    /// This is a single dispatch. An outcome the service does not confirm is
    /// reported as `outcome_unconfirmed` and is never retried here or by the
    /// service layer, so the caller must re-read [`Self::reservations`] to learn
    /// what the account now holds.
    pub async fn reserve(&mut self, window: &SeatWindowRef, seat: &SeatRef) -> Result<(), Error> {
        self.inner.reserve(window, seat).await
    }

    /// Cancels one reservation returned by [`Self::reservations`].
    ///
    /// A reference from another client or from an earlier reservation read is
    /// refused before any request. The cancellation is dispatched at most once
    /// and an unconfirmed outcome is never replayed.
    pub async fn cancel(&mut self, reference: &LibraryReservationRef) -> Result<(), Error> {
        self.inner.cancel(reference).await
    }

    /// Turns the power socket of one seat on or off.
    ///
    /// The seat must belong to one of this client's latest [`Self::seats`]
    /// results for the same section, which is re-checked against the Runtime's
    /// own inventory before the request is built.
    ///
    /// This route leaves the seat-inventory mapping: it is a JSON POST to the
    /// campus app origin and carries no library booking token. The write is
    /// dispatched at most once and an outcome the service does not confirm is
    /// reported as `outcome_unconfirmed` rather than replayed; the seat
    /// reference is deliberately not spent, so [`Self::sockets`] stays usable
    /// for re-reading the state this write changed.
    pub async fn set_socket_state(
        &mut self,
        availability: &LibraryAvailability,
        seat: &SeatRef,
        is_available: bool,
    ) -> Result<(), Error> {
        self.inner
            .set_socket_state(availability, seat, is_available)
            .await
    }
}

impl ClassroomsClient<'_> {
    /// Reads classroom buildings with their actual cache provenance.
    pub async fn buildings(&mut self) -> Result<ReadResult<ClassroomBuildings>, Error> {
        self.inner.buildings().await
    }

    /// Reads one building's weekly matrix using its returned reference.
    pub async fn availability(
        &mut self,
        building: &BuildingRef,
        week: ClassroomWeekSelection,
    ) -> Result<ReadResult<ClassroomAvailability>, Error> {
        self.inner.availability(building, week).await
    }

    /// Reads the authenticated user's classroom booking applications (`我的教室借用申请`).
    pub async fn my_applications(
        &mut self,
    ) -> Result<thukit_engine::classroom_read::ClassroomApplicationList, Error> {
        self.inner.my_applications().await
    }
}

impl LearnClient<'_> {
    /// Reads the current course directory with service-managed cache behavior.
    pub async fn courses(&mut self) -> Result<ReadResult<CourseCatalog>, Error> {
        self.inner.courses().await
    }

    /// Reads active and expired announcements for a course selected from this
    /// client's latest course directory.
    pub async fn announcements(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<CourseAnnouncements>, Error> {
        self.inner.announcements(course).await
    }

    /// Reads every student assignment bucket for a course selected from this
    /// client's latest `courses` result.
    pub async fn homework(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<HomeworkList>, Error> {
        self.inner.homework(course).await
    }

    /// Reads an assignment's detail using a reference from this client's
    /// latest homework list.
    pub async fn homework_detail(
        &mut self,
        reference: &HomeworkRef,
    ) -> Result<ReadResult<HomeworkDetail>, Error> {
        self.inner.homework_detail(reference).await
    }

    /// Reads the course's homework grade summary and itemized assignments
    /// (scores, grade levels, grader names, and teacher comments).
    pub async fn homework_grades(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<HomeworkGradeReport>, Error> {
        self.inner.homework_grades(course).await
    }

    /// Reads the bounded live file list for a course selected from this
    /// client's latest course directory. Partial coverage remains explicit.
    pub async fn files(&mut self, course: &CourseRef) -> Result<ReadResult<CourseFiles>, Error> {
        self.inner.files(course).await
    }

    /// Reads the verified category labels for a course. Category selectors are
    /// not exposed until a category-specific query is part of this API.
    pub async fn file_categories(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<CourseFileCategories>, Error> {
        self.inner.file_categories(course).await
    }

    /// Reads a course's live discussion list and reports any 200-item limit.
    pub async fn discussions(
        &mut self,
        course: &CourseRef,
    ) -> Result<ReadResult<CourseDiscussions>, Error> {
        self.inner.discussions(course).await
    }

    /// Saves a file selected from the latest file list to an explicit path.
    /// The Runtime revalidates the file and never overwrites an existing path.
    pub async fn save_file(
        &mut self,
        reference: &CourseFileRef,
        destination: impl AsRef<std::path::Path>,
    ) -> Result<SavedCourseFile, Error> {
        self.inner.save_file(reference, destination).await
    }

    /// Marks a Web Learning course announcement as read.
    pub async fn mark_announcement_read(
        &mut self,
        course_id: &str,
        announcement_id: &str,
    ) -> Result<thukit_engine::learn_write::LearnAnnouncementReadReceipt, Error> {
        self.inner
            .mark_announcement_read(course_id, announcement_id)
            .await
    }

    /// Favorites or unfavorites a Web Learning course announcement.
    pub async fn set_announcement_favorite(
        &mut self,
        announcement_id: &str,
        favorited: bool,
    ) -> Result<bool, Error> {
        self.inner
            .set_announcement_favorite(announcement_id, favorited)
            .await
    }

    /// Creates a new discussion topic in a Web Learning course.
    pub async fn create_discussion_post(
        &mut self,
        post: &thukit_engine::learn_write::LearnCreateDiscussionRequest,
    ) -> Result<thukit_engine::learn_write::LearnWriteReceipt, Error> {
        self.inner.create_discussion_post(post).await
    }

    /// Replies to an existing Web Learning course discussion topic.
    pub async fn reply_discussion(
        &mut self,
        reply: &thukit_engine::learn_write::LearnReplyDiscussionRequest,
    ) -> Result<thukit_engine::learn_write::LearnWriteReceipt, Error> {
        self.inner.reply_discussion(reply).await
    }

    /// Submits a student homework assignment (text and/or file attachment) to
    /// Web Learning (`learn.tsinghua.edu.cn`).
    ///
    /// **Note:** Homework submission is a one-shot, non-idempotent write against
    /// the course assignment endpoint and is never retried automatically.
    pub async fn submit_homework(
        &mut self,
        submission: &thukit_engine::learn_write::LearnHomeworkSubmission,
    ) -> Result<thukit_engine::learn_write::LearnWriteReceipt, Error> {
        self.inner.submit_homework(submission).await
    }

    /// Exports structured Web Learning events to an RFC 5545 `.ics` calendar string.
    pub fn build_learn_ics_calendar(
        &self,
        calendar_name: impl Into<String>,
        events: Vec<thukit_engine::api::extra_services::LearnIcsEventInputDto>,
    ) -> Result<String, Error> {
        self.inner.build_learn_ics_calendar(calendar_name, events)
    }
}

impl NewsClient<'_> {
    /// Reads the current source and channel choices from INFO. Its metadata
    /// marks the channel directory partial when INFO only provides recent
    /// candidates.
    pub async fn catalog(&mut self) -> Result<ReadResult<NewsCatalog>, Error> {
        self.inner.catalog().await
    }

    /// Reads this Identity account's current INFO subscription rules.
    pub async fn subscriptions(&mut self) -> Result<ReadResult<NewsSubscriptions>, Error> {
        self.inner.subscriptions().await
    }

    /// Reads one page for a subscription selected from this client's latest
    /// `subscriptions` result. Each page is a separate live read.
    pub async fn subscription_articles(
        &mut self,
        reference: &NewsSubscriptionRef,
        page: u32,
    ) -> Result<ReadResult<NewsPage>, Error> {
        self.inner.subscription_articles(reference, page).await
    }

    /// Reads the complete bounded set of current-account favorite articles.
    pub async fn favorites(&mut self) -> Result<ReadResult<NewsFavorites>, Error> {
        self.inner.favorites().await
    }

    /// Reads one validated list or search page and preserves its provenance.
    pub async fn articles(
        &mut self,
        query: NewsQuery,
        policy: crate::read::ReadPolicy,
    ) -> Result<ReadResult<NewsPage>, Error> {
        self.inner.articles(query, policy).await
    }

    /// Reads article detail using a reference from this client's current
    /// news result. Foreign and expired references are rejected before I/O.
    pub async fn article(
        &mut self,
        reference: &ArticleRef,
        policy: crate::read::ReadPolicy,
    ) -> Result<ReadResult<ArticleDetail>, Error> {
        self.inner.article(reference, policy).await
    }

    /// Adds one article from this client's current news result to the
    /// account's favorites.
    ///
    /// This is a single dispatch. An outcome the service does not confirm is
    /// reported as `outcome_unconfirmed` and is never retried here or by the
    /// service layer, so the caller must re-read `favorites` to learn what the
    /// account now holds.
    pub async fn add_favorite(&mut self, reference: &ArticleRef) -> Result<(), Error> {
        self.inner.add_favorite(reference).await
    }

    /// Removes one article from this client's current news result from the
    /// account's favorites.
    pub async fn remove_favorite(&mut self, reference: &ArticleRef) -> Result<(), Error> {
        self.inner.remove_favorite(reference).await
    }

    /// Adds one subscription rule naming a channel, a source, or both, each
    /// chosen from this client's latest catalog read.
    pub async fn add_subscription(
        &mut self,
        channel: Option<&NewsChannelRef>,
        source: Option<&NewsSourceRef>,
        keyword: Option<&str>,
    ) -> Result<(), Error> {
        self.inner.add_subscription(channel, source, keyword).await
    }

    /// Removes one subscription rule from this client's latest subscription
    /// result.
    pub async fn remove_subscription(
        &mut self,
        reference: &NewsSubscriptionRef,
    ) -> Result<(), Error> {
        self.inner.remove_subscription(reference).await
    }
}

/// SelfService operations bound to the separate SelfService account.
pub struct SelfServiceClient<'client> {
    inner: EngineSelfServiceClient<'client>,
}

impl SelfServiceClient<'_> {
    /// Reads the SelfService account summary.
    pub async fn account(&mut self) -> Result<ReadResult<AccountProfile>, Error> {
        self.inner.account().await
    }

    /// Reads the complete currently online-device list.
    pub async fn online_devices(&mut self) -> Result<ReadResult<Vec<OnlineDevice>>, Error> {
        self.inner.online_devices().await
    }

    /// Explicitly disconnects a device selected from this client's latest
    /// `online_devices` result. References from another client or an older
    /// list snapshot are rejected before the service request.
    pub async fn disconnect_device(&mut self, reference: &DeviceRef) -> Result<(), Error> {
        self.inner.disconnect_device(reference).await
    }

    /// Reads usage and balance values supplied by the service.
    pub async fn usage(&mut self) -> Result<ReadResult<UsageBalance>, Error> {
        self.inner.usage().await
    }
}

/// Read-only local campus-network observations.
pub struct NetworkClient<'client> {
    inner: EngineNetworkClient<'client>,
}

impl NetworkClient<'_> {
    /// Borrows local, Client-lifetime profile management and form preparation.
    pub fn profiles(&mut self) -> NetworkProfilesClient<'_> {
        NetworkProfilesClient {
            inner: self.inner.profiles(),
        }
    }

    /// Reads TUNet registration status for the current local IPv4 address.
    /// This does not prove general Internet reachability, identify Tsinghua
    /// Secure, or create an Auth account.
    pub async fn observe_portal_status(
        &mut self,
    ) -> Result<crate::network::PortalObservation, Error> {
        self.inner.observe_portal_status().await
    }

    /// Explicitly connects a saved Portal profile. A per-attempt password
    /// override is never saved; when omitted, Rust uses only a password that
    /// the user previously opted to store with this profile. Profiles for
    /// system-managed Wi-Fi/EAP return `Unsupported`.
    pub async fn connect_portal_profile(
        &mut self,
        prepared: &PreparedNetworkInput,
        password_override: Option<String>,
    ) -> Result<PortalConnectionResult, Error> {
        self.inner
            .connect_portal_profile(prepared, password_override)
            .await
    }

    /// Explicitly disconnects a Portal target verified by this process.
    /// The target is one-shot and is not restored after Client disposal.
    pub async fn disconnect_portal(&mut self) -> Result<PortalConnectionResult, Error> {
        self.inner.disconnect_portal().await
    }
}

/// Local profile storage and non-secret form preparation.
pub struct NetworkProfilesClient<'client> {
    inner: EngineNetworkProfilesClient<'client>,
}

impl NetworkProfilesClient<'_> {
    /// Lists this Client's local profiles in stable order.
    pub fn list(&self) -> Vec<NetworkProfileSummary> {
        self.inner.list()
    }

    /// Adds a profile to this Client's Rust-owned local profile store.
    pub fn save(&mut self, input: NetworkProfileInput) -> Result<NetworkProfileSummary, Error> {
        self.inner.save(input)
    }

    /// Updates a profile and invalidates older prepared form values.
    pub fn update(
        &mut self,
        id: NetworkProfileId,
        input: NetworkProfileInput,
    ) -> Result<NetworkProfileSummary, Error> {
        self.inner.update(id, input)
    }

    /// Prepares non-secret form fields while keeping a saved password inside
    /// Rust.
    pub fn prepare_fill(&self, id: NetworkProfileId) -> Result<PreparedNetworkInput, Error> {
        self.inner.prepare_fill(id)
    }

    /// Returns the saved password for a current prepared profile. The caller
    /// must explicitly call `expose_for_form` when the user requests filling.
    pub fn password_for_fill(
        &self,
        prepared: &PreparedNetworkInput,
    ) -> Result<Option<NetworkProfilePassword>, Error> {
        self.inner.password_for_fill(prepared)
    }

    /// Reports whether a prepared form still matches the current profile.
    pub fn is_current(&self, prepared: &PreparedNetworkInput) -> bool {
        self.inner.is_current(prepared)
    }

    /// Deletes a local profile. It does not change either Auth account or the
    /// current network connection.
    pub fn delete(&mut self, id: NetworkProfileId) -> Result<bool, Error> {
        self.inner.delete(id)
    }
}

/// INFO Portal workbench, campus events, portal apps, department guide,
/// news enhancements, and graduate `zhjw` read-only facade.
pub struct InfoPortalClient<'a> {
    inner: EngineInfoPortalClient<'a>,
}

impl InfoPortalClient<'_> {
    /// Loads the aggregated INFO workbench snapshot.
    pub async fn workbench_summary(
        &mut self,
    ) -> Result<crate::info_workbench::InfoWorkbenchSummary, Error> {
        self.inner.workbench_summary().await
    }

    /// Loads one page of INFO portal messages (`read_only_flag == false` for unread).
    pub async fn portal_messages(
        &mut self,
        read_only_flag: bool,
        page: u32,
    ) -> Result<crate::info_workbench::InfoPortalMessagePage, Error> {
        self.inner.portal_messages(read_only_flag, page).await
    }

    /// Loads one INFO portal message detail page.
    pub async fn portal_message_detail(
        &mut self,
        msg_id: &str,
    ) -> Result<crate::info_workbench::InfoPortalMessageDetail, Error> {
        self.inner.portal_message_detail(msg_id).await
    }

    /// Marks one INFO portal message as read.
    pub async fn mark_portal_message_read(&mut self, msg_id: &str) -> Result<(), Error> {
        self.inner.mark_portal_message_read(msg_id).await
    }

    /// Loads frequent and favorite INFO workbench apps.
    pub async fn workbench_apps(
        &mut self,
    ) -> Result<
        (
            Vec<crate::info_workbench::InfoWorkbenchApp>,
            Vec<crate::info_workbench::InfoWorkbenchApp>,
        ),
        Error,
    > {
        self.inner.workbench_apps().await
    }

    /// Loads INFO portal login audit log entries.
    pub async fn login_logs(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoLoginLogEntry>, Error> {
        self.inner.login_logs().await
    }

    /// Loads paginated campus events optionally filtered by category and department.
    pub async fn events(
        &mut self,
        category: Option<&str>,
        department: Option<&str>,
        page: u32,
    ) -> Result<crate::info_events::InfoEventPage, Error> {
        self.inner.events(category, department, page).await
    }

    /// Searches campus events via the Elasticsearch-backed endpoint.
    pub async fn search_events(
        &mut self,
        keyword: &str,
        scope: &str,
        page: u32,
    ) -> Result<crate::info_events::InfoEventPage, Error> {
        self.inner.search_events(keyword, scope, page).await
    }

    /// Loads campus event category and publishing department filter options.
    pub async fn event_filters(
        &mut self,
    ) -> Result<
        (
            Vec<crate::info_events::InfoEventCategoryOption>,
            Vec<crate::info_events::InfoEventDepartmentOption>,
        ),
        Error,
    > {
        self.inner.event_filters().await
    }

    /// Loads full parsed details for one campus event.
    pub async fn event_detail(
        &mut self,
        event_id: &str,
    ) -> Result<crate::info_events::InfoEventDetail, Error> {
        self.inner.event_detail(event_id).await
    }

    /// Loads paginated favorited campus events (`past == false` for upcoming).
    pub async fn favorite_events(
        &mut self,
        past: bool,
        page: u32,
    ) -> Result<crate::info_events::InfoEventPage, Error> {
        self.inner.favorite_events(past, page).await
    }

    /// Adds or removes a campus event favorite.
    pub async fn set_event_favorite(&mut self, event_id: &str, favorited: bool) -> Result<(), Error> {
        self.inner.set_event_favorite(event_id, favorited).await
    }

    /// Exports a campus event item to RFC 5545 `.ics` calendar text.
    pub fn export_event_ics(&self, event: &crate::info_events::InfoEventItem) -> String {
        self.inner.export_event_ics(event)
    }

    /// Loads portal app category and department filter options.
    pub async fn portal_app_filters(
        &mut self,
    ) -> Result<crate::info_portal_apps::PortalAppFilters, Error> {
        self.inner.portal_app_filters().await
    }

    /// Loads all grouped student portal apps.
    pub async fn portal_apps_all(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryGroup>, Error> {
        self.inner.portal_apps_all().await
    }

    /// Searches portal apps by keyword.
    pub async fn search_portal_apps(
        &mut self,
        keyword: &str,
        page: u32,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.inner.search_portal_apps(keyword, page).await
    }

    /// Adds or removes a portal app favorite.
    pub async fn set_portal_app_favorite(
        &mut self,
        yyfw_id: &str,
        favorited: bool,
    ) -> Result<(), Error> {
        self.inner.set_portal_app_favorite(yyfw_id, favorited).await
    }

    /// Loads portal search suggestions and optional tag autocomplete.
    pub async fn search_suggestions(
        &mut self,
        query: Option<&str>,
    ) -> Result<crate::info_portal_apps::PortalSearchSuggestions, Error> {
        self.inner.search_suggestions(query).await
    }

    /// Loads department service guide units (`xjgfwcx`).
    pub async fn department_guide_units(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::DepartmentGuideUnit>, Error> {
        self.inner.department_guide_units().await
    }

    /// Loads department phonebook entries for a given unit code (`dwh`).
    pub async fn department_phonebook(
        &mut self,
        unit_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::DepartmentPhoneEntry>, Error> {
        self.inner.department_phonebook(unit_code).await
    }

    /// Loads campus news headline carousel items.
    pub async fn campus_headlines(
        &mut self,
    ) -> Result<Vec<crate::info_extras_read::CampusHeadlineItem>, Error> {
        self.inner.campus_headlines().await
    }

    /// Loads student news channels.
    pub async fn student_news_channels(
        &mut self,
    ) -> Result<Vec<crate::info_extras_read::InfoStudentNewsChannel>, Error> {
        self.inner.student_news_channels().await
    }

    /// Likes or unlikes an INFO news article.
    pub async fn set_news_like(&mut self, xxid: &str, liked: bool) -> Result<(), Error> {
        self.inner.set_news_like(xxid, liked).await
    }

    /// Loads the read-only graduate academic progress overview from `zhjw`.
    pub async fn graduate_progress_overview(
        &mut self,
    ) -> Result<crate::info_extras_read::GraduateProgressOverview, Error> {
        self.inner.graduate_progress_overview().await
    }

    /// Loads graduate self-print applications (`"transcript"` or `"enrollment"`).
    pub async fn self_print_applications(
        &mut self,
        kind: &str,
    ) -> Result<Vec<crate::info_extras_read::SelfPrintApplication>, Error> {
        self.inner.self_print_applications(kind).await
    }

    /// Loads the expanded pending todos list (`/b/info/gxfw_fg/common/todo/xtList/more`).
    pub async fn workbench_todos_more(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchTodoGroup>, Error> {
        self.inner.workbench_todos_more().await
    }

    /// Loads one page of completed todos (`/b/info/gxfw_fg/common/todo/pageList?status=1`).
    pub async fn workbench_todos_done(
        &mut self,
        page: u32,
    ) -> Result<crate::info_workbench::InfoWorkbenchDonePage, Error> {
        self.inner.workbench_todos_done(page).await
    }

    /// Loads the user's favorite departments (`/b/info/gxfw_fg/common/queryFavoriteDepInfo`).
    pub async fn workbench_favorite_departments(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoFavoriteDepartment>, Error> {
        self.inner.workbench_favorite_departments().await
    }

    /// Clears the server-side INFO workbench todo cache.
    pub async fn clear_workbench_todo_cache(&mut self) -> Result<(), Error> {
        self.inner.clear_workbench_todo_cache().await
    }

    /// Updates the display order of favorited workbench apps (`scids`).
    pub async fn update_workbench_favorite_sort(&mut self, scids: &[&str]) -> Result<(), Error> {
        self.inner.update_workbench_favorite_sort(scids).await
    }

    /// Loads monthly calendar day counts/dots (`/b/hdrc_fg/index/month/calendar`).
    pub async fn events_month_calendar(
        &mut self,
        year: u32,
        month: u32,
    ) -> Result<Vec<crate::info_events::InfoEventMonthDay>, Error> {
        self.inner.events_month_calendar(year, month).await
    }

    /// Loads campus events scheduled on a specific day (`YYYY-MM-DD`, `/b/hdrc_fg/index/day`).
    pub async fn events_day(
        &mut self,
        date: &str,
    ) -> Result<Vec<crate::info_events::InfoEventItem>, Error> {
        self.inner.events_day(date).await
    }

    /// Loads paginated subscribed campus events (upcoming when `past == false`, past when `true`).
    pub async fn subscribed_events(
        &mut self,
        past: bool,
        page: u32,
    ) -> Result<crate::info_events::InfoEventPage, Error> {
        self.inner.subscribed_events(past, page).await
    }

    /// Loads saved campus-event subscription rules (`HDRC`).
    pub async fn event_subscription_rules(
        &mut self,
    ) -> Result<Vec<crate::info_events::InfoEventSubscriptionRule>, Error> {
        self.inner.event_subscription_rules().await
    }

    /// Adds a campus-event subscription rule (`HDRC`).
    pub async fn add_event_subscription(
        &mut self,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<crate::info_events::InfoEventWriteResult, Error> {
        self.inner
            .add_event_subscription(category_code, department_code, keyword)
            .await
    }

    /// Deletes a campus-event subscription rule (`HDRC`).
    pub async fn delete_event_subscription(&mut self, rule_id: &str) -> Result<(), Error> {
        self.inner.delete_event_subscription(rule_id).await
    }

    /// Likes or unlikes a campus event (`HDRC`).
    pub async fn set_event_like(&mut self, event_id: &str, liked: bool) -> Result<(), Error> {
        self.inner.set_event_like(event_id, liked).await
    }

    /// Loads filtered and paginated portal apps (`getAppList`).
    pub async fn portal_apps(
        &mut self,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.inner
            .portal_apps(category_code, department_code, keyword, page, page_size)
            .await
    }

    /// Loads recommended/suggested portal apps (`getSuggestAppList`).
    pub async fn portal_suggested_apps(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.inner.portal_suggested_apps().await
    }

    /// Loads the current user's favorited portal app IDs (`querySelfFocuseAppList`).
    pub async fn portal_self_favorite_app_ids(&mut self) -> Result<Vec<String>, Error> {
        self.inner.portal_self_favorite_app_ids().await
    }

    /// Likes or unlikes a portal app (`YYFW`).
    pub async fn set_portal_app_like(
        &mut self,
        yyfw_id: &str,
        liked: bool,
    ) -> Result<(), Error> {
        self.inner.set_portal_app_like(yyfw_id, liked).await
    }

    /// Loads aggregated unified search tab totals (`getTypeSumSize`).
    pub async fn unified_search_counts(
        &mut self,
        keyword: &str,
    ) -> Result<crate::info_portal_apps::PortalUnifiedSearchCounts, Error> {
        self.inner.unified_search_counts(keyword).await
    }

    /// Searches across both campus news and campus events (`getXnzxAndHdrcPageList`).
    pub async fn unified_search(
        &mut self,
        keyword: &str,
        page: u32,
        page_size: u32,
    ) -> Result<crate::info_portal_apps::PortalUnifiedSearchPage, Error> {
        self.inner.unified_search(keyword, page, page_size).await
    }

    /// Loads department service guide items for a unit code (`xjgfwcx/index/right`).
    pub async fn department_service_items(
        &mut self,
        unit_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::DepartmentServiceItem>, Error> {
        self.inner.department_service_items(unit_code).await
    }

    /// Searches department service guide items by keyword (`xjgfwcx/index/query_sx`).
    pub async fn search_department_service_items(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<crate::info_portal_apps::DepartmentServiceItem>, Error> {
        self.inner.search_department_service_items(keyword).await
    }

    /// Loads home news section items (including pinned `zdList`) from `xnzx/getindex`.
    pub async fn home_news(
        &mut self,
        channel_id: &str,
    ) -> Result<Vec<crate::info_extras_read::InfoHomeNewsItem>, Error> {
        self.inner.home_news(channel_id).await
    }

    /// Checks whether the authenticated user has liked an INFO news article.
    pub async fn news_is_like(&mut self, xxid: &str) -> Result<bool, Error> {
        self.inner.news_is_like(xxid).await
    }

    /// Downloads a general INFO news attachment (`/f/wj/openNewWindow?fileId={wjid}`).
    pub async fn download_news_attachment(
        &mut self,
        file_id: &str,
    ) -> Result<crate::info_extras_read::InfoDownloadedFile, Error> {
        self.inner.download_news_attachment(file_id).await
    }

    /// Downloads a free graduate electronic transcript PDF from `zhjw`.
    pub async fn download_self_print_transcript_pdf(
        &mut self,
        sqid: &str,
    ) -> Result<Vec<u8>, Error> {
        self.inner.download_self_print_transcript_pdf(sqid).await
    }

    /// Loads and parses the graduate English transcript from `zhjw`.
    pub async fn graduate_english_transcript(
        &mut self,
    ) -> Result<crate::info_portal::RegistrarGradeReport, Error> {
        self.inner.graduate_english_transcript().await
    }

    /// Loads the authenticated user's INFO portal profile (`grjbxx`).
    pub async fn user_profile(
        &mut self,
    ) -> Result<crate::info_portal::InfoUserProfile, Error> {
        self.inner.user_profile().await
    }

    /// Resolves a portal app `yyfwid` or `roamingToApp?yyfwid=...` link into a
    /// fresh WebVPN-mapped target URL via `onlineAppRedirect` for WebView handoff.
    pub async fn resolve_app_redirect_url(
        &mut self,
        yyfw_id_or_roaming_url: &str,
    ) -> Result<String, Error> {
        self.inner
            .resolve_app_redirect_url(yyfw_id_or_roaming_url)
            .await
    }

    /// Loads aggregate counts from 师生综合服务大厅 (`queryServiceCount`).
    pub async fn service_hall_count(
        &mut self,
    ) -> Result<crate::info_service_hall::InfoServiceHallCount, Error> {
        self.inner.service_hall_count().await
    }

    /// Loads a paginated & filtered service list from 师生综合服务大厅 (`queryServiceList`).
    pub async fn service_hall_list(
        &mut self,
        query: &crate::info_service_hall::InfoServiceHallQuery,
    ) -> Result<crate::info_service_hall::InfoServiceHallPage, Error> {
        self.inner.service_hall_list(query).await
    }

    /// Loads filter code dictionaries from 师生综合服务大厅 (`queryServiceInitCode`).
    pub async fn service_hall_init_codes(
        &mut self,
    ) -> Result<crate::info_service_hall::InfoServiceHallInitCodes, Error> {
        self.inner.service_hall_init_codes().await
    }

    /// Loads common service items from 师生综合服务大厅 (`queryCommonServiceList`).
    pub async fn service_hall_common_list(
        &mut self,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceHallItem>, Error> {
        self.inner.service_hall_common_list().await
    }

    /// Loads the user's favorited service items from 师生综合服务大厅 (`queryFavoritesServiceList`).
    pub async fn service_hall_favorites_list(
        &mut self,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceHallItem>, Error> {
        self.inner.service_hall_favorites_list().await
    }

    /// Loads a portal app's description (`getYyfwjs?yyfwid=...`).
    pub async fn portal_app_description(
        &mut self,
        yyfw_id: &str,
    ) -> Result<crate::info_service_hall::InfoPortalAppDescription, Error> {
        self.inner.portal_app_description(yyfw_id).await
    }

    /// Loads the user's recent portal search history (`getSearchData`).
    pub async fn portal_search_history(
        &mut self,
    ) -> Result<crate::info_service_hall::InfoPortalSearchHistory, Error> {
        self.inner.portal_search_history().await
    }

    /// Loads the portal app category & responsible department filter tree (`getYwlbAndFzbm?sbsp=p`).
    pub async fn portal_filter_tree(
        &mut self,
    ) -> Result<crate::info_service_hall::InfoPortalFilterTree, Error> {
        self.inner.portal_filter_tree().await
    }

    // --- Wave 1 Extended INFO News ---

    pub async fn ai_translate_news(
        &mut self,
        xxid: &str,
    ) -> Result<thukit_engine::info_news::NewsTranslation, Error> {
        self.inner.ai_translate_news(xxid).await
    }

    pub async fn news_departments(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<thukit_engine::info_news::NewsDepartmentOption>, Error> {
        self.inner.news_departments(lmid).await
    }

    pub async fn news_subcategories(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<thukit_engine::info_news::NewsSubcategoryOption>, Error> {
        self.inner.news_subcategories(lmid).await
    }

    pub async fn news_banner(
        &mut self,
        lmid: Option<&str>,
    ) -> Result<Vec<thukit_engine::info_news::NewsBannerItem>, Error> {
        self.inner.news_banner(lmid).await
    }

    pub async fn recent_news(
        &mut self,
        o_type: &str,
        page: u32,
        page_size: u32,
    ) -> Result<thukit_engine::info_news::NewsPage, Error> {
        self.inner.recent_news(o_type, page, page_size).await
    }

    pub async fn news_media(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<thukit_engine::info_news::NewsMediaItem>, Error> {
        self.inner.news_media(xxids).await
    }

    // --- Wave 1 Extended INFO Events ---

    pub async fn event_week_calendar(
        &mut self,
        date_str: &str,
    ) -> Result<Vec<thukit_engine::info_events::InfoEventWeekDay>, Error> {
        self.inner.event_week_calendar(date_str).await
    }

    pub async fn event_attachment_url(
        &mut self,
        wjid: &str,
    ) -> Result<thukit_engine::info_events::InfoEventAttachmentUrl, Error> {
        self.inner.event_attachment_url(wjid).await
    }

    pub async fn event_media(
        &mut self,
        hdrc_ids: &[&str],
    ) -> Result<Vec<thukit_engine::info_events::InfoEventMediaItem>, Error> {
        self.inner.event_media(hdrc_ids).await
    }

    pub async fn favorite_events_by_day(
        &mut self,
        day: &str,
    ) -> Result<Vec<thukit_engine::info_events::InfoEventItem>, Error> {
        self.inner.favorite_events_by_day(day).await
    }

    pub async fn favorite_events_by_month(
        &mut self,
        month: &str,
    ) -> Result<Vec<thukit_engine::info_events::InfoEventItem>, Error> {
        self.inner.favorite_events_by_month(month).await
    }

    // --- Wave 1 Extended Portal Apps ---

    pub async fn recommended_apps(
        &mut self,
    ) -> Result<Vec<thukit_engine::info_portal_apps::PortalAppEntry>, Error> {
        self.inner.recommended_apps().await
    }

    pub async fn hot_apps(
        &mut self,
    ) -> Result<Vec<thukit_engine::info_portal_apps::PortalAppEntry>, Error> {
        self.inner.hot_apps().await
    }

    pub async fn dept_hot_apps(
        &mut self,
        dwnm: &str,
    ) -> Result<Vec<thukit_engine::info_portal_apps::PortalAppEntry>, Error> {
        self.inner.dept_hot_apps(dwnm).await
    }

    pub async fn self_liked_apps(&mut self) -> Result<Vec<String>, Error> {
        self.inner.self_liked_apps().await
    }

    pub async fn record_search_history(
        &mut self,
        keyword: &str,
    ) -> Result<thukit_engine::info_portal_apps::PortalWriteResult, Error> {
        self.inner.record_search_history(keyword).await
    }

    // --- Wave 1 Extended Service Hall ---

    pub async fn service_search_tips(
        &mut self,
        query: &str,
    ) -> Result<Vec<thukit_engine::info_service_hall::InfoServiceSearchTip>, Error> {
        self.inner.service_search_tips(query).await
    }

    pub async fn service_departments(
        &mut self,
    ) -> Result<Vec<thukit_engine::info_service_hall::InfoServiceDepartment>, Error> {
        self.inner.service_departments().await
    }

    pub async fn service_hall_notices(
        &mut self,
    ) -> Result<Vec<thukit_engine::info_service_hall::InfoServiceHallNotice>, Error> {
        self.inner.service_hall_notices().await
    }

    // --- Wave 1 Extended Workbench ---

    pub async fn set_profile_preference(&mut self, key: &str, value: &str) -> Result<(), Error> {
        self.inner.set_profile_preference(key, value).await
    }

    pub async fn set_portal_language(&mut self, lang: &str) -> Result<(), Error> {
        self.inner.set_portal_language(lang).await
    }

    pub async fn common_services_list(
        &mut self,
    ) -> Result<Vec<thukit_engine::info_workbench::InfoWorkbenchApp>, Error> {
        self.inner.common_services_list().await
    }

    // --- Wave 1 Department Sub-Sites ---

    pub async fn department_info(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentInfo, Error> {
        self.inner.department_info(code).await
    }

    pub async fn department_rotations(
        &mut self,
        code: &str,
    ) -> Result<Vec<crate::info_department::DepartmentRotationItem>, Error> {
        self.inner.department_rotations(code).await
    }

    pub async fn department_columns(
        &mut self,
        dwh: &str,
    ) -> Result<Vec<crate::info_department::DepartmentColumn>, Error> {
        self.inner.department_columns(dwh).await
    }

    pub async fn is_department_favorite(&mut self, code: &str) -> Result<bool, Error> {
        self.inner.is_department_favorite(code).await
    }

    pub async fn add_department_favorite(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentWriteResult, Error> {
        self.inner.add_department_favorite(code).await
    }

    pub async fn remove_department_favorite(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentWriteResult, Error> {
        self.inner.remove_department_favorite(code).await
    }

    // --- Wave 1 Extended ZHJW Info Extras ---

    pub async fn all_completed_grades(
        &mut self,
    ) -> Result<crate::info_extras_read::CompletedGradesReport, Error> {
        self.inner.all_completed_grades().await
    }

    pub async fn student_status_info(
        &mut self,
    ) -> Result<crate::info_extras_read::StudentStatusInfo, Error> {
        self.inner.student_status_info().await
    }

    pub async fn student_photo_bytes(
        &mut self,
    ) -> Result<crate::info_extras_read::StudentPhotoBytes, Error> {
        self.inner.student_photo_bytes().await
    }

    pub async fn open_office_hours(
        &mut self,
    ) -> Result<crate::info_extras_read::OpenOfficeHoursPage, Error> {
        self.inner.open_office_hours().await
    }

    pub async fn cet_ticket_info(
        &mut self,
    ) -> Result<crate::info_extras_read::CetTicketInfo, Error> {
        self.inner.cet_ticket_info().await
    }

    pub async fn major_training_plan(
        &mut self,
    ) -> Result<crate::info_extras_read::MajorTrainingPlan, Error> {
        self.inner.major_training_plan().await
    }

    pub async fn thesis_review_status(
        &mut self,
    ) -> Result<crate::info_extras_read::ThesisReviewStatus, Error> {
        self.inner.thesis_review_status().await
    }

    pub async fn thesis_defense_info(
        &mut self,
    ) -> Result<crate::info_extras_read::ThesisDefenseInfo, Error> {
        self.inner.thesis_defense_info().await
    }

    pub async fn graduation_pre_apply_status(
        &mut self,
    ) -> Result<crate::info_extras_read::GraduationPreApplyStatus, Error> {
        self.inner.graduation_pre_apply_status().await
    }

    pub async fn graduation_clearance_status(
        &mut self,
    ) -> Result<crate::info_extras_read::GraduationClearanceStatus, Error> {
        self.inner.graduation_clearance_status().await
    }

    pub async fn degree_application_checklist(
        &mut self,
    ) -> Result<crate::info_extras_read::DegreeApplicationChecklist, Error> {
        self.inner.degree_application_checklist().await
    }

    // --- Wave 2 INFO Portal P1 additions ---

    pub async fn service_hall_detail(
        &mut self,
        sxid: &str,
    ) -> Result<crate::info_service_hall::InfoServiceHallDetail, Error> {
        self.inner.service_hall_detail(sxid).await
    }

    pub async fn search_service_hall(
        &mut self,
        keyword: &str,
        page: u32,
        rows: u32,
    ) -> Result<crate::info_service_hall::InfoServiceHallPage, Error> {
        self.inner.search_service_hall(keyword, page, rows).await
    }

    pub async fn set_service_hall_favorite(
        &mut self,
        sxid: &str,
        favorite: bool,
    ) -> Result<(), Error> {
        self.inner.set_service_hall_favorite(sxid, favorite).await
    }

    pub async fn download_service_hall_file(&mut self, wjid: &str) -> Result<Vec<u8>, Error> {
        self.inner.download_service_hall_file(wjid).await
    }

    pub async fn service_department_name(&mut self, dwh: &str) -> Result<String, Error> {
        self.inner.service_department_name(dwh).await
    }

    pub async fn service_departments_filtered(
        &mut self,
        query: &crate::info_service_hall::InfoServiceHallQuery,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceDepartment>, Error> {
        self.inner.service_departments_filtered(query).await
    }

    pub async fn edit_subscribe_condition(
        &mut self,
        rule_id: &str,
        module_id: &str,
        dygz: &str,
    ) -> Result<(), Error> {
        self.inner.edit_subscribe_condition(rule_id, module_id, dygz).await
    }

    pub async fn ic_card_picture_bytes(&mut self) -> Result<Vec<u8>, Error> {
        self.inner.ic_card_picture_bytes().await
    }

    pub async fn favorite_apps_grouped(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchApp>, Error> {
        self.inner.favorite_apps_grouped().await
    }

    pub async fn check_event_is_like(&mut self, event_id: &str) -> Result<bool, Error> {
        self.inner.check_event_is_like(event_id).await
    }

    pub async fn event_ai_translate(&mut self, event_id: &str) -> Result<String, Error> {
        self.inner.event_ai_translate(event_id).await
    }

    pub async fn event_summaries(
        &mut self,
        event_ids: &[String],
    ) -> Result<std::collections::BTreeMap<String, String>, Error> {
        self.inner.event_summaries(event_ids).await
    }

    pub async fn news_subcategory_children(
        &mut self,
        parent_id: &str,
    ) -> Result<Vec<thukit_engine::info_news::NewsSubcategoryOption>, Error> {
        self.inner.news_subcategory_children(parent_id).await
    }

    pub async fn news_focus_status(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<(String, bool)>, Error> {
        self.inner.news_focus_status(xxids).await
    }

    pub async fn news_top_status(&mut self, xxids: &[&str]) -> Result<Vec<(String, bool)>, Error> {
        self.inner.news_top_status(xxids).await
    }

    pub async fn news_summaries(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<(String, String)>, Error> {
        self.inner.news_summaries(xxids).await
    }

    pub async fn portal_app_subcategories(
        &mut self,
        category_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryOption>, Error> {
        self.inner.portal_app_subcategories(category_code).await
    }

    pub async fn portal_app_departments_by_category(
        &mut self,
        category_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppDepartmentOption>, Error> {
        self.inner.portal_app_departments_by_category(category_code).await
    }

    pub async fn portal_app_menu_list(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryGroup>, Error> {
        self.inner.portal_app_menu_list().await
    }

    pub async fn search_personal_apps(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, Error> {
        self.inner.search_personal_apps(keyword).await
    }

    pub async fn search_personal_favorite_departments(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppDepartmentOption>, Error> {
        self.inner.search_personal_favorite_departments(keyword).await
    }

    pub async fn department_directory(
        &mut self,
    ) -> Result<Vec<crate::info_department::DepartmentDirectoryEntry>, Error> {
        self.inner.department_directory().await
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
        self.inner
            .unified_search_counts_filtered(
                keyword,
                fbdw,
                search_type,
                match_exact,
                dwnm,
                date_type,
            )
            .await
    }

    pub async fn xjg_departments(
        &mut self,
    ) -> Result<Vec<crate::xjgfwxx_read::XjgDepartmentSummary>, Error> {
        self.inner.xjg_departments().await
    }

    pub async fn xjg_department_detail(
        &mut self,
        dwbh: &str,
    ) -> Result<crate::xjgfwxx_read::XjgDepartmentDetail, Error> {
        self.inner.xjg_department_detail(dwbh).await
    }

    pub async fn xjg_department_directory(
        &mut self,
        dwbh: &str,
    ) -> Result<crate::xjgfwxx_read::XjgDepartmentDirectory, Error> {
        self.inner.xjg_department_directory(dwbh).await
    }

    pub async fn search_xjg_services(
        &mut self,
        condition: &str,
    ) -> Result<crate::xjgfwxx_read::XjgServiceSearchResult, Error> {
        self.inner.search_xjg_services(condition).await
    }

    pub async fn info_meeting_rooms(
        &mut self,
    ) -> Result<crate::info_meeting_room_read::InfoMeetingRoomList, Error> {
        self.inner.info_meeting_rooms().await
    }

    pub async fn info_meeting_rooms_with_query(
        &mut self,
        query: &[(&str, &str)],
    ) -> Result<crate::info_meeting_room_read::InfoMeetingRoomList, Error> {
        self.inner.info_meeting_rooms_with_query(query).await
    }

    pub async fn graduate_personal_plan(
        &mut self,
    ) -> Result<crate::program::GraduatePersonalPlan, Error> {
        self.inner.graduate_personal_plan().await
    }

    pub async fn official_info_school_calendar(
        &mut self,
    ) -> Result<crate::school_calendar::OfficialSchoolCalendarInfo, Error> {
        self.inner.official_info_school_calendar().await
    }

    pub async fn portal_app_size(
        &mut self,
        query: &crate::info_portal_apps::PortalAppListQuery,
    ) -> Result<usize, Error> {
        self.inner.portal_app_size(query).await
    }

    pub async fn portal_app_detail_info(
        &mut self,
        yyfw_id: &str,
    ) -> Result<crate::info_portal_apps::PortalAppDetailInfo, Error> {
        self.inner.portal_app_detail_info(yyfw_id).await
    }

    pub async fn check_portal_login(&mut self) -> Result<bool, Error> {
        self.inner.check_portal_login().await
    }

    pub async fn common_apps_by_category(
        &mut self,
        ywlbm: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryGroup>, Error> {
        self.inner.common_apps_by_category(ywlbm).await
    }

    pub async fn submit_service_hall_feedback(
        &mut self,
        sxid: &str,
        rating: crate::info_service_hall::ServiceHallFeedbackRating,
        comment: Option<&str>,
    ) -> Result<(), Error> {
        self.inner
            .submit_service_hall_feedback(sxid, rating, comment)
            .await
    }

    pub async fn record_service_hall_detail_log(
        &mut self,
        sxid: &str,
        url: Option<&str>,
        reqtype: Option<&str>,
    ) -> Result<(), Error> {
        self.inner
            .record_service_hall_detail_log(sxid, url, reqtype)
            .await
    }

    pub async fn resolve_service_hall_online_launch(
        &mut self,
        yyfw_id: &str,
    ) -> Result<crate::info_service_hall::InfoServiceHallOnlineLaunch, Error> {
        self.inner
            .resolve_service_hall_online_launch(yyfw_id)
            .await
    }

    pub async fn events_month_flat(
        &mut self,
        month: &str,
        filter: &crate::info_events::InfoEventFilter,
    ) -> Result<Vec<crate::info_events::InfoEventItem>, Error> {
        self.inner.events_month_flat(month, filter).await
    }

    pub async fn subscribe_event_types(
        &mut self,
        department_code: Option<&str>,
    ) -> Result<Vec<crate::info_events::InfoEventCategoryOption>, Error> {
        self.inner.subscribe_event_types(department_code).await
    }

    pub async fn subscribe_event_units(
        &mut self,
        category_code: Option<&str>,
    ) -> Result<Vec<crate::info_events::InfoEventDepartmentOption>, Error> {
        self.inner.subscribe_event_units(category_code).await
    }

    pub async fn event_hot_tags(
        &mut self,
        category_code: Option<&str>,
    ) -> Result<Vec<String>, Error> {
        self.inner.event_hot_tags(category_code).await
    }

    pub async fn edit_event_subscription(
        &mut self,
        dyid: &str,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<crate::info_events::InfoEventWriteResult, Error> {
        self.inner
            .edit_event_subscription(dyid, category_code, department_code, keyword)
            .await
    }

    pub async fn student_main_columns(
        &mut self,
        lmids: &[&str],
    ) -> Result<Vec<crate::info_news::NewsColumnItem>, Error> {
        self.inner.student_main_columns(lmids).await
    }

    pub async fn student_right_sections(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsStudentRightItem>, Error> {
        self.inner.student_right_sections(lmid).await
    }

    pub async fn subscribe_departments_by_column(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsDepartmentOption>, Error> {
        self.inner.subscribe_departments_by_column(lmid).await
    }

    pub async fn subscribe_columns_by_department(
        &mut self,
        dwh: &str,
    ) -> Result<Vec<crate::info_news::NewsColumnItem>, Error> {
        self.inner.subscribe_columns_by_department(dwh).await
    }

    pub async fn today_office_notices(
        &mut self,
    ) -> Result<Vec<crate::info_news::NewsTodayOfficeNotice>, Error> {
        self.inner.today_office_notices().await
    }

    pub async fn submit_ai_translate_feedback(
        &mut self,
        ywid: &str,
        results: &str,
        suggestion: Option<&str>,
    ) -> Result<crate::info_news::NewsWriteOutcome, Error> {
        self.inner
            .submit_ai_translate_feedback(ywid, results, suggestion)
            .await
    }

    pub async fn workbench_favorite_news_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchNewsPreviewItem>, Error> {
        self.inner.workbench_favorite_news_preview().await
    }

    pub async fn workbench_subscribed_news_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchNewsPreviewItem>, Error> {
        self.inner.workbench_subscribed_news_preview().await
    }

    pub async fn workbench_favorite_event_count(
        &mut self,
        window: crate::info_workbench::InfoFavoriteEventWindow,
    ) -> Result<usize, Error> {
        self.inner.workbench_favorite_event_count(window).await
    }

    pub async fn workbench_subscribed_events_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchEventPreviewItem>, Error> {
        self.inner.workbench_subscribed_events_preview().await
    }

    pub async fn search_all_sum_size(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<crate::info_workbench::InfoSearchAllSumSize, Error> {
        self.inner.search_all_sum_size(query).await
    }

    pub async fn search_facets_xnzx_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.inner.search_facets_xnzx_types(query).await
    }

    pub async fn search_facets_xnzx_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.inner.search_facets_xnzx_departments(query).await
    }

    pub async fn search_facets_hdrc_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.inner.search_facets_hdrc_types(query).await
    }

    pub async fn search_facets_hdrc_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.inner.search_facets_hdrc_departments(query).await
    }

    pub async fn search_facets_yyfw_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.inner.search_facets_yyfw_types(query).await
    }

    pub async fn search_facets_yyfw_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.inner.search_facets_yyfw_departments(query).await
    }

    pub async fn search_facets_personal_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.inner.search_facets_personal_types(query).await
    }

    pub async fn search_facets_personal_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, Error> {
        self.inner.search_facets_personal_departments(query).await
    }

    pub async fn set_homepage_preference(
        &mut self,
        homepage: &crate::info_workbench::InfoHomepagePreference,
    ) -> Result<(), Error> {
        self.inner.set_homepage_preference(homepage).await
    }

    pub async fn resolve_department_route(
        &mut self,
        route_id_or_url: &str,
    ) -> Result<crate::info_department::DepartmentRouteResolution, Error> {
        self.inner.resolve_department_route(route_id_or_url).await
    }

    pub async fn department_template(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentTemplate, Error> {
        self.inner.department_template(code).await
    }

    pub async fn department_sidebar_links(
        &mut self,
        xxids: &[String],
    ) -> Result<Vec<crate::info_department::DepartmentSidebarLink>, Error> {
        self.inner.department_sidebar_links(xxids).await
    }

    pub async fn department_column_articles(
        &mut self,
        code: &str,
        lmid: &str,
        lmmc: &str,
        dwh: &str,
    ) -> Result<Vec<crate::info_department::DepartmentColumnArticle>, Error> {
        self.inner
            .department_column_articles(code, lmid, lmmc, dwh)
            .await
    }

    pub async fn department_news_page(
        &mut self,
        code: &str,
        lmid: Option<&str>,
        current_page: u32,
        length: u32,
        xxflid: Option<&str>,
    ) -> Result<crate::info_department::DepartmentNewsPage, Error> {
        self.inner
            .department_news_page(code, lmid, current_page, length, xxflid)
            .await
    }

    pub async fn department_apps_page(
        &mut self,
        code: &str,
        current_page: u32,
    ) -> Result<crate::info_department::DepartmentAppsPage, Error> {
        self.inner.department_apps_page(code, current_page).await
    }
}

/// Public & logistics campus read-only client facade.
///
/// Provides native read access to:
/// - 93001 Campus Phonebook (`phonebook_*`)
/// - Tsinghua Hospital medicine search (`hospital_*`)
/// - Tsinghua Library electronic resources navigation (`ecollection_*`)
/// - 93001 Logistics portal, repairs, dining, and guest rooms (`logistics_*`)
pub struct PublicCampusClient<'a> {
    inner: EnginePublicCampusClient<'a>,
}

impl PublicCampusClient<'_> {
    /// Lists all top-level 93001 campus phonebook units.
    pub async fn phonebook_top_units(
        &self,
    ) -> Result<Vec<crate::phonebook::PhonebookTopUnit>, Error> {
        self.inner.phonebook_top_units().await
    }

    /// Lists sub-units under a top-level campus unit.
    pub async fn phonebook_sub_units(
        &self,
        one_company_name: &str,
    ) -> Result<Vec<crate::phonebook::PhonebookSubUnit>, Error> {
        self.inner.phonebook_sub_units(one_company_name).await
    }

    /// Searches campus phonebook entries by alias keyword (optional `campusCard`
    /// unlocks internal numbers).
    pub async fn phonebook_search(
        &self,
        query: &str,
        campus_card: Option<&str>,
    ) -> Result<Vec<crate::phonebook::PhonebookEntry>, Error> {
        self.inner.phonebook_search(query, campus_card).await
    }

    /// Lists campus phonebook entries by top-level unit and optional sub-unit.
    pub async fn phonebook_entries_by_unit(
        &self,
        one_company_name: &str,
        two_company_name: Option<&str>,
        campus_card: Option<&str>,
    ) -> Result<Vec<crate::phonebook::PhonebookEntry>, Error> {
        self.inner
            .phonebook_entries_by_unit(one_company_name, two_company_name, campus_card)
            .await
    }

    /// Searches Tsinghua Hospital medicines by name substring, category (`bm`),
    /// and 1-indexed page (`dqys`).
    pub async fn hospital_search_medicines(
        &self,
        query: &str,
        category: crate::hospital_medicine::HospitalMedicineCategory,
        page: u32,
    ) -> Result<Vec<crate::hospital_medicine::HospitalMedicineItem>, Error> {
        self.inner
            .hospital_search_medicines(query, category, page)
            .await
    }

    /// Lists or searches library electronic journals.
    pub async fn ecollection_list_journals(
        &self,
        query: &crate::ecollection::EcollectionJournalQuery,
    ) -> Result<crate::ecollection::EcollectionJournalPage, Error> {
        self.inner.ecollection_list_journals(query).await
    }

    /// Lists electronic journal subject categories.
    pub async fn ecollection_journal_subjects(
        &self,
    ) -> Result<Vec<crate::ecollection::EcollectionSubject>, Error> {
        self.inner.ecollection_journal_subjects().await
    }

    /// Lists electronic journal guide topbar navigation links.
    pub async fn ecollection_journal_topbar(
        &self,
    ) -> Result<Vec<crate::ecollection::EcollectionTopbarItem>, Error> {
        self.inner.ecollection_journal_topbar().await
    }

    /// Lists or searches library electronic databases by letter/filters.
    pub async fn ecollection_select_databases(
        &self,
        query: &crate::ecollection::EcollectionDatabaseQuery,
    ) -> Result<crate::ecollection::EcollectionDatabasePage, Error> {
        self.inner.ecollection_select_databases(query).await
    }

    /// Fetches detailed metadata and description for one electronic database.
    pub async fn ecollection_database_detail(
        &self,
        mmsid: &str,
    ) -> Result<crate::ecollection::EcollectionDatabaseDetail, Error> {
        self.inner.ecollection_database_detail(mmsid).await
    }

    /// Lists electronic database resource types.
    pub async fn ecollection_database_types(
        &self,
    ) -> Result<Vec<crate::ecollection::EcollectionDatabaseType>, Error> {
        self.inner.ecollection_database_types().await
    }

    /// Lists electronic database subject categories.
    pub async fn ecollection_database_subjects(
        &self,
    ) -> Result<Vec<crate::ecollection::EcollectionSubject>, Error> {
        self.inner.ecollection_database_subjects().await
    }

    /// Lists electronic database guide helper tools.
    pub async fn ecollection_database_tools(
        &self,
    ) -> Result<Vec<crate::ecollection::EcollectionToolItem>, Error> {
        self.inner.ecollection_database_tools().await
    }

    /// Fetches view/click counts for one electronic database by `mmsid`.
    pub async fn ecollection_database_count(
        &self,
        mmsid: &str,
    ) -> Result<crate::ecollection::EcollectionDatabaseCount, Error> {
        self.inner.ecollection_database_count(mmsid).await
    }

    /// Fetches public 93001 logistics portal links (unauthenticated).
    pub async fn logistics_portal_urls(
        &self,
    ) -> Result<Vec<crate::logistics::LogisticsPortalLink>, Error> {
        self.inner.logistics_portal_urls().await
    }

    /// Fetches public 93001 logistics portal notices (unauthenticated).
    pub async fn logistics_portal_notices(
        &self,
    ) -> Result<Vec<crate::logistics::LogisticsNotice>, Error> {
        self.inner.logistics_portal_notices().await
    }

    /// Authenticates with 93001 logistics using phone + password (`POST /logistics/loginWz`).
    pub async fn logistics_login(
        &self,
        phone: &str,
        password: &str,
    ) -> Result<crate::logistics::LogisticsAuthSession, Error> {
        self.inner.logistics_login(phone, password).await
    }

    /// Lists authenticated repair records (`GET /logistics/repair/app/list`).
    pub async fn logistics_repairs(
        &self,
        token: &str,
        page_num: Option<u32>,
        page_size: Option<u32>,
    ) -> Result<crate::logistics::LogisticsRepairPage, Error> {
        self.inner.logistics_repairs(token, page_num, page_size).await
    }

    /// Lists authenticated user repair orders (`GET /logistics/repair/app/order`).
    pub async fn logistics_repair_orders(
        &self,
        token: &str,
    ) -> Result<Vec<crate::logistics::LogisticsRepairOrder>, Error> {
        self.inner.logistics_repair_orders(token).await
    }

    /// Fetches detail for one repair record (`GET /logistics/repair/app/info/{id}`).
    pub async fn logistics_repair_detail(
        &self,
        token: &str,
        repair_id: &str,
    ) -> Result<crate::logistics::LogisticsRepairDetail, Error> {
        self.inner.logistics_repair_detail(token, repair_id).await
    }

    /// Lists dining restaurants (`GET /logistics/restaurant/app/list`).
    pub async fn logistics_restaurants(
        &self,
        token: &str,
    ) -> Result<Vec<crate::logistics::LogisticsRestaurant>, Error> {
        self.inner.logistics_restaurants(token).await
    }

    /// Lists dining booking rules (`GET /logistics/restaurant/app/ruleList`).
    pub async fn logistics_dining_rules(
        &self,
        token: &str,
    ) -> Result<Vec<crate::logistics::LogisticsDiningRule>, Error> {
        self.inner.logistics_dining_rules(token).await
    }

    /// Fetches dining order counts (`GET /logistics/restaurant/app/orderNum`).
    pub async fn logistics_dining_order_num(
        &self,
        token: &str,
    ) -> Result<crate::logistics::LogisticsDiningOrderCount, Error> {
        self.inner.logistics_dining_order_num(token).await
    }

    /// Lists user dining/venue orders (`GET /logistics/place/app/orderList`).
    pub async fn logistics_dining_orders(
        &self,
        token: &str,
    ) -> Result<Vec<crate::logistics::LogisticsDiningOrder>, Error> {
        self.inner.logistics_dining_orders(token).await
    }

    /// Lists campus guest rooms/hotels (`GET /logistics/roomapp/app/queryHotelInfoListApp`).
    pub async fn logistics_hotels(
        &self,
        token: &str,
    ) -> Result<Vec<crate::logistics::LogisticsHotelInfo>, Error> {
        self.inner.logistics_hotels(token).await
    }

    /// Lists user guest-room orders (`GET /logistics/roomOrders/queryOrdersMasterListUser`).
    pub async fn logistics_hotel_orders(
        &self,
        token: &str,
    ) -> Result<Vec<crate::logistics::LogisticsHotelOrder>, Error> {
        self.inner.logistics_hotel_orders(token).await
    }
}
