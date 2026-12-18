//! # ThuKit — Rust SDK for Tsinghua Campus Services
//!
//! `thukit` is a Flutter-independent, async-first Rust SDK for Tsinghua
//! University campus services. A single [`Client`] instance owns the shared
//! HTTP transport, cookie jar, session coordinator, parsers, and optional local
//! cache, exposing typed domain facades while keeping protocol internals,
//! tickets, CSRF tokens, and raw HTML behind the SDK boundary.
//!
//! ## Quick Start
//!
//! Construct a [`Client`] with [`Client::builder()`], sign in to unified
//! Identity, and call any domain facade:
//!
//! ```rust,no_run
//! use thukit::{
//!     Client,
//!     auth::{IdentityLoginOutcome, IdentityLoginRequest},
//!     service_hall::ServiceHallReadPolicy,
//! };
//!
//! async fn run() -> thukit::Result<()> {
//!     // Building a client performs no network I/O and keeps state in memory by default.
//!     let mut client = Client::builder().build()?;
//!
//!     let login = IdentityLoginRequest::new("student_id", "password");
//!     match client.auth().identity().login(login).await? {
//!         IdentityLoginOutcome::Authenticated(_) => {}
//!         IdentityLoginOutcome::NeedsInteraction { .. } => {
//!             // Complete the explicit second-factor step via `client.auth().identity()`.
//!             return Ok(());
//!         }
//!     }
//!
//!     let pending = client
//!         .service_hall()
//!         .pending(ServiceHallReadPolicy::PreferFreshCache)
//!         .await?;
//!     println!("Pending service-hall tasks: {}", pending.data().items().len());
//!
//!     let courses = client.learn().courses().await?;
//!     if let Some(course) = courses.data().courses().first() {
//!         let homework = client.learn().homework(course.reference()).await?;
//!         println!("Assignments in {}: {}", course.name(), homework.data().items().len());
//!     }
//!     Ok(())
//! }
//! ```
//!
//! ## Architecture & Design Principles
//!
//! - **Single Client Runtime**: All domain facades borrow from one [`Client`].
//!   Sharing a single client reuses TLS connections, session proofs, and
//!   service-specific caches consistently across platforms.
//! - **Two Independent Account Domains**: Unified campus **Identity** (`id.tsinghua.edu.cn`)
//!   and campus-network **SelfService** (`usereg.tsinghua.edu.cn`) are modeled as
//!   separate authentication slots under [`auth`]. Local campus-network profiles
//!   under [`network`] are form-fill inputs rather than a third account domain.
//! - **Opaque, Client-Bound References**: Context-sensitive targets (such as
//!   [`learn::CourseRef`], [`learn::HomeworkRef`], [`classrooms::BuildingRef`],
//!   [`self_service::DeviceRef`], or [`service_hall::WorkflowTaskRef`]) are
//!   minted by the SDK and bound to the owning [`Client`] generation. Refreshing
//!   a parent list or changing accounts invalidates older references so callers
//!   never assemble raw server IDs or URLs.
//! - **Explicit Read Provenance**: Service reads return [`read::ReadResult`],
//!   pairing typed domain data with [`read::ReadMetadata`] (live vs. cache
//!   source, cache freshness, observation timestamp, and collection completeness).
//! - **Safe State-Changing Operations**: Sensitive writes (such as login, 2FA,
//!   campus-card mutations, dorm password resets, and sports reservations) are
//!   dispatched explicitly once and never silently replayed on ambiguous network
//!   outcomes.
//!
//! ## Module Directory
//!
//! ### Core, Configuration & Caching
//!
//! | Module | Purpose |
//! | :--- | :--- |
//! | [`config`] | Storage policies for read caches, Identity snapshots, credentials, and network profiles |
//! | [`error`] | Stable [`error::Error`], [`error::ErrorCode`], and [`error::Service`] diagnostics |
//! | [`read`] | [`read::ReadResult`], [`read::ReadPolicy`], freshness, and provenance metadata |
//! | [`service_cache`] | Two-tier (memory + disk) Stale-While-Revalidate cache engine and TTL tiers |
//!
//! ### Authentication & Campus Network
//!
//! | Module | Purpose |
//! | :--- | :--- |
//! | [`auth`] | Unified Identity login (with 2FA), SelfService captcha login, and session status |
//! | [`self_service`] | Campus network SelfService profile, online devices, and usage balance |
//! | [`network`] | TUNet portal status observation, portal connect/disconnect, and local network profiles |
//!
//! ### Academics & Learning
//!
//! | Module | Purpose |
//! | :--- | :--- |
//! | [`overview`] | Account-bound daily academic overview combining schedule and todos |
//! | [`learn`] | Web Learning courses, announcements, homework, files, and discussions |
//! | [`learn_extra`] | Web Learning write operations and RFC 5545 `.ics` calendar export |
//! | [`registrar`] | Semester schedules, grade reports, and examination schedules |
//! | [`calendar`] | Learn academic-term dates and published school calendar images |
//! | [`course_score`] | Single-course score lookup derived from the authenticated student identity |
//! | [`course_selection`] | Course selection catalog and enrollment reader (`zhjwxk` / `yjsy`) |
//! | [`program`] | Degree-program completion reports and graduate training plans |
//! | [`assessment`] | Teaching-evaluation questionnaires and answer submission |
//! | [`yuketang`] | Rain Classroom / Hetang Yuketang read-only course and lesson views |
//! | [`physical_exam`] | Physical-education test results and local reference recomputation |
//!
//! ### Campus Services & Facilities
//!
//! | Module | Purpose |
//! | :--- | :--- |
//! | [`service_hall`] | Online service hall pending tasks, directory, task views, and workflow phases |
//! | [`library`] | Library directory, opening hours, seat availability, sockets, and reservations |
//! | [`library_room`] | CAB study-room (`研读间`) catalog and reservation records |
//! | [`library_room_write`] | CAB study-room reservation and cancellation write operations |
//! | [`library_traffic`] | Real-time library occupancy and building seat counters |
//! | [`discover_lib`] | Shuimu Discover Library search and My Library loans, holds, and fines |
//! | [`reserves`] | Course-reserve textbook catalog search and chapter details |
//! | [`classrooms`] | Classroom building directory and validated weekly availability matrices |
//! | [`sports`] | Sports-venue resource availability, reservations, and booking actions |
//! | [`campus_bus`] | Campus shuttle timetables and surrounding transit schedules |
//!
//! ### Finance & Daily Life
//!
//! | Module | Purpose |
//! | :--- | :--- |
//! | [`campus_card`] | Campus-card balance, bounded transaction history, and card management |
//! | [`electricity`] | Dormitory electricity remainder, payment history, and dorm password reset |
//! | [`bank`] | Bank payroll receipts and graduate-student income statements (exact cents) |
//! | [`invoice`] | Issued campus e-invoices and downloadable document payloads |
//! | [`laundry`] | Account-independent dormitory laundry room and machine availability |
//! | [`water`] | Account-independent bottled-water delivery account lookup |
//!
//! ### Information, Mail, Cloud & Campus Culture
//!
//! | Module | Purpose |
//! | :--- | :--- |
//! | [`news`] | INFO portal news catalog, search, details, favorites, and subscriptions |
//! | [`mail`] | Tsinghua Student Mail (Coremail XT5) folder and message operations |
//! | [`cloud`] | Tsinghua Cloud (Seafile Pro) library browsing and file operations |
//! | [`hall`] | New Tsinghua Hall / Arts Education Center events and calendar |
//! | [`career`] | Student Career Development Center talks, fairs, and job postings |
//! | [`experience`] | Account-scoped dashboard and residence preference DTOs |
//!
//! ## Persistence & Security Model
//!
//! By default, [`ClientBuilder::build()`] keeps all authentication state,
//! credentials, and network profiles in memory only, and uses an ephemeral
//! temporary directory for non-credential read caches (removed on drop).
//!
//! Hosts may independently opt into filesystem persistence through [`config`]:
//!
//! - [`config::ClientCachePolicy::Directory`]: Persists non-credential business
//!   read caches only; never creates an authenticated session.
//! - [`config::IdentitySessionStoragePolicy::JsonDirectory`]: Stores a
//!   device-bound JSON cookie snapshot (`campus-session-v1.json`) without any
//!   password. Restored sessions start as unverified until explicitly checked
//!   with [`auth::IdentityAuthClient::revalidate_restored_session()`].
//! - [`config::CredentialStoragePolicy::JsonDirectory`]: Stores explicitly
//!   remembered credentials only after a successful login, isolated by host
//!   namespace and account domain.
//! - [`config::NetworkProfileStoragePolicy`]: Stores local TUNet/EAP form-fill
//!   profiles independently of Auth sessions.
//!
//! File-backed policies write standard readable JSON files under the
//! host-selected private directory (with Unix permissions `0700` for
//! directories and `0600` for files) and do not invoke OS keychain services.
//! Passwords, cookies, tickets, and CSRF values are redacted from `Debug`
//! output and never surfaced in [`error::Error`].
//!
//! ## Error Handling
//!
//! Fallible SDK calls return [`Result<T>`], an alias for
//! `std::result::Result<T, Error>`. Match on [`error::Error::code()`] and
//! [`error::Error::service()`] to distinguish authentication expiry, second-factor
//! challenges, cache misses, network failures, and unconfirmed write outcomes
//! ([`error::ErrorCode::OutcomeUnconfirmed`]).

#![warn(missing_docs)]

pub mod config {
    //! Storage and persistence policies for one [`crate::Client`].
    //!
    //! Business read caches ([`ClientCachePolicy`]), Identity session snapshots
    //! ([`IdentitySessionStoragePolicy`]), remembered credentials
    //! ([`CredentialStoragePolicy`]), and local campus-network profiles
    //! ([`NetworkProfileStoragePolicy`]) are configured independently so hosts
    //! can choose exact persistence boundaries.

    pub use thukit_engine::api::runtime::{CacheTtlConfig, MAX_CACHE_TTL_SECS, MIN_CACHE_TTL_SECS};
    pub use thukit_engine::client::{
        ClientCachePolicy, CredentialStoragePolicy, IdentitySessionStoragePolicy,
    };
    pub use thukit_engine::network::NetworkProfileStoragePolicy;
}

pub mod auth {
    //! Authentication state and explicit login flows for Identity and SelfService.
    //!
    //! ThuKit separates unified campus **Identity** (`id.tsinghua.edu.cn`) from
    //! campus-network **SelfService** (`usereg.tsinghua.edu.cn`). Each domain
    //! tracks its own [`AccountAuthStatus`] and logout scope:
    //!
    //! - [`IdentityAuthClient`] handles primary login, explicit second-factor
    //!   challenges ([`SecondFactorMethod`]), and restored-session revalidation.
    //! - [`SelfServiceAuthClient`] handles captcha-backed network self-service
    //!   login ([`SelfServiceLoginRequest`], [`SelfServiceCaptcha`]) over an
    //!   active Identity/WebVPN route.
    //! - [`suggest_login_stage`] offers a non-authoritative UI hint for selecting
    //!   undergraduate vs. graduate academic routes.

    pub use thukit_engine::auth_client::{
        AuthClient, IdentityAuthClient, SelfServiceAuthClient, SelfServiceLoginRequest,
    };
    pub use thukit_engine::auth::{
        AccountAuthState, AccountAuthStatus, AuthDomain, AuthStatus, SecondFactorMethod,
        SelfServiceLoginPhase,
    };
    pub use thukit_engine::client::{
        IdentityLoginOutcome, IdentityLoginRequest, LoginStage, SelfServiceCaptcha,
        SelfServiceLoginOutcome,
    };

    /// Suggests the academic login route from a supported student-id rule.
    ///
    /// `None` means the value could not be classified. This is a UI hint only;
    /// the caller may still choose another stage, and successful service
    /// responses remain the authority for academic data.
    pub fn suggest_login_stage(username: &str) -> Option<LoginStage> {
        match thukit_engine::api::runtime::infer_academic_stage(username.to_owned())? {
            false => Some(LoginStage::Undergraduate),
            true => Some(LoginStage::Graduate),
        }
    }
}

pub mod calendar {
    //! School-wide published calendars and Learn academic-term dates.
    //!
    //! Access through [`crate::Client::calendar()`] to read Learn term boundaries
    //! ([`LearnTermCalendar`]) and validated school-calendar images
    //! ([`SchoolCalendarImage`]) selected via typed [`SchoolCalendarQuery`]
    //! values.

    pub use thukit_engine::client::CalendarClient;
    pub use chrono::NaiveDate;
    pub use thukit_engine::calendar_api::{
        AcademicTerm, LearnTermCalendar, SchoolCalendarImage, SchoolCalendarLanguage,
        SchoolCalendarQuery, SchoolCalendarSemester,
    };
}

pub mod campus_card {
    //! Campus-card account and transaction access, plus the card's own state
    //! changes.
    //!
    //! Access through [`crate::Client::campus_card()`]. Transaction history
    //! queries are bounded to at most 31 days ([`CampusCardTransactionRange`]).
    //! If the card SSO service requires a one-shot target password, the SDK
    //! surfaces [`CampusCardInteraction`] rather than modeling a third account
    //! domain.

    pub use thukit_engine::client::CampusCardClient;
    pub use thukit_engine::campus_card_api::{
        CampusCardAccount, CampusCardInteraction, CampusCardPasswordRequest, CampusCardTransaction,
        CampusCardTransactionRange, CampusCardTransactionType, CampusCardTransactions,
        CampusCardWriteRequest, campus_card_qr_topup_webview_url,
    };
    pub use thukit_engine::campus_card_write::{
        CARD_BANK_TOPUP_PATH, CARD_CANCEL_LOSS_PATH, CARD_CHANGE_PASSWORD_PATH,
        CARD_MODIFY_LIMIT_PATH, CARD_QR_TOPUP_PATH, CARD_QR_TOPUP_WEBVIEW_URL,
        CARD_REPORT_LOSS_PATH, MAX_CARD_LIMIT_CENTS,
        MAX_CARD_TOPUP_CENTS, MIN_CARD_TOPUP_CENTS,
    };
}

pub mod classrooms {
    //! Classroom building directories and weekly availability matrices.
    //!
    //! Access through [`crate::Client::classrooms()`]. Select a building using an
    //! opaque [`BuildingRef`] returned by the latest directory read; weekly
    //! matrices are validated for seven Monday-first dates and explicit
    //! [`ClassroomSlotStatus`] values.

    pub use thukit_engine::client::ClassroomsClient;
    pub use chrono::NaiveDate;
    pub use thukit_engine::classrooms_api::{
        BuildingRef, ClassroomAvailability, ClassroomBuilding, ClassroomBuildings,
        ClassroomRoomAvailability, ClassroomSlotStatus, ClassroomWeek, ClassroomWeekSelection,
    };
}

pub mod error {
    //! Structured error types and stable diagnostic codes.
    //!
    //! Every SDK [`Error`] carries a machine-readable [`ErrorCode`] and
    //! originating [`Service`] without retaining raw response bodies, URLs,
    //! cookies, tickets, CSRF tokens, or passwords.

    pub use thukit_engine::error::{Error, ErrorCode, Service};
}

/// Account-scoped dashboard and residence preferences.
///
/// These choices are stored with the owning Identity account and are not
/// shared across accounts using the same app installation.
pub mod experience {
    pub use thukit_engine::api::experience::{
        DormitoryLocationPreferenceDto, ExperiencePreferencesDto, LaundryBuildingPreferenceDto,
    };
}

/// Dorm-electricity remainder and payment-history reads, plus the dormitory
/// account's own password reset.
///
/// The reset is a state change: it is dispatched exactly once, is never retried,
/// and reports [`error::ErrorCode::OutcomeUnconfirmed`] when the service's answer
/// carries no affirmative acceptance — the ordinary outcome for this route.
pub mod electricity {
    pub use thukit_engine::client::ElectricityClient;
    pub use thukit_engine::dorm_password_write::{
        DORM_CHANGE_PASSWORD_ANCHOR, DORM_CHANGE_PASSWORD_PATH, MAX_DORM_PASSWORD_CHARS,
    };
    pub use thukit_engine::dorm_electricity_read::ELECTRICITY_RECHARGE_WEBVIEW_URL;
    pub use thukit_engine::electricity_api::{
        ElectricityPaymentHistory, ElectricityPaymentRecord, ElectricityRemainder,
        electricity_recharge_webview_url,
    };
}

/// Physical-education test results, with the App-side reference total
/// explicitly labelled as a local recomputation.
pub mod physical_exam {
    pub use thukit_engine::client::PhysicalExamClient;
    pub use thukit_engine::physical_exam_read::{
        PhysicalExamItem, PhysicalExamItems, PhysicalExamReport,
    };
}

/// Degree-program completion, read from the live service on every call.
pub mod program {
    pub use thukit_engine::client::ProgramClient;
    pub use thukit_engine::program_read::{
        CourseCompletion, CourseFull, CourseSetCompletion, CourseSetFull, CourseSetKind,
        CourseState, FullProgram, GraduatePersonalPlan, GraduatePersonalPlanCourse,
        ProgramCompletion,
    };
}

pub mod assessment {
    //! Teaching-evaluation questionnaires the account may currently fill in.
    //!
    //! Each item carries an opaque [`AssessmentRef`]; no service route or form
    //! value is exposed to the caller. A form ([`AssessmentFormView`]) is a
    //! display copy and an answer set ([`AssessmentAnswers`]) carries scores and
    //! comments only: the service's own submission state never leaves Rust, so
    //! the body a submission sends is always the service's page with the caller's
    //! answers filled in.

    pub use thukit_engine::client::AssessmentClient;
    pub use thukit_engine::assessment_read::{
        ASSESSMENT_MAX_SCORE, ASSESSMENT_MIN_SCORE, AssessmentAnswers, AssessmentFormView,
        AssessmentInputError, AssessmentItem, AssessmentList, AssessmentPersonAnswers,
        AssessmentPersonRole, AssessmentPersonView, AssessmentQuestionAnswer,
        AssessmentQuestionView, AssessmentRef,
    };
}

pub mod invoice {
    //! Issued e-invoices and their downloadable documents.
    //!
    //! Each row carries an opaque [`InvoiceRef`]; the service's own record
    //! identifier and every payer-identifying field stay inside Rust.

    pub use thukit_engine::client::InvoiceClient;
    pub use thukit_engine::invoice_read::{
        INVOICE_PAGE_SIZE, InvoiceDocument, InvoiceListFilter, InvoicePage, InvoiceRecord,
        InvoiceRef, MAX_INVOICE_PAGE,
    };
}

/// Bank payroll receipts and graduate-student income statements.
///
/// Both are money statements, so every amount is exact integer cents: a caller
/// never has to round a decimal to read an earned or transferred figure. The
/// two payroll ledgers are separate reads on one campus host.
pub mod bank {
    pub use thukit_engine::client::BankClient;
    pub use thukit_engine::{
        BankLedger, BankPaymentLedger, BankReceiptMonth, BankReceiptRow, GraduateIncomePage,
        GraduateIncomeRecord,
    };
}

pub mod learn {
    //! Web Learning (`learn.tsinghua.edu.cn`) courses, announcements, homework,
    //! files, and discussions.
    //!
    //! Access through [`crate::Client::learn()`]. Courses, assignments, and
    //! downloadable files are addressed through opaque, client-bound references
    //! ([`CourseRef`], [`HomeworkRef`], [`CourseFileRef`]) that are automatically
    //! invalidated when the parent list is refreshed or the Identity session
    //! changes.

    pub use thukit_engine::client::LearnClient;
    pub use chrono::{DateTime, Utc};
    pub use thukit_engine::api::extra_services::LearnIcsEventInputDto;
    pub use thukit_engine::learn_api::{
        Course, CourseAnnouncement, CourseAnnouncements, CourseCatalog, CourseDiscussion,
        CourseDiscussions, CourseFile, CourseFileCategories, CourseFileCategory, CourseFileRef,
        CourseFiles, CourseRef, Homework, HomeworkAttachment, HomeworkAttachmentKind,
        HomeworkDetail, HomeworkGradeReport, HomeworkList, HomeworkRef, HomeworkState, SavedCourseFile,
    };
    pub use thukit_engine::learn_write::{
        LearnAnnouncementReadReceipt, LearnCreateDiscussionRequest, LearnHomeworkSubmission,
        LearnReplyDiscussionRequest, LearnWriteReceipt,
    };
}

pub mod library {
    //! Library locations, opening windows, seats, socket availability, and seat
    //! reservations.
    //!
    //! Access through [`crate::Client::library()`]. Navigation from libraries to
    //! floors, sections, time windows, seats, and reservations uses opaque
    //! client-bound references ([`LibraryRef`], [`FloorRef`], [`SectionRef`],
    //! [`SeatWindowRef`], [`SeatRef`], [`LibraryReservationRef`]).

    pub use thukit_engine::client::LibraryClient;
    pub use chrono::{NaiveDate, NaiveTime};
    pub use thukit_engine::library_api::{
        FloorRef, LibraryAvailability, LibraryDay, LibraryDirectory, LibraryFloor, LibraryFloors,
        LibraryPlace, LibraryRef, LibraryReservation, LibraryReservationRef, LibraryReservations,
        LibrarySeat, LibrarySeatSocket, LibrarySection, LibrarySections, LibrarySocketAvailability,
        LibraryTimeWindow, LibraryTimeWindows, SeatRef, SeatWindowRef, SectionRef,
    };
    pub use thukit_engine::library_read::LibrarySocketState;
}

pub mod network {
    //! Local campus-network profiles and TUNet portal operations.
    //!
    //! Access through [`crate::Client::network()`]. Local profiles distinguish
    //! between TUNet portal credentials ([`NetworkAccessMethod::Portal`]) and
    //! operating-system-managed Wi-Fi/EAP form data
    //! ([`NetworkAccessMethod::SystemWifiEap`]). Portal observation and
    //! connection are local network operations and remain independent of Identity
    //! and SelfService authentication sessions.

    pub use thukit_engine::client::NetworkClient;
    pub use thukit_engine::client::NetworkProfilesClient;
    pub use thukit_engine::network::{
        NetworkAccessMethod, NetworkProfileId, NetworkProfileInput, NetworkProfilePassword,
        NetworkProfileSummary, PortalAddressRegistration, PortalConnectionResult,
        PortalConnectionState, PortalObservation, PreparedNetworkInput,
    };
}

pub mod news {
    //! INFO portal news catalog, search, article details, favorites, and
    //! subscriptions.
    //!
    //! Access through [`crate::Client::news()`]. Build filtered queries
    //! ([`NewsQuery`]) using opaque [`NewsSourceRef`] and [`NewsChannelRef`]
    //! handles returned by [`NewsClient::catalog()`], and fetch full articles via
    //! [`ArticleRef`].

    pub use thukit_engine::client::NewsClient;
    pub use thukit_engine::news::{
        ArticleDetail, ArticleRef, NewsArticle, NewsAttachment, NewsCatalog, NewsCatalogCoverage,
        NewsChannel, NewsChannelRef, NewsFavorites, NewsPage, NewsQuery, NewsSource, NewsSourceRef,
        NewsSubscription, NewsSubscriptionRef, NewsSubscriptions,
    };
}

pub mod overview {
    //! Account-bound daily academic summary with explicit cache provenance.
    //!
    //! Combines schedule events and academic todos for a target date while
    //! reporting per-section failures ([`OverviewSectionFailures`]) instead of
    //! silently returning empty lists.
    //!
    //! ```no_run
    //! use thukit::{Client, overview::NaiveDate, read::ReadPolicy};
    //! # async fn example() -> thukit::Result<()> {
    //! let mut client = Client::builder().build()?;
    //! let date = NaiveDate::from_ymd_opt(2026, 9, 26).unwrap();
    //! match client.overview().day(date, ReadPolicy::CacheOnly).await {
    //!     Ok(result) => {
    //!         let _source = result.metadata().source();
    //!         let _failures = result.data().section_failures();
    //!     }
    //!     Err(error) if error.code() == thukit::error::ErrorCode::CacheMiss => {}
    //!     Err(error) => return Err(error),
    //! }
    //! # Ok(())
    //! # }
    //! ```

    pub use thukit_engine::overview_api::OverviewClient;
    pub use chrono::{NaiveDate, Utc};
    pub use thukit_engine::overview_api::{
        DailyOverview, OverviewSchedule, OverviewScheduleKind, OverviewSectionFailures,
        OverviewTodo,
    };
}

pub mod read {
    //! Read policies, cache freshness, and response provenance metadata.
    //!
    //! Most read operations return [`ReadResult<T>`], exposing whether the
    //! payload came from live network I/O or local cache ([`ReadSource`]),
    //! whether cached data is fresh or stale ([`CacheFreshness`]), and whether a
    //! bounded list is provably complete ([`ReadCoverage`]).

    pub use thukit_engine::read::{
        CacheFreshness, IncompleteReason, ReadCoverage, ReadMetadata, ReadPolicy, ReadResult,
        ReadSource,
    };
}

/// Academic schedules, course grades, and examination reports.
///
/// Access through [`Client::registrar()`]. Automatically handles undergraduate
/// and graduate stage routing while preserving live/cache provenance in
/// [`read::ReadResult`].
pub mod registrar {
    pub use thukit_engine::client::RegistrarClient;
    pub use chrono::{DateTime, NaiveDate, Utc};
    pub use thukit_engine::registrar_api::{
        AcademicStage, CourseGrade, Exam, ExamReport, ExamWeekday, GradeReport, GradeReportKind,
        GradeSource,
        ScheduleEvent, ScheduleEventKind, SemesterSchedule,
    };
}

pub mod service_hall {
    //! Online service hall (`THOS`) pending tasks, directory, task views, and
    //! workflow phase details.
    //!
    //! Access through [`crate::Client::service_hall()`]. Phase detail lookups
    //! require an opaque [`WorkflowTaskRef`] obtained from the client's latest
    //! complete phase list.

    pub use thukit_engine::client::ServiceHallClient;
    pub use thukit_engine::service_hall::{
        PendingReadPolicy, PendingTasks, PhaseDetails, PhaseStep, PhaseStepItem, ServiceDirectory,
        ServiceEntry, ServiceHallReadPolicy, Task, TaskReference, TaskView, WorkflowTask,
        WorkflowTaskList, WorkflowTaskRef,
    };
    pub use thukit_engine::{
        THOS_WEBVIEW_ORIGIN, ThosServiceFilter, build_services_page_params, filter_thos_services,
        thos_service_webview_url,
    };
}

/// One course result looked up by course number.
///
/// The account's own student id, which the service's query also needs, is
/// derived inside Rust from the proven identity; it is never an argument, a
/// result field, or a log field.
pub mod course_score {
    pub use thukit_engine::client::CourseScoreClient;
    pub use thukit_engine::CourseScore;
}

pub mod self_service {
    //! Campus network SelfService (`usereg.tsinghua.edu.cn`) account profile,
    //! online devices, and usage balance.
    //!
    //! Access through [`crate::Client::self_service()`] after completing a
    //! SelfService captcha login via [`crate::auth::SelfServiceAuthClient`].
    //! Disconnecting an online device requires an opaque [`DeviceRef`] from the
    //! client's latest complete device table.

    pub use thukit_engine::client::SelfServiceClient;
    pub use thukit_engine::self_service::{AccountProfile, DeviceRef, OnlineDevice, UsageBalance};
}

/// Dormitory laundry rooms served by the three third-party vendors the
/// deployment uses.
///
/// These vendors have no campus account binding, so a read is
/// account-independent: it needs no proven campus session and reports the
/// vendor's own snapshot time rather than pretending to be account data.
/// Only building lists and device status are reachable; no ordering,
/// payment, or other write is modelled.
pub mod laundry {
    pub use thukit_engine::laundry_api::{
        LAUNDRY_PROVIDERS, LAUNDRY_STATUSES, LaundryBuilding, LaundryBuildingGroup, LaundryError,
        LaundryMachine, LaundryRoom, LaundryRoomsReport, read_laundry_buildings,
        read_laundry_rooms,
    };
}

/// 清紫源泉 bottled-water delivery account lookup.
///
/// The vendor runs its own plain-HTTP service with no campus account binding,
/// so this is a third-party read: the caller supplies the room's own delivery
/// number and receives the vendor's record. The vendor's ordering endpoint
/// places a real order and is deliberately not modelled here.
pub mod water {
    pub use thukit_engine::laundry_api::{WaterLookupError, read_water_user};
    pub use thukit_engine::water_read::{
        WATER_BRANDS, WATER_ORIGIN, WaterAdapter, WaterError, WaterUser, water_brand_name,
    };
}

pub use thukit_engine::api::runtime::CacheTtlConfig;
pub use thukit_engine::client::{Client, ClientBuilder};
pub use error::Error;

/// Sports-venue resources, reservation records, and the venue's own state
/// changes (`体育场馆`).
///
/// The venue's availability and the account's own reservation list are read live
/// on every call. An order names its slot by the selector that read minted and
/// a withdrawal names its reservation the same way, so the venue's own booking
/// hash and identifier never leave Rust. The order form's image challenge is
/// readable, but nothing here submits or retries it: an order is dispatched
/// exactly once and an unconfirmed outcome is never replayed.
///
/// The funding-settlement payment chain that follows an order is deliberately
/// not reachable. Its mapping token, host and routes are recorded as boundary
/// constants in `thukit_engine::sports_write`, and no write in this module
/// can address them, so a caller cannot move money through this SDK.
pub mod sports {
    pub use thukit_engine::client::SportsClient;
    pub use thukit_engine::sports_read::{
        PAID_METHOD, SPORTS_MAPPING_TOKEN, SPORTS_WEBVPN_TARGET, SportsLimits,
        SportsReservationRecord, SportsResource, SportsResources, VenueCreditRecord,
        VenueHistoryRecord, VenuePeriodSlot,
    };
    pub use thukit_engine::sports_write::{
        SportsCaptcha, SportsWriteOutcome, VenueAddReserveReceipt, VenueAddReserveRequest,
        VenueCancelReserveReceipt,
    };
}

/// The course-reserve textbook catalogue, reached through the INFO WebVPN
/// session the client already holds.
pub mod reserves {
    pub use thukit_engine::client::ReservesClient;
    pub use thukit_engine::reserves_read::{
        MAX_RESERVES_PAGE, RESERVES_DETAIL_PATH, RESERVES_LOGIN_MARKER, RESERVES_SEARCH_PATH,
        ReservesBook, ReservesBookDetail, ReservesChapter, ReservesRef, ReservesSearch,
        ReservesSearchRow,
    };
}

/// The CAB study-room application (`研读间`), reached through the INFO WebVPN
/// session the client already holds.
///
/// Its own campus login is deliberately not implemented: the reference derives
/// the application id it would submit from a response, and this SDK performs no
/// second campus login. An expired session is reported as an authentication
/// failure rather than answered with an empty catalogue.
pub mod library_room {
    pub use thukit_engine::client::LibraryRoomClient;
    pub use thukit_engine::library_room_read::{
        LIBRARY_ROOM_CATALOG_PATH, LIBRARY_ROOM_MAX_WINDOW_DAYS, LIBRARY_ROOM_RECORDS_PATH,
        LIBRARY_ROOM_USER_INFO_PATH, LibraryRoom, LibraryRoomCatalog, LibraryRoomKind,
        LibraryRoomMember, LibraryRoomRecord,
    };
    pub use thukit_engine::library_room_write::{
        LibraryRoomBookReceipt, LibraryRoomBookRequest, LibraryRoomCancelReceipt,
        LibraryRoomCancelRequest,
    };
}

/// New Tsinghua Hall / Arts Education Center events and schedule
/// (`www.hall.tsinghua.edu.cn`).
///
/// Access through [`Client::hall()`] to browse recent performances, monthly
/// calendars, paginated schedules, and event details.
pub mod hall {
    pub use thukit_engine::client_extra::HallClient;
    pub use thukit_engine::hall_read::*;
}

/// Student Career Development Center talks, fairs, and recruitment postings
/// (`career.cic.tsinghua.edu.cn`).
///
/// Access through [`Client::career()`] for daily recruitment talks and job
/// listings.
pub mod career {
    pub use thukit_engine::career_read::*;
    pub use thukit_engine::client_extra::CareerClient;
}

/// Real-time Tsinghua Library occupancy and building seat availability.
///
/// Access through [`Client::library_traffic()`] for live headcounts and
/// per-building seat overviews.
pub mod library_traffic {
    pub use thukit_engine::client_extra::LibraryTrafficClient;
    pub use thukit_engine::library_traffic_read::*;
}

/// Shuimu Discover Library search and My Library loans, holds, and fines
/// (`discover.lib.tsinghua.edu.cn`).
///
/// Access through [`Client::discover_lib()`].
pub mod discover_lib {
    pub use thukit_engine::client_extra::DiscoverLibClient;
    pub use thukit_engine::discover_lib_read::*;
}

/// Tsinghua Cloud (Seafile Pro) read and write adapters
/// (`cloud.tsinghua.edu.cn`).
///
/// Access through [`Client::cloud()`] to list libraries, inspect directories,
/// search files, generate download links, and inspect share links.
pub mod cloud {
    pub use thukit_engine::api::runtime::CloudFileDownloadResultDto;
    pub use thukit_engine::client_extra::CloudClient;
    pub use thukit_engine::cloud_read::*;
    pub use thukit_engine::cloud_sync::*;
    pub use thukit_engine::cloud_write::*;
}

/// Rain Classroom / Hetang Yuketang read-only course and lesson views
/// (`pro.yuketang.cn`).
///
/// Access through [`Client::yuketang()`] for user info, courses, learning logs,
/// presentations, and replay metadata.
pub mod yuketang {
    pub use thukit_engine::client_extra::YuketangClient;
    pub use thukit_engine::yuketang_read::*;
}

/// Tsinghua Student Mail (Coremail XT5) read and write adapters
/// (`mails.tsinghua.edu.cn`).
///
/// Access through [`Client::mail()`].
pub mod mail {
    pub use thukit_engine::client_extra::MailClient;
    pub use thukit_engine::mail_read::*;
    pub use thukit_engine::mail_write::*;
}

/// Web Learning write operations and RFC 5545 `.ics` calendar export.
///
/// Access write operations through [`Client::learn_write()`] and `.ics` export
/// helpers directly from this module.
pub mod learn_extra {
    pub use thukit_engine::api::extra_services::LearnIcsEventInputDto;
    pub use thukit_engine::client_extra::LearnWriteClient;
    pub use thukit_engine::learn_ics::*;
    pub use thukit_engine::learn_write::*;
}

/// CAB study-room (`cab.lib.tsinghua.edu.cn`) reservation and cancellation
/// write operations.
///
/// Access through [`Client::library_room_write()`].
pub mod library_room_write {
    pub use thukit_engine::client_extra::LibraryRoomWriteClient;
    pub use thukit_engine::library_room_write::*;
}

/// Course selection and catalog reader (`zhjwxk` / `yjsy`).
pub mod course_selection {
    pub use thukit_engine::client_extra::CourseSelectionClient;
    pub use thukit_engine::course_selection_read::*;
}

/// Campus shuttle timetable and surrounding transit reader.
pub mod campus_bus {
    pub use thukit_engine::client_extra::CampusBusClient;
    pub use thukit_engine::campus_bus_read::*;
}

/// Unified two-tier (memory + disk) Stale-While-Revalidate cache engine and
/// domain TTL tiers.
pub mod service_cache {
    pub use thukit_engine::client_cached::{cache_keys, cache_tiers};
    pub use thukit_engine::service_cache::*;
}

/// INFO Portal workbench types and parsers.
pub mod info_workbench {
    pub use thukit_engine::info_workbench::*;
}

/// INFO Portal campus events types, parsers, and RFC 5545 `.ics` exporter.
pub mod info_events {
    pub use thukit_engine::info_events::*;
}

/// INFO Portal app directory, unified search, and department guide types and parsers.
pub mod info_portal_apps {
    pub use thukit_engine::info_portal_apps::*;
}

/// INFO Portal news enhancements and graduate `zhjw` read-only types and parsers.
pub mod info_extras_read {
    pub use thukit_engine::info_extras_read::*;
}

/// INFO department sub-sites (`info_department`) read/write types and parsers.
pub mod info_department {
    pub use thukit_engine::info_department::*;
}

/// Campus extras (`campus_extras_read`) read-only types and parsers.
pub mod campus_extras_read {
    pub use thukit_engine::campus_extras_read::*;
}

/// INFO Portal 师生综合服务大厅 (`/b/service/yzs_sxb/*`), app description,
/// search history, and filter tree types, URL helpers, and parsers.
pub mod info_service_hall {
    pub use thukit_engine::info_service_hall::*;
}

/// INFO Portal news column, office notice, and write-outcome types.
pub mod info_news {
    pub use thukit_engine::info_news::*;
}

/// Tsinghua university administration service guide & directory (`xjgfwxx.tsinghua.edu.cn`).
pub mod xjgfwxx_read {
    pub use thukit_engine::xjgfwxx_read::*;
}

/// INFO Portal read-only meeting room directory types.

/// Official INFO school calendar article & notice types.
pub mod school_calendar {
    pub use thukit_engine::school_calendar::{
        OfficialSchoolCalendarInfo, OfficialSchoolCalendarNotice,
    };
}

/// INFO Portal client facade.
pub mod info_portal {
    pub use thukit_engine::client::InfoPortalClient;
    pub use thukit_engine::info_session::{
        InfoUserProfile, extract_app_redirect_yyfw_id, parse_portal_user_profile,
    };
    pub use thukit_engine::registrar_academic::{RegistrarCourseGrade, RegistrarGradeReport};
}

/// 93001 Campus Phonebook (`kf.93001.tsinghua.edu.cn:9000`) read-only types and parsers.
pub mod phonebook {
    pub use thukit_engine::phonebook_read::*;
}

/// Tsinghua Hospital medicine search (`wx.pt.tsinghua.edu.cn`) read-only types,
/// parsers, and WebView constants.
pub mod hospital_medicine {
    pub use thukit_engine::hospital_medicine_read::*;
}

/// Tsinghua Library Electronic Resources Navigation (`ecollection.lib.tsinghua.edu.cn`)
/// read-only types and parsers.
pub mod ecollection {
    pub use thukit_engine::ecollection_read::*;
}

/// Public campus client facade.
pub mod public_campus {
    pub use thukit_engine::client::PublicCampusClient;
}

/// The standard result type for public SDK operations.
pub type Result<T> = std::result::Result<T, Error>;

/// Legacy FFI types are available only to the bridge compatibility package.
#[cfg(feature = "ffi-compat")]
#[doc(hidden)]
/// Canonical WebView-only entry URLs for high-risk campus flows.
pub mod webview {
    pub use thukit_engine::service_catalog::{
        ALL_CAMPUS_WEBVIEW_FLOWS, CANONICAL_WEBVIEW_ENTRIES, CampusWebViewEntry,
        CampusWebViewFlow, canonical_webview_entries, canonical_webview_entry, high_risk_webview_flows,
        canonical_webview_entry_by_key, canonical_webview_url,
    };
}

pub mod ffi_compat {
    pub use thukit_engine::*;
}

pub mod capabilities {
    pub use thukit_engine::capabilities::*;
}
